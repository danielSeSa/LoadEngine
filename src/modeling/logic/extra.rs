//! Extra modeling tools: random / boundary selection, snapping, aligning, randomizing,
//! fit-to-unit-size and cleanup. Everything goes through `apply`, so it is undoable.

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use glam::{Quat, Vec2, Vec3};

use super::mesh::{key, EditMesh, NONE};
use super::{dist_seg, ModelState, SelMode};

/// Tiny deterministic generator (0.0..1.0), good enough for random selection / jitter.
fn rng(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f32 / 16_777_216.0
}

fn clock_seed() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(1)
}

impl EditMesh {
    /// Selects about `ratio` of the faces (or of the vertices when `faces` is false).
    pub fn select_random(&mut self, ratio: f32, seed: u32, faces: bool) -> bool {
        let ratio = ratio.clamp(0.0, 1.0);
        let mut s = seed ^ 0x9E37_79B9;
        if faces {
            self.sel_f.clear();
            for fi in 0..self.faces.len() {
                if rng(&mut s) < ratio {
                    self.sel_f.insert(fi as u32);
                }
            }
            self.flush_from_faces();
            !self.sel_f.is_empty()
        } else {
            self.sel_v.clear();
            for vi in 0..self.verts.len() {
                if rng(&mut s) < ratio {
                    self.sel_v.insert(vi as u32);
                }
            }
            self.flush_from_verts();
            !self.sel_v.is_empty()
        }
    }

    /// Selects every vertex that lies on an open (boundary) edge.
    pub fn select_boundary(&mut self) -> bool {
        let mut set: HashSet<u32> = HashSet::new();
        for e in &self.edges {
            if e.f1 == NONE {
                set.insert(e.a);
                set.insert(e.b);
            }
        }
        if set.is_empty() {
            return false;
        }
        self.sel_v = set;
        self.flush_from_verts();
        true
    }

    pub fn snap_to_grid(&mut self, step: f32) -> bool {
        if self.sel_v.is_empty() || step <= 1e-6 {
            return false;
        }
        let ids: Vec<u32> = self.sel_v.iter().copied().collect();
        for i in ids {
            let v = self.verts[i as usize];
            self.verts[i as usize] = (v / step).round() * step;
        }
        true
    }

    /// Flattens the selection onto the plane through its median (axis 0 = X, 1 = Y, 2 = Z).
    pub fn align_axis(&mut self, axis: usize) -> bool {
        if self.sel_v.len() < 2 || axis > 2 {
            return false;
        }
        let m = self.median()[axis];
        let ids: Vec<u32> = self.sel_v.iter().copied().collect();
        for i in ids {
            self.verts[i as usize][axis] = m;
        }
        true
    }

    pub fn randomize(&mut self, amount: f32, seed: u32) -> bool {
        if self.sel_v.is_empty() || amount <= 0.0 {
            return false;
        }
        let mut s = seed ^ 0xA511_E9B3;
        let ids: Vec<u32> = self.sel_v.iter().copied().collect();
        for i in ids {
            let o = Vec3::new(rng(&mut s) - 0.5, rng(&mut s) - 0.5, rng(&mut s) - 0.5) * 2.0 * amount;
            self.verts[i as usize] += o;
        }
        true
    }

    /// Centres the whole mesh on the origin and scales its longest side to 1.
    pub fn fit_unit(&mut self) -> bool {
        let Some((lo, hi)) = self.bounds() else { return false };
        let ext = (hi - lo).max_element();
        if ext <= 1e-6 {
            return false;
        }
        let c = (lo + hi) * 0.5;
        for v in self.verts.iter_mut() {
            *v = (*v - c) / ext;
        }
        true
    }

    /// Removes vertices that no face uses.
    pub fn remove_loose(&mut self) -> bool {
        let n = self.verts.len();
        self.compact();
        self.verts.len() != n
    }

    /// Moves the selection so its median sits on the origin.
    pub fn selection_to_origin(&mut self) -> bool {
        if self.sel_v.is_empty() {
            return false;
        }
        let m = self.median();
        let ids: Vec<u32> = self.sel_v.iter().copied().collect();
        for i in ids {
            self.verts[i as usize] -= m;
        }
        true
    }
}

impl ModelState {
    pub fn select_random_ratio(&mut self, ratio: f32) {
        if self.modal.is_some() {
            return;
        }
        let faces = self.mode == SelMode::Face;
        if self.mesh.select_random(ratio, clock_seed(), faces) {
            self.status = format!("Random selection ({:.0}%)", ratio * 100.0);
        } else {
            self.status = "Random selection: nothing selected".into();
        }
    }

    pub fn select_boundary_edges(&mut self) {
        if self.modal.is_some() {
            return;
        }
        if self.mesh.select_boundary() {
            self.status = "Selected boundary vertices".into();
        } else {
            self.status = "No open edges (the mesh is closed)".into();
        }
    }

    pub fn op_snap_grid(&mut self, step: f32) {
        self.apply("Snap to Grid", move |m| m.snap_to_grid(step));
    }

    pub fn op_align(&mut self, axis: usize) {
        let name = match axis {
            0 => "Align to X",
            1 => "Align to Y",
            _ => "Align to Z",
        };
        self.apply(name, move |m| m.align_axis(axis));
    }

    pub fn op_randomize(&mut self, amount: f32) {
        let seed = clock_seed();
        self.apply("Randomize", move |m| m.randomize(amount, seed));
    }

    pub fn op_fit_unit(&mut self) {
        self.apply("Fit to Unit Size", |m| m.fit_unit());
    }

    pub fn op_cleanup(&mut self) {
        self.apply("Remove Loose Vertices", |m| m.remove_loose());
    }

    pub fn op_to_origin(&mut self) {
        self.apply("Selection to Origin", |m| m.selection_to_origin());
    }
}

// =====================================================================
//  More mesh tools: flat subdivide, bridge, spin, shrink/fatten, ring, collapse
// =====================================================================

impl EditMesh {
    /// Blender-style Subdivide: splits the selected faces (or edges) without smoothing.
    /// Nothing selected = the whole mesh. Selected faces become four quads each; neighbours get the
    /// new edge point; quads with two opposite split edges are cut into two quads.
    pub fn subdivide_flat(&mut self) -> bool {
        self.rebuild_edges();
        let nf = self.faces.len();
        if nf == 0 || nf > 100_000 {
            return false;
        }
        let mut fsel = vec![false; nf];
        let mut split: HashSet<(u32, u32)> = HashSet::new();
        if !self.sel_f.is_empty() {
            for &fi in &self.sel_f {
                let fi = fi as usize;
                if fi >= nf {
                    continue;
                }
                fsel[fi] = true;
                let f = &self.faces[fi];
                for i in 0..f.len() {
                    split.insert(key(f[i], f[(i + 1) % f.len()]));
                }
            }
        } else if self.sel_v.is_empty() {
            fsel.iter_mut().for_each(|x| *x = true);
            for e in &self.edges {
                split.insert((e.a, e.b));
            }
        } else {
            for e in &self.edges {
                if self.sel_v.contains(&e.a) && self.sel_v.contains(&e.b) {
                    split.insert((e.a, e.b));
                }
            }
        }
        if split.is_empty() {
            return false;
        }

        let mut mids: HashMap<(u32, u32), u32> = HashMap::with_capacity(split.len());
        let mut new_mid: Vec<u32> = Vec::new();
        for e in &self.edges {
            let k = (e.a, e.b);
            if split.contains(&k) {
                let p = (self.verts[e.a as usize] + self.verts[e.b as usize]) * 0.5;
                let id = self.verts.len() as u32;
                self.verts.push(p);
                mids.insert(k, id);
                new_mid.push(id);
            }
        }

        let old = std::mem::take(&mut self.faces);
        let mut out: Vec<Vec<u32>> = Vec::with_capacity(old.len() * 2);
        let mut sel_new: Vec<u32> = Vec::new();
        for (fi, f) in old.iter().enumerate() {
            let n = f.len();
            if fsel[fi] {
                let c = f.iter().map(|&v| self.verts[v as usize]).sum::<Vec3>() / n as f32;
                let ci = self.verts.len() as u32;
                self.verts.push(c);
                for i in 0..n {
                    let v = f[i];
                    let e1 = mids[&key(v, f[(i + 1) % n])];
                    let e0 = mids[&key(f[(i + n - 1) % n], v)];
                    sel_new.push(out.len() as u32);
                    out.push(vec![v, e1, ci, e0]);
                }
                continue;
            }
            let has: Vec<bool> = (0..n).map(|i| mids.contains_key(&key(f[i], f[(i + 1) % n]))).collect();
            let cnt = has.iter().filter(|&&h| h).count();
            if n == 4 && cnt == 2 && ((has[0] && has[2]) || (has[1] && has[3])) {
                let i = if has[0] { 0 } else { 1 };
                let m1 = mids[&key(f[i], f[(i + 1) % 4])];
                let m2 = mids[&key(f[(i + 2) % 4], f[(i + 3) % 4])];
                out.push(vec![f[i], m1, m2, f[(i + 3) % 4]]);
                out.push(vec![m1, f[(i + 1) % 4], f[(i + 2) % 4], m2]);
                continue;
            }
            let mut g: Vec<u32> = Vec::with_capacity(n + cnt);
            for j in 0..n {
                g.push(f[j]);
                if let Some(&m) = mids.get(&key(f[j], f[(j + 1) % n])) {
                    g.push(m);
                }
            }
            out.push(g);
        }
        self.faces = out;
        self.rebuild_edges();
        if sel_new.is_empty() {
            self.sel_f.clear();
            self.sel_v = new_mid.into_iter().collect();
            self.flush_from_verts();
        } else {
            self.sel_f = sel_new.into_iter().collect();
            self.flush_from_faces();
        }
        true
    }

    /// Connects two selected edge loops (both closed, or both open chains) with a strip of quads.
    pub fn bridge_loops(&mut self) -> Result<usize, &'static str> {
        let mut adj: HashMap<u32, Vec<u32>> = HashMap::new();
        for e in &self.edges {
            if self.sel_v.contains(&e.a) && self.sel_v.contains(&e.b) {
                adj.entry(e.a).or_default().push(e.b);
                adj.entry(e.b).or_default().push(e.a);
            }
        }
        if adj.is_empty() {
            return Err("select two edge loops");
        }
        if adj.values().any(|v| v.len() > 2) {
            return Err("the selection must be simple loops or chains");
        }
        // Order every connected piece; open chains are walked from one of their ends.
        let mut keys: Vec<u32> = adj.keys().copied().collect();
        keys.sort_by_key(|k| (adj[k].len() != 1, *k));
        let mut seen: HashSet<u32> = HashSet::new();
        let mut loops: Vec<(Vec<u32>, bool)> = Vec::new();
        for &s in &keys {
            if seen.contains(&s) {
                continue;
            }
            let mut order = vec![s];
            seen.insert(s);
            let (mut prev, mut cur) = (u32::MAX, s);
            loop {
                let next = adj[&cur].iter().copied().find(|&n| n != prev && !seen.contains(&n));
                match next {
                    Some(n) => {
                        order.push(n);
                        seen.insert(n);
                        prev = cur;
                        cur = n;
                    }
                    None => break,
                }
            }
            let closed = order.len() >= 3 && adj[&cur].len() == 2 && adj[&cur].contains(&s);
            loops.push((order, closed));
        }
        if loops.len() != 2 {
            return Err("select exactly two edge loops");
        }
        let (a, ca) = loops.remove(0);
        let (b, cb) = loops.remove(0);
        if ca != cb {
            return Err("both must be closed loops or both open chains");
        }
        if a.len() != b.len() {
            return Err("the loops need the same number of vertices");
        }
        let n = a.len();
        let pick = |off: usize, rev: bool, i: usize| -> usize {
            if ca {
                if rev { (off + n - i % n) % n } else { (off + i) % n }
            } else if rev {
                n - 1 - i
            } else {
                i
            }
        };
        // Choose the start offset and direction that keep the strip untwisted.
        let mut best = (f32::MAX, 0usize, false);
        let offsets = if ca { n } else { 1 };
        for rev in [false, true] {
            for off in 0..offsets {
                let cost: f32 = (0..n)
                    .map(|i| (self.verts[a[i] as usize] - self.verts[b[pick(off, rev, i)] as usize]).length_squared())
                    .sum();
                if cost < best.0 {
                    best = (cost, off, rev);
                }
            }
        }
        let (_, off, rev) = best;
        let segs = if ca { n } else { n - 1 };
        for i in 0..segs {
            let i2 = (i + 1) % n;
            let (j, j2) = (pick(off, rev, i), pick(off, rev, i2));
            self.faces.push(vec![a[i], a[i2], b[j2], b[j]]);
        }
        self.rebuild_edges();
        self.recalc_outside();
        self.flush_from_verts();
        Ok(segs)
    }

    /// Lathe: sweeps the selected edges around `axis` through `center`.
    pub fn spin(&mut self, axis: Vec3, center: Vec3, angle_deg: f32, steps: usize) -> bool {
        let steps = steps.clamp(2, 256);
        let axis = axis.normalize_or_zero();
        if axis == Vec3::ZERO || angle_deg.abs() < 1e-3 {
            return false;
        }
        let profile: Vec<(u32, u32)> = self
            .edges
            .iter()
            .filter(|e| self.sel_v.contains(&e.a) && self.sel_v.contains(&e.b))
            .map(|e| (e.a, e.b))
            .collect();
        if profile.is_empty() {
            return false;
        }
        let mut vs: Vec<u32> = profile.iter().flat_map(|&(a, b)| [a, b]).collect();
        vs.sort_unstable();
        vs.dedup();

        let full = angle_deg.abs() >= 359.99;
        let rings = if full { steps - 1 } else { steps };
        let step = angle_deg.to_radians() / steps as f32;
        let mut ring: Vec<HashMap<u32, u32>> = Vec::with_capacity(rings + 1);
        ring.push(vs.iter().map(|&v| (v, v)).collect());
        for k in 1..=rings {
            let q = Quat::from_axis_angle(axis, step * k as f32);
            let mut m: HashMap<u32, u32> = HashMap::with_capacity(vs.len());
            for &v in &vs {
                let d = self.verts[v as usize] - center;
                let on_axis = (d - axis * d.dot(axis)).length() < 1e-5;
                if on_axis {
                    m.insert(v, v);
                } else {
                    let id = self.verts.len() as u32;
                    self.verts.push(center + q * d);
                    m.insert(v, id);
                }
            }
            ring.push(m);
        }
        for &(a, b) in &profile {
            for k in 0..steps {
                let k2 = if k + 1 <= rings { k + 1 } else { 0 };
                let mut q = vec![ring[k][&a], ring[k][&b], ring[k2][&b], ring[k2][&a]];
                q.dedup();
                while q.len() > 1 && q.first() == q.last() {
                    q.pop();
                }
                if q.len() >= 3 {
                    self.faces.push(q);
                }
            }
        }
        self.sel_f.clear();
        self.sel_v = if full { HashSet::new() } else { ring[rings].values().copied().collect() };
        self.rebuild_edges();
        self.recalc_outside();
        self.flush_from_verts();
        true
    }

    /// Shrink / Fatten: moves the selection (or everything) along its vertex normals.
    pub fn inflate(&mut self, amount: f32) -> bool {
        if self.verts.is_empty() || amount == 0.0 {
            return false;
        }
        let mut vn = vec![Vec3::ZERO; self.verts.len()];
        for fi in 0..self.faces.len() {
            let n = self.face_normal(fi);
            for &v in &self.faces[fi] {
                vn[v as usize] += n;
            }
        }
        let all = self.sel_v.is_empty();
        let mut any = false;
        for i in 0..self.verts.len() {
            if !all && !self.sel_v.contains(&(i as u32)) {
                continue;
            }
            let n = vn[i].normalize_or_zero();
            if n != Vec3::ZERO {
                self.verts[i] += n * amount;
                any = true;
            }
        }
        any
    }

    /// Adds the edge ring (the parallel edges across quads) of the selected edges to the selection.
    pub fn select_ring(&mut self) -> bool {
        let emap = self.edge_map();
        let starts: Vec<(u32, u32, u32, u32)> = self
            .edges
            .iter()
            .filter(|e| self.sel_v.contains(&e.a) && self.sel_v.contains(&e.b))
            .map(|e| (e.a, e.b, e.f0, e.f1))
            .collect();
        if starts.is_empty() {
            return false;
        }
        let mut ring: HashSet<(u32, u32)> = HashSet::new();
        let mut visited: HashSet<u32> = HashSet::new();
        for (a, b, f0, f1) in starts {
            ring.insert((a, b));
            let mut stack: Vec<(u32, (u32, u32))> = Vec::new();
            for f in [f0, f1] {
                if f != NONE {
                    stack.push((f, (a, b)));
                }
            }
            while let Some((fi, (ea, eb))) = stack.pop() {
                if visited.contains(&fi) {
                    continue;
                }
                let f = &self.faces[fi as usize];
                if f.len() != 4 {
                    continue;
                }
                let Some(i) = (0..4).find(|&i| key(f[i], f[(i + 1) % 4]) == (ea, eb)) else { continue };
                visited.insert(fi);
                let opp = key(f[(i + 2) % 4], f[(i + 3) % 4]);
                ring.insert(opp);
                let e = self.edges[emap[&opp]];
                let other = if e.f0 == fi { e.f1 } else { e.f0 };
                if other != NONE {
                    stack.push((other, opp));
                }
            }
        }
        for &(a, b) in &ring {
            self.sel_v.insert(a);
            self.sel_v.insert(b);
        }
        self.flush_from_verts();
        true
    }

    /// Collapse: every connected group of selected edges becomes a single vertex at its centre.
    pub fn collapse(&mut self) -> bool {
        fn find(p: &mut [u32], mut x: u32) -> u32 {
            while p[x as usize] != x {
                let g = p[p[x as usize] as usize];
                p[x as usize] = g;
                x = g;
            }
            x
        }
        let n = self.verts.len();
        let mut parent: Vec<u32> = (0..n as u32).collect();
        let mut any = false;
        for e in &self.edges {
            if self.sel_v.contains(&e.a) && self.sel_v.contains(&e.b) {
                let (ra, rb) = (find(&mut parent, e.a), find(&mut parent, e.b));
                if ra != rb {
                    parent[ra as usize] = rb;
                }
                any = true;
            }
        }
        if !any {
            return false;
        }
        let mut sel: Vec<u32> = self.sel_v.iter().copied().collect();
        sel.sort_unstable();
        let mut sum: HashMap<u32, (Vec3, u32)> = HashMap::new();
        let mut rep: HashMap<u32, u32> = HashMap::new();
        let mut remap: Vec<u32> = (0..n as u32).collect();
        for &v in &sel {
            let r = find(&mut parent, v);
            let s = sum.entry(r).or_insert((Vec3::ZERO, 0));
            s.0 += self.verts[v as usize];
            s.1 += 1;
            let target = *rep.entry(r).or_insert(v);
            remap[v as usize] = target;
        }
        for (r, (s, c)) in &sum {
            let t = rep[r];
            self.verts[t as usize] = *s / *c as f32;
        }
        self.apply_remap(&remap);
        true
    }

    /// Merge: all selected vertices collapse to the point `p`.
    pub fn merge_at(&mut self, p: Vec3) -> bool {
        if self.sel_v.len() < 2 {
            return false;
        }
        let first = *self.sel_v.iter().min().unwrap();
        self.verts[first as usize] = p;
        let mut remap: Vec<u32> = (0..self.verts.len() as u32).collect();
        for &v in &self.sel_v {
            remap[v as usize] = first;
        }
        self.apply_remap(&remap);
        true
    }

    /// Cuts the edge ring through the edge (a, b).
    pub fn loop_cut_at(&mut self, a: u32, b: u32, cuts: usize) -> bool {
        self.sel_v.clear();
        self.sel_v.insert(a);
        self.sel_v.insert(b);
        self.flush_from_verts();
        self.loop_cut(cuts)
    }
}

impl ModelState {
    pub fn op_subdivide_flat(&mut self) {
        self.apply("Subdivide", |m| m.subdivide_flat());
    }

    pub fn op_bridge(&mut self) {
        if self.modal.is_some() {
            return;
        }
        self.push_undo();
        match self.mesh.bridge_loops() {
            Ok(n) => {
                self.needs_sync = true;
                self.log(format!("Bridge: {n} faces"));
            }
            Err(msg) => {
                self.drop_undo();
                self.status = format!("Bridge: {msg}");
            }
        }
    }

    pub fn op_spin(&mut self, axis: usize, angle: f32, steps: usize) {
        let a = match axis {
            0 => Vec3::X,
            1 => Vec3::Y,
            _ => Vec3::Z,
        };
        let c = self.cursor;
        self.apply("Spin", move |m| m.spin(a, c, angle, steps));
    }

    pub fn op_inflate(&mut self, amount: f32) {
        self.apply("Shrink / Fatten", move |m| m.inflate(amount));
    }

    pub fn select_ring_edges(&mut self) {
        if self.modal.is_some() {
            return;
        }
        if !self.mesh.select_ring() {
            self.status = "Select an edge first".into();
        }
    }

    pub fn op_collapse(&mut self) {
        self.apply("Collapse", |m| m.collapse());
    }

    pub fn op_merge_cursor(&mut self) {
        let c = self.cursor;
        self.apply("Merge at Cursor", move |m| m.merge_at(c));
    }

    /// Ctrl+R: cuts the edge ring of the edge under the mouse (falls back to the selected edge).
    pub fn op_loop_cut_at(&mut self, mouse: Vec2) {
        if self.modal.is_some() {
            return;
        }
        let mut best: (f32, Option<(u32, u32)>) = (40.0, None);
        if self.cache_ok() {
            for e in &self.mesh.edges {
                let vis = self.xray
                    || self.front[e.f0 as usize]
                    || (e.f1 != NONE && self.front[e.f1 as usize]);
                if !vis {
                    continue;
                }
                if let (Some(a), Some(b)) = (self.proj[e.a as usize], self.proj[e.b as usize]) {
                    let d = dist_seg(mouse, a, b);
                    if d < best.0 {
                        best = (d, Some((e.a, e.b)));
                    }
                }
            }
        }
        let n = self.cuts;
        match best.1 {
            Some((a, b)) => self.apply("Loop Cut", move |m| m.loop_cut_at(a, b, n)),
            None => self.op_loop_cut(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::mesh::{cube, EditMesh};
    use crate::shared::geometry::ear_clip;
    use glam::Vec3;

    #[test]
    fn flat_subdivide_cube() {
        let mut m = cube();
        assert!(m.subdivide_flat());
        assert_eq!((m.verts.len(), m.faces.len()), (26, 24));
    }

    #[test]
    fn ear_clip_concave_l_shape() {
        let pts = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
        ];
        let mut out = Vec::new();
        ear_clip(&pts, &mut out);
        assert_eq!(out.len(), 12);
        let area: f32 = out
            .chunks_exact(3)
            .map(|t| {
                let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
                (b - a).cross(c - a).length() * 0.5
            })
            .sum();
        assert!((area - 3.0).abs() < 1e-4);
    }

    #[test]
    fn weld_across_cell_border() {
        let mut m = EditMesh::default();
        m.verts = vec![
            Vec3::new(0.00004, 0.0, 0.0),
            Vec3::new(0.00006, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ];
        m.faces = vec![vec![0, 2, 3], vec![1, 3, 2]];
        m.rebuild_edges();
        m.weld(0.0001);
        assert_eq!(m.verts.len(), 3);
    }

    #[test]
    fn bridge_two_squares() {
        let mut m = EditMesh::default();
        for y in [0.0f32, 1.0] {
            m.verts.push(Vec3::new(0.0, y, 0.0));
            m.verts.push(Vec3::new(1.0, y, 0.0));
            m.verts.push(Vec3::new(1.0, y, 1.0));
            m.verts.push(Vec3::new(0.0, y, 1.0));
        }
        m.faces = vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]];
        m.rebuild_edges();
        m.select_all();
        assert_eq!(m.bridge_loops(), Ok(4));
        assert_eq!(m.faces.len(), 6);
    }

    #[test]
    fn spin_edge_full_turn() {
        let mut m = EditMesh::default();
        m.verts = vec![Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
        m.faces = vec![vec![0, 1, 2]];
        m.rebuild_edges();
        m.sel_v.insert(0);
        m.sel_v.insert(1);
        assert!(m.spin(Vec3::Y, Vec3::ZERO, 360.0, 4));
        assert_eq!((m.verts.len(), m.faces.len()), (9, 5));
    }
}