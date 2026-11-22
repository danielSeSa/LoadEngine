//! Pure raster algorithms. Every function edits the *active layer* of an `ImageDocument`
//! through undoable edit sessions, honours the selection, and only marks dirty rects.

use std::collections::HashMap;

use super::canvas::{
    composite_px, copy_region, ellipse_sd, tile_rect, BlendMode, ImageDocument, PxRect, SelOp, Selection, TILE,
};

#[derive(Clone, Copy, Debug)]
pub struct PaintStyle {
    pub color: [u8; 4],
    pub opacity: f32,
    pub mode: BlendMode,
}

impl PaintStyle {
    #[allow(dead_code)]
    pub fn solid(color: [u8; 4]) -> Self {
        Self { color, opacity: 1.0, mode: BlendMode::Normal }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BrushKind {
    Paint,
    Erase,
}

#[derive(Clone, Copy, Debug)]
pub struct BrushSettings {
    /// Diameter in pixels.
    pub size: f32,
    /// 0 = fully soft, 1 = hard edge.
    pub hardness: f32,
    /// Per-dab strength; dabs accumulate up to the stroke opacity.
    pub flow: f32,
    /// Dab distance as a fraction of the diameter.
    pub spacing: f32,
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self { size: 24.0, hardness: 0.6, flow: 1.0, spacing: 0.2 }
    }
}

// =====================================================================
//  Brush / eraser (stroke coverage buffer: opacity caps the *whole* stroke)
// =====================================================================

struct StrokeTile {
    orig: Vec<u8>,
    cov: Vec<u16>,
}

pub struct Stroke {
    kind: BrushKind,
    s: BrushSettings,
    style: PaintStyle,
    tiles: HashMap<u32, StrokeTile>,
    last: Option<(f32, f32)>,
    carry: f32,
}

impl Stroke {
    pub fn begin(
        doc: &mut ImageDocument,
        kind: BrushKind,
        settings: BrushSettings,
        style: PaintStyle,
        label: &str,
    ) -> Option<Stroke> {
        if !doc.can_paint() {
            return None;
        }
        doc.begin_edit(label);
        let mut s = settings;
        s.size = s.size.clamp(1.0, 1024.0);
        s.spacing = s.spacing.clamp(0.02, 2.0);
        Some(Stroke { kind, s, style, tiles: HashMap::new(), last: None, carry: 0.0 })
    }

    pub fn add_point(&mut self, doc: &mut ImageDocument, x: f32, y: f32) {
        match self.last {
            None => {
                self.dab(doc, x, y);
                self.last = Some((x, y));
            }
            Some((lx, ly)) => {
                let (dx, dy) = (x - lx, y - ly);
                let dist = (dx * dx + dy * dy).sqrt();
                if dist <= 0.0 {
                    return;
                }
                let step = (self.s.size * self.s.spacing).max(1.0);
                let mut d = step - self.carry;
                while d <= dist {
                    let f = d / dist;
                    self.dab(doc, lx + dx * f, ly + dy * f);
                    d += step;
                }
                self.carry = dist - (d - step);
                self.last = Some((x, y));
            }
        }
    }

    pub fn finish(self, doc: &mut ImageDocument) {
        doc.end_edit();
    }

    fn dab(&mut self, doc: &mut ImageDocument, cx: f32, cy: f32) {
        let r = (self.s.size * 0.5).max(0.5);
        let (w, h) = (doc.width as i32, doc.height as i32);
        let mut bb = PxRect::from_f32(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0).clamp(doc.width, doc.height);
        if let Some(sel) = &doc.selection {
            bb = bb.intersect(sel.bounds);
        }
        if bb.is_empty() {
            return;
        }
        doc.touch(bb);
        let inner = r * self.s.hardness.clamp(0.0, 1.0);
        let flow = self.s.flow.clamp(0.0, 1.0);
        let opacity = self.style.opacity.clamp(0.0, 1.0);
        let (kind, style) = (self.kind, self.style);
        let tiles_x = (w + TILE - 1) / TILE;
        {
            let Some(ctx) = doc.paint_ctx() else { return };
            for ty in bb.y0 / TILE..=(bb.y1 - 1) / TILE {
                for tx in bb.x0 / TILE..=(bb.x1 - 1) / TILE {
                    let tr = tile_rect(tx, ty, w as u32, h as u32);
                    let id = (ty * tiles_x + tx) as u32;
                    let tile = self.tiles.entry(id).or_insert_with(|| StrokeTile {
                        orig: copy_region(ctx.px, w as usize, tr),
                        cov: vec![0u16; (tr.width() * tr.height()) as usize],
                    });
                    let rr = bb.intersect(tr);
                    let tw = tr.width();
                    for y in rr.y0..rr.y1 {
                        for x in rr.x0..rr.x1 {
                            let fx = x as f32 + 0.5 - cx;
                            let fy = y as f32 + 0.5 - cy;
                            let d = (fx * fx + fy * fy).sqrt();
                            let edge = (r - d + 0.5).clamp(0.0, 1.0);
                            if edge <= 0.0 {
                                continue;
                            }
                            let fall = if d <= inner {
                                1.0
                            } else {
                                let t = ((d - inner) / (r - inner).max(0.5)).min(1.0);
                                1.0 - t * t * (3.0 - 2.0 * t)
                            };
                            let sc = ctx.sel_cov(x, y);
                            if sc == 0 {
                                continue;
                            }
                            let a = edge * fall * flow * (sc as f32 / 255.0);
                            if a <= 0.0005 {
                                continue;
                            }
                            let ti = ((y - tr.y0) * tw + (x - tr.x0)) as usize;
                            let c = tile.cov[ti] as f32 / 65535.0;
                            let nc = c + (1.0 - c) * a;
                            tile.cov[ti] = (nc * 65535.0 + 0.5) as u16;
                            let eff = nc.min(opacity);
                            let oi = ti * 4;
                            let pi = ((y * w + x) * 4) as usize;
                            match kind {
                                BrushKind::Paint => {
                                    let a_s = (eff * style.color[3] as f32 + 0.5) as u32;
                                    let mut p = [tile.orig[oi], tile.orig[oi + 1], tile.orig[oi + 2], tile.orig[oi + 3]];
                                    composite_px(
                                        &mut p,
                                        style.color[0] as u32,
                                        style.color[1] as u32,
                                        style.color[2] as u32,
                                        a_s,
                                        style.mode,
                                    );
                                    ctx.px[pi..pi + 4].copy_from_slice(&p);
                                }
                                BrushKind::Erase => {
                                    let na = (tile.orig[oi + 3] as f32 * (1.0 - eff) + 0.5) as u8;
                                    ctx.px[pi..pi + 3].copy_from_slice(&tile.orig[oi..oi + 3]);
                                    ctx.px[pi + 3] = na;
                                }
                            }
                        }
                    }
                }
            }
        }
        doc.mark_dirty(bb);
    }
}

// =====================================================================
//  Generic single-pass painter used by shapes, gradient, text, fill rect
// =====================================================================

/// `f(x, y)` gets the pixel centre and returns `(rgb, alpha 0..=1)`.
fn shape_pass(
    doc: &mut ImageDocument,
    region: PxRect,
    label: &str,
    style: &PaintStyle,
    f: impl Fn(f32, f32) -> ([u8; 3], f32),
) -> bool {
    if !doc.can_paint() {
        return false;
    }
    let mut region = region.clamp(doc.width, doc.height);
    if let Some(sel) = &doc.selection {
        region = region.intersect(sel.bounds);
    }
    if region.is_empty() {
        return false;
    }
    doc.begin_edit(label);
    doc.touch(region);
    let opacity = style.opacity.clamp(0.0, 1.0);
    if let Some(ctx) = doc.paint_ctx() {
        let w = ctx.w;
        for y in region.y0..region.y1 {
            for x in region.x0..region.x1 {
                let (rgb, alpha) = f(x as f32 + 0.5, y as f32 + 0.5);
                if alpha <= 0.0 {
                    continue;
                }
                let sc = ctx.sel_cov(x, y);
                if sc == 0 {
                    continue;
                }
                let a = (alpha * opacity * sc as f32 + 0.5) as u32;
                if a == 0 {
                    continue;
                }
                let i = ((y * w + x) * 4) as usize;
                composite_px(&mut ctx.px[i..i + 4], rgb[0] as u32, rgb[1] as u32, rgb[2] as u32, a, style.mode);
            }
        }
    }
    doc.mark_dirty(region);
    doc.end_edit();
    true
}

pub fn fill_rect(doc: &mut ImageDocument, r: PxRect, style: &PaintStyle) -> bool {
    let rgb = [style.color[0], style.color[1], style.color[2]];
    let a = style.color[3] as f32 / 255.0;
    shape_pass(doc, r, "Fill rectangle", style, |_, _| (rgb, a))
}

pub fn draw_line(doc: &mut ImageDocument, a: (f32, f32), b: (f32, f32), width: f32, style: &PaintStyle) -> bool {
    let brush = BrushSettings { size: width.max(1.0), hardness: 1.0, flow: 1.0, spacing: 0.1 };
    let Some(mut st) = Stroke::begin(doc, BrushKind::Paint, brush, *style, "Line") else { return false };
    st.add_point(doc, a.0, a.1);
    st.add_point(doc, b.0, b.1);
    st.finish(doc);
    true
}

pub fn draw_rect(
    doc: &mut ImageDocument,
    a: (f32, f32),
    b: (f32, f32),
    filled: bool,
    width: f32,
    style: &PaintStyle,
) -> bool {
    let r = PxRect::new(a.0.round() as i32, a.1.round() as i32, b.0.round() as i32, b.1.round() as i32);
    if filled {
        return fill_rect(doc, r, style);
    }
    let (x0, y0, x1, y1) = (r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32);
    let brush = BrushSettings { size: width.max(1.0), hardness: 1.0, flow: 1.0, spacing: 0.1 };
    let Some(mut st) = Stroke::begin(doc, BrushKind::Paint, brush, *style, "Rectangle") else { return false };
    for p in [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)] {
        st.add_point(doc, p.0, p.1);
    }
    st.finish(doc);
    true
}

pub fn draw_ellipse(
    doc: &mut ImageDocument,
    a: (f32, f32),
    b: (f32, f32),
    filled: bool,
    width: f32,
    style: &PaintStyle,
) -> bool {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    let (rx, ry) = (((x1 - x0) * 0.5).max(0.5), ((y1 - y0) * 0.5).max(0.5));
    let pad = width * 0.5 + 2.0;
    let region = PxRect::from_f32(x0 - pad, y0 - pad, x1 + pad, y1 + pad);
    let rgb = [style.color[0], style.color[1], style.color[2]];
    let ca = style.color[3] as f32 / 255.0;
    shape_pass(doc, region, "Ellipse", style, move |x, y| {
        let sd = ellipse_sd(x - cx, y - cy, rx, ry);
        let cov = if filled { (0.5 - sd).clamp(0.0, 1.0) } else { (width * 0.5 + 0.5 - sd.abs()).clamp(0.0, 1.0) };
        (rgb, cov * ca)
    })
}

pub fn gradient(
    doc: &mut ImageDocument,
    a: (f32, f32),
    b: (f32, f32),
    c0: [u8; 4],
    c1: [u8; 4],
    style: &PaintStyle,
) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let full = doc.full_rect();
    shape_pass(doc, full, "Gradient", style, move |x, y| {
        let t = if len2 < 1e-6 { 0.0 } else { (((x - a.0) * dx + (y - a.1) * dy) / len2).clamp(0.0, 1.0) };
        let l = |i: usize| (c0[i] as f32 + (c1[i] as f32 - c0[i] as f32) * t + 0.5) as u8;
        ([l(0), l(1), l(2)], (c0[3] as f32 + (c1[3] as f32 - c0[3] as f32) * t) / 255.0)
    })
}

// =====================================================================
//  Flood fill (scanline, explicit stack, bitset visited)
// =====================================================================

fn close(a: &[u8], t: &[u8; 4], tol: i32) -> bool {
    if a[3] == 0 && t[3] == 0 {
        return true;
    }
    (0..4).all(|c| (a[c] as i32 - t[c] as i32).abs() <= tol)
}

pub fn flood_fill(
    doc: &mut ImageDocument,
    sx: i32,
    sy: i32,
    style: &PaintStyle,
    tolerance: u8,
    contiguous: bool,
) -> Option<PxRect> {
    if !doc.can_paint() {
        return None;
    }
    let (w, h) = (doc.width as i32, doc.height as i32);
    if sx < 0 || sy < 0 || sx >= w || sy >= h {
        return None;
    }
    let mut spans: Vec<(i32, i32, i32)> = Vec::new();
    let mut bounds = PxRect::EMPTY;
    {
        let px = doc.layer_pixels();
        let sel = doc.selection.as_ref();
        let si = ((sy * w + sx) * 4) as usize;
        let target = [px[si], px[si + 1], px[si + 2], px[si + 3]];
        let tol = tolerance as i32;
        let near = |x: i32, y: i32| -> bool {
            let i = ((y * w + x) * 4) as usize;
            close(&px[i..i + 4], &target, tol) && sel.map_or(true, |s| s.coverage(x, y) > 0)
        };
        if contiguous {
            let mut visited = vec![0u64; ((w as usize * h as usize) + 63) / 64];
            let ok = |x: i32, y: i32, v: &[u64]| -> bool {
                let idx = (y * w + x) as usize;
                ((v[idx >> 6] >> (idx & 63)) & 1) == 0 && near(x, y)
            };
            let mut stack: Vec<(i32, i32)> = vec![(sx, sy)];
            while let Some((x, y)) = stack.pop() {
                if !ok(x, y, &visited) {
                    continue;
                }
                let mut xl = x;
                while xl > 0 && ok(xl - 1, y, &visited) {
                    xl -= 1;
                }
                let mut xr = x;
                while xr + 1 < w && ok(xr + 1, y, &visited) {
                    xr += 1;
                }
                for xx in xl..=xr {
                    let idx = (y * w + xx) as usize;
                    visited[idx >> 6] |= 1u64 << (idx & 63);
                }
                spans.push((y, xl, xr));
                bounds = bounds.union(PxRect { x0: xl, y0: y, x1: xr + 1, y1: y + 1 });
                for ny in [y - 1, y + 1] {
                    if ny < 0 || ny >= h {
                        continue;
                    }
                    let mut in_run = false;
                    for xx in xl..=xr {
                        if ok(xx, ny, &visited) {
                            if !in_run {
                                stack.push((xx, ny));
                                in_run = true;
                            }
                        } else {
                            in_run = false;
                        }
                    }
                }
            }
        } else {
            for y in 0..h {
                let mut x = 0;
                while x < w {
                    if near(x, y) {
                        let s = x;
                        while x < w && near(x, y) {
                            x += 1;
                        }
                        spans.push((y, s, x - 1));
                        bounds = bounds.union(PxRect { x0: s, y0: y, x1: x, y1: y + 1 });
                    } else {
                        x += 1;
                    }
                }
            }
        }
    }
    if spans.is_empty() {
        return None;
    }
    doc.begin_edit("Paint bucket");
    doc.touch(bounds);
    if let Some(ctx) = doc.paint_ctx() {
        let a0 = style.opacity.clamp(0.0, 1.0) * style.color[3] as f32;
        for &(y, xl, xr) in &spans {
            for x in xl..=xr {
                let a = (a0 * ctx.sel_cov(x, y) as f32 / 255.0 + 0.5) as u32;
                if a == 0 {
                    continue;
                }
                let i = ((y * w + x) * 4) as usize;
                composite_px(
                    &mut ctx.px[i..i + 4],
                    style.color[0] as u32,
                    style.color[1] as u32,
                    style.color[2] as u32,
                    a,
                    style.mode,
                );
            }
        }
    }
    doc.mark_dirty(bounds);
    doc.end_edit();
    Some(bounds)
}

// =====================================================================
//  Eyedropper
// =====================================================================

pub fn eyedrop(doc: &mut ImageDocument, x: i32, y: i32, from_composite: bool) -> Option<[u8; 4]> {
    doc.refresh();
    doc.sample(x, y, from_composite)
}

// =====================================================================
//  Selection tools
// =====================================================================

pub fn marquee_rect(a: (f32, f32), b: (f32, f32), w: u32, h: u32) -> Option<Selection> {
    let r = PxRect::new(a.0.round() as i32, a.1.round() as i32, b.0.round() as i32, b.1.round() as i32).clamp(w, h);
    if r.is_empty() { None } else { Some(Selection::rect(r)) }
}

pub fn marquee_ellipse(a: (f32, f32), b: (f32, f32), w: u32, h: u32) -> Option<Selection> {
    let r = PxRect::new(a.0.round() as i32, a.1.round() as i32, b.0.round() as i32, b.1.round() as i32).clamp(w, h);
    if r.is_empty() { None } else { Some(Selection::ellipse(r)) }
}

pub fn lasso(points: &[(f32, f32)], w: u32, h: u32) -> Option<Selection> {
    Selection::polygon(points, w, h)
}

pub fn apply_selection(doc: &mut ImageDocument, new: Option<Selection>, op: SelOp) {
    let old = doc.selection.clone();
    let result = match op {
        SelOp::Replace => new,
        SelOp::Add => match (old.as_ref(), new.as_ref()) {
            (Some(a), Some(b)) => a.combine(b, SelOp::Add),
            (None, Some(b)) => Some(b.clone()),
            (Some(a), None) => Some(a.clone()),
            (None, None) => None,
        },
        SelOp::Subtract => match (old.as_ref(), new.as_ref()) {
            (Some(a), Some(b)) => a.combine(b, SelOp::Subtract),
            (a, _) => a.cloned(),
        },
    };
    doc.set_selection(result, "Select");
}

pub fn select_all(doc: &mut ImageDocument) {
    let r = doc.full_rect();
    doc.set_selection(Some(Selection::rect(r)), "Select all");
}

pub fn deselect(doc: &mut ImageDocument) {
    doc.set_selection(None, "Deselect");
}

pub fn invert_selection(doc: &mut ImageDocument) {
    let (w, h) = (doc.width, doc.height);
    let inv = match &doc.selection {
        Some(s) => s.inverted(w, h),
        None => Some(Selection::rect(doc.full_rect())),
    };
    doc.set_selection(inv, "Invert selection");
}

/// Erase the selection (or the whole layer if nothing is selected).
pub fn clear_selection_content(doc: &mut ImageDocument) -> bool {
    if !doc.can_paint() {
        return false;
    }
    let full = doc.full_rect();
    let region = doc.selection.as_ref().map_or(full, |s| s.bounds.intersect(full));
    if region.is_empty() {
        return false;
    }
    doc.begin_edit("Clear");
    doc.touch(region);
    if let Some(ctx) = doc.paint_ctx() {
        for y in region.y0..region.y1 {
            for x in region.x0..region.x1 {
                let cov = ctx.sel_cov(x, y);
                if cov == 0 {
                    continue;
                }
                let i = ((y * ctx.w + x) * 4 + 3) as usize;
                ctx.px[i] = ((ctx.px[i] as u32 * (255 - cov) + 127) / 255) as u8;
            }
        }
    }
    doc.mark_dirty(region);
    doc.end_edit();
    true
}

pub fn fill_selection(doc: &mut ImageDocument, style: &PaintStyle) -> bool {
    let full = doc.full_rect();
    fill_rect(doc, full, style)
}

// =====================================================================
//  Text (built-in 5x7 ASCII bitmap font, integer scaled)
// =====================================================================

/// Classic 5x7 font; each glyph is 5 columns, bit 0 = top row. Characters 32..=126.
const FONT: [[u8; 5]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00], [0x00, 0x00, 0x5F, 0x00, 0x00], [0x00, 0x07, 0x00, 0x07, 0x00],
    [0x14, 0x7F, 0x14, 0x7F, 0x14], [0x24, 0x2A, 0x7F, 0x2A, 0x12], [0x23, 0x13, 0x08, 0x64, 0x62],
    [0x36, 0x49, 0x56, 0x20, 0x50], [0x00, 0x08, 0x07, 0x03, 0x00], [0x00, 0x1C, 0x22, 0x41, 0x00],
    [0x00, 0x41, 0x22, 0x1C, 0x00], [0x2A, 0x1C, 0x7F, 0x1C, 0x2A], [0x08, 0x08, 0x3E, 0x08, 0x08],
    [0x00, 0x80, 0x70, 0x30, 0x00], [0x08, 0x08, 0x08, 0x08, 0x08], [0x00, 0x00, 0x60, 0x60, 0x00],
    [0x20, 0x10, 0x08, 0x04, 0x02], [0x3E, 0x51, 0x49, 0x45, 0x3E], [0x00, 0x42, 0x7F, 0x40, 0x00],
    [0x72, 0x49, 0x49, 0x49, 0x46], [0x21, 0x41, 0x49, 0x4D, 0x33], [0x18, 0x14, 0x12, 0x7F, 0x10],
    [0x27, 0x45, 0x45, 0x45, 0x39], [0x3C, 0x4A, 0x49, 0x49, 0x31], [0x41, 0x21, 0x11, 0x09, 0x07],
    [0x36, 0x49, 0x49, 0x49, 0x36], [0x46, 0x49, 0x49, 0x29, 0x1E], [0x00, 0x00, 0x14, 0x00, 0x00],
    [0x00, 0x40, 0x34, 0x00, 0x00], [0x00, 0x08, 0x14, 0x22, 0x41], [0x14, 0x14, 0x14, 0x14, 0x14],
    [0x00, 0x41, 0x22, 0x14, 0x08], [0x02, 0x01, 0x59, 0x09, 0x06], [0x3E, 0x41, 0x5D, 0x59, 0x4E],
    [0x7C, 0x12, 0x11, 0x12, 0x7C], [0x7F, 0x49, 0x49, 0x49, 0x36], [0x3E, 0x41, 0x41, 0x41, 0x22],
    [0x7F, 0x41, 0x41, 0x41, 0x3E], [0x7F, 0x49, 0x49, 0x49, 0x41], [0x7F, 0x09, 0x09, 0x09, 0x01],
    [0x3E, 0x41, 0x41, 0x51, 0x73], [0x7F, 0x08, 0x08, 0x08, 0x7F], [0x00, 0x41, 0x7F, 0x41, 0x00],
    [0x20, 0x40, 0x41, 0x3F, 0x01], [0x7F, 0x08, 0x14, 0x22, 0x41], [0x7F, 0x40, 0x40, 0x40, 0x40],
    [0x7F, 0x02, 0x1C, 0x02, 0x7F], [0x7F, 0x04, 0x08, 0x10, 0x7F], [0x3E, 0x41, 0x41, 0x41, 0x3E],
    [0x7F, 0x09, 0x09, 0x09, 0x06], [0x3E, 0x41, 0x51, 0x21, 0x5E], [0x7F, 0x09, 0x19, 0x29, 0x46],
    [0x26, 0x49, 0x49, 0x49, 0x32], [0x03, 0x01, 0x7F, 0x01, 0x03], [0x3F, 0x40, 0x40, 0x40, 0x3F],
    [0x1F, 0x20, 0x40, 0x20, 0x1F], [0x3F, 0x40, 0x38, 0x40, 0x3F], [0x63, 0x14, 0x08, 0x14, 0x63],
    [0x03, 0x04, 0x78, 0x04, 0x03], [0x61, 0x59, 0x49, 0x4D, 0x43], [0x00, 0x7F, 0x41, 0x41, 0x41],
    [0x02, 0x04, 0x08, 0x10, 0x20], [0x00, 0x41, 0x41, 0x41, 0x7F], [0x04, 0x02, 0x01, 0x02, 0x04],
    [0x40, 0x40, 0x40, 0x40, 0x40], [0x00, 0x03, 0x07, 0x08, 0x00], [0x20, 0x54, 0x54, 0x78, 0x40],
    [0x7F, 0x28, 0x44, 0x44, 0x38], [0x38, 0x44, 0x44, 0x44, 0x28], [0x38, 0x44, 0x44, 0x28, 0x7F],
    [0x38, 0x54, 0x54, 0x54, 0x18], [0x00, 0x08, 0x7E, 0x09, 0x02], [0x18, 0xA4, 0xA4, 0x9C, 0x78],
    [0x7F, 0x08, 0x04, 0x04, 0x78], [0x00, 0x44, 0x7D, 0x40, 0x00], [0x20, 0x40, 0x40, 0x3D, 0x00],
    [0x7F, 0x10, 0x28, 0x44, 0x00], [0x00, 0x41, 0x7F, 0x40, 0x00], [0x7C, 0x04, 0x78, 0x04, 0x78],
    [0x7C, 0x08, 0x04, 0x04, 0x78], [0x38, 0x44, 0x44, 0x44, 0x38], [0xFC, 0x18, 0x24, 0x24, 0x18],
    [0x18, 0x24, 0x24, 0x18, 0xFC], [0x7C, 0x08, 0x04, 0x04, 0x08], [0x48, 0x54, 0x54, 0x54, 0x24],
    [0x04, 0x04, 0x3F, 0x44, 0x24], [0x3C, 0x40, 0x40, 0x20, 0x7C], [0x1C, 0x20, 0x40, 0x20, 0x1C],
    [0x3C, 0x40, 0x30, 0x40, 0x3C], [0x44, 0x28, 0x10, 0x28, 0x44], [0x4C, 0x90, 0x90, 0x90, 0x7C],
    [0x44, 0x64, 0x54, 0x4C, 0x44], [0x00, 0x08, 0x36, 0x41, 0x00], [0x00, 0x00, 0x77, 0x00, 0x00],
    [0x00, 0x41, 0x36, 0x08, 0x00], [0x02, 0x01, 0x02, 0x04, 0x02],
];

pub fn draw_text(doc: &mut ImageDocument, text: &str, x: i32, y: i32, scale: u32, style: &PaintStyle) -> bool {
    let scale = scale.clamp(1, 32) as i32;
    let lines: Vec<Vec<usize>> = text
        .lines()
        .take(64)
        .map(|l| {
            l.chars()
                .take(256)
                .map(|c| {
                    let u = c as u32;
                    if (32..=126).contains(&u) { (u - 32) as usize } else { (b'?' - 32) as usize }
                })
                .collect()
        })
        .collect();
    let max_len = lines.iter().map(|l| l.len()).max().unwrap_or(0) as i32;
    if max_len == 0 {
        return false;
    }
    let (adv, line_h) = (6 * scale, 9 * scale);
    let region = PxRect { x0: x, y0: y, x1: x + max_len * adv, y1: y + lines.len() as i32 * line_h };
    let rgb = [style.color[0], style.color[1], style.color[2]];
    let ca = style.color[3] as f32 / 255.0;
    shape_pass(doc, region, "Text", style, move |fx, fy| {
        let (lx, ly) = (fx.floor() as i32 - x, fy.floor() as i32 - y);
        if lx < 0 || ly < 0 {
            return (rgb, 0.0);
        }
        let (line, ry) = (ly / line_h, (ly % line_h) / scale);
        let (ci, rx) = (lx / adv, (lx % adv) / scale);
        if ry >= 8 || rx >= 5 {
            return (rgb, 0.0);
        }
        match lines.get(line as usize).and_then(|l| l.get(ci as usize)) {
            Some(&g) if (FONT[g][rx as usize] >> ry) & 1 == 1 => (rgb, ca),
            _ => (rgb, 0.0),
        }
    })
}