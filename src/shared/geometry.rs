//! Geometry helpers shared by several workspaces.

use glam::Vec3;

// Polygon triangulation (ear clipping)

fn newell(pts: &[Vec3]) -> Vec3 {
    let mut n = Vec3::ZERO;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        n += Vec3::new((a.y - b.y) * (a.z + b.z), (a.z - b.z) * (a.x + b.x), (a.x - b.x) * (a.y + b.y));
    }
    n
}

/// Triangulates one planar polygon (convex or concave). `out` receives index triples into
/// `pts`, keeping the polygon's winding. Convex quads take a fast path.
pub fn ear_clip(pts: &[Vec3], out: &mut Vec<u32>) {
    let n = pts.len();
    if n < 3 {
        return;
    }
    if n == 3 {
        out.extend_from_slice(&[0, 1, 2]);
        return;
    }
    let nrm = newell(pts);
    if n == 4 {
        let convex = (0..4).all(|i| {
            let (a, b, c) = (pts[i], pts[(i + 1) % 4], pts[(i + 2) % 4]);
            (b - a).cross(c - b).dot(nrm) > 0.0
        });
        if convex {
            out.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            return;
        }
    }
    // Drop the dominant axis: the polygon becomes a 2D polygon with the same winding.
    let (ax, ay, az) = (nrm.x.abs(), nrm.y.abs(), nrm.z.abs());
    let axis = if ax >= ay && ax >= az { 0 } else if ay >= az { 1 } else { 2 };
    let p2: Vec<[f32; 2]> = pts
        .iter()
        .map(|p| match axis {
            0 => [p.y, p.z],
            1 => [p.z, p.x],
            _ => [p.x, p.y],
        })
        .collect();
    let sign = if nrm[axis] >= 0.0 { 1.0 } else { -1.0 };
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| -> f32 {
        ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) * sign
    };

    let mut idx: Vec<u32> = (0..n as u32).collect();
    let mut guard = 0usize;
    while idx.len() > 3 && guard < n * n + 8 {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (p2[ia as usize], p2[ib as usize], p2[ic as usize]);
            if cross(a, b, c) <= 1e-12 {
                continue; // reflex or degenerate corner
            }
            let mut blocked = false;
            for &j in &idx {
                if j == ia || j == ib || j == ic {
                    continue;
                }
                let p = p2[j as usize];
                if cross(a, b, p) > 1e-12 && cross(b, c, p) > 1e-12 && cross(c, a, p) > 1e-12 {
                    blocked = true;
                    break;
                }
            }
            if blocked {
                continue;
            }
            out.extend_from_slice(&[ia, ib, ic]);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            // Numerically stuck (self-touching polygon): cut off any corner so we always finish.
            let m = idx.len();
            out.extend_from_slice(&[idx[m - 1], idx[0], idx[1]]);
            idx.remove(0);
        }
    }
    if idx.len() == 3 {
        out.extend_from_slice(&[idx[0], idx[1], idx[2]]);
    }
}