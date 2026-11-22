//! Pure document model for the 2D image editor: layers, compositing, selection,
//! tile-diff undo/redo. No egui, no GPU. Everything is flat RGBA8 (straight alpha).

use std::collections::HashMap;
use std::path::PathBuf;

pub const MAX_DIM: u32 = 4096;
pub const MAX_PIXELS: u64 = 4096 * 4096;
pub const MAX_LAYERS: usize = 24;
/// Layers + composite must stay under this many bytes.
pub const MEMORY_BUDGET: u64 = 640 * 1024 * 1024;
pub const TILE: i32 = 64;
const HISTORY_STEPS: usize = 50;
const HISTORY_BYTES: usize = 128 * 1024 * 1024;

// =====================================================================
//  PxRect (half-open integer rectangle)
// =====================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PxRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl PxRect {
    pub const EMPTY: PxRect = PxRect { x0: 0, y0: 0, x1: 0, y1: 0 };

    pub fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self { x0: x0.min(x1), y0: y0.min(y1), x1: x0.max(x1), y1: y0.max(y1) }
    }
    pub fn from_f32(ax: f32, ay: f32, bx: f32, by: f32) -> Self {
        Self::new(
            ax.min(bx).floor() as i32,
            ay.min(by).floor() as i32,
            ax.max(bx).ceil() as i32,
            ay.max(by).ceil() as i32,
        )
    }
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
    pub fn width(&self) -> i32 {
        (self.x1 - self.x0).max(0)
    }
    pub fn height(&self) -> i32 {
        (self.y1 - self.y0).max(0)
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }
    pub fn union(self, o: PxRect) -> PxRect {
        if self.is_empty() {
            o
        } else if o.is_empty() {
            self
        } else {
            PxRect {
                x0: self.x0.min(o.x0),
                y0: self.y0.min(o.y0),
                x1: self.x1.max(o.x1),
                y1: self.y1.max(o.y1),
            }
        }
    }
    pub fn intersect(self, o: PxRect) -> PxRect {
        let r = PxRect {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        };
        if r.is_empty() { PxRect::EMPTY } else { r }
    }
    pub fn clamp(self, w: u32, h: u32) -> PxRect {
        self.intersect(PxRect { x0: 0, y0: 0, x1: w as i32, y1: h as i32 })
    }
    pub fn expand(self, n: i32) -> PxRect {
        PxRect { x0: self.x0 - n, y0: self.y0 - n, x1: self.x1 + n, y1: self.y1 + n }
    }
}

// =====================================================================
//  View (pure zoom / pan math)
// =====================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: f32,
    /// Offset (screen px) of the canvas center from the view center.
    pub pan: [f32; 2],
}

impl View {
    pub fn new() -> Self {
        Self { zoom: 1.0, pan: [0.0, 0.0] }
    }
    pub fn screen_to_canvas(&self, p: [f32; 2], center: [f32; 2], size: [f32; 2]) -> [f32; 2] {
        [
            (p[0] - center[0] - self.pan[0]) / self.zoom + size[0] * 0.5,
            (p[1] - center[1] - self.pan[1]) / self.zoom + size[1] * 0.5,
        ]
    }
    pub fn canvas_to_screen(&self, p: [f32; 2], center: [f32; 2], size: [f32; 2]) -> [f32; 2] {
        [
            (p[0] - size[0] * 0.5) * self.zoom + center[0] + self.pan[0],
            (p[1] - size[1] * 0.5) * self.zoom + center[1] + self.pan[1],
        ]
    }
    /// Zoom while keeping the canvas point under `anchor` fixed.
    pub fn zoom_at(&mut self, anchor: [f32; 2], center: [f32; 2], size: [f32; 2], factor: f32) {
        let c = self.screen_to_canvas(anchor, center, size);
        self.zoom = (self.zoom * factor).clamp(0.02, 32.0);
        self.pan = [
            anchor[0] - center[0] - (c[0] - size[0] * 0.5) * self.zoom,
            anchor[1] - center[1] - (c[1] - size[1] * 0.5) * self.zoom,
        ];
    }
    pub fn fit(&mut self, view: [f32; 2], size: [f32; 2]) {
        let z = ((view[0] - 32.0) / size[0].max(1.0)).min((view[1] - 32.0) / size[1].max(1.0));
        self.zoom = z.clamp(0.02, 8.0);
        self.pan = [0.0, 0.0];
    }
}

// =====================================================================
//  Blending (straight-alpha integer math)
// =====================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Add,
}

impl BlendMode {
    pub const ALL: [BlendMode; 5] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Add,
    ];
    pub fn name(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
            BlendMode::Add => "Add",
        }
    }
}

#[inline]
fn blend_channel(mode: BlendMode, cb: u32, cs: u32) -> u32 {
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => (cb * cs + 127) / 255,
        BlendMode::Screen => (cb + cs - (cb * cs + 127) / 255).min(255),
        BlendMode::Overlay => {
            if cb < 128 {
                (2 * cb * cs + 127) / 255
            } else {
                255 - (2 * (255 - cb) * (255 - cs) + 127) / 255
            }
        }
        BlendMode::Add => (cb + cs).min(255),
    }
}

/// Composite source colour `(sr,sg,sb)` with alpha `a_s` (0..=255) over `dst` (RGBA, straight).
#[inline]
pub fn composite_px(dst: &mut [u8], sr: u32, sg: u32, sb: u32, a_s: u32, mode: BlendMode) {
    if a_s == 0 {
        return;
    }
    let a_b = dst[3] as u32;
    if a_b == 0 || (mode == BlendMode::Normal && a_s == 255) {
        dst[0] = sr as u8;
        dst[1] = sg as u8;
        dst[2] = sb as u8;
        dst[3] = a_s as u8;
        return;
    }
    // d = 255 * result_alpha
    let d = 255 * a_s + a_b * (255 - a_s);
    let ch = |cb: u32, cs: u32| -> u8 {
        let b = blend_channel(mode, cb, cs);
        let num = (255 - a_s) * a_b * cb + a_s * ((255 - a_b) * cs + a_b * b);
        ((num + d / 2) / d).min(255) as u8
    };
    dst[0] = ch(dst[0] as u32, sr);
    dst[1] = ch(dst[1] as u32, sg);
    dst[2] = ch(dst[2] as u32, sb);
    dst[3] = ((d + 127) / 255).min(255) as u8;
}

/// Blend one row of `src` over `dst` with a layer opacity (0..=255).
pub fn blend_row(dst: &mut [u8], src: &[u8], mode: BlendMode, opacity: u32) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        let sa = s[3] as u32;
        if sa == 0 {
            continue;
        }
        let a_s = if opacity >= 255 { sa } else { (sa * opacity + 127) / 255 };
        composite_px(d, s[0] as u32, s[1] as u32, s[2] as u32, a_s, mode);
    }
}

// =====================================================================
//  Region helpers (flat buffers)
// =====================================================================

pub fn tile_rect(tx: i32, ty: i32, w: u32, h: u32) -> PxRect {
    PxRect {
        x0: tx * TILE,
        y0: ty * TILE,
        x1: ((tx + 1) * TILE).min(w as i32),
        y1: ((ty + 1) * TILE).min(h as i32),
    }
}

pub fn copy_region(buf: &[u8], stride_px: usize, r: PxRect) -> Vec<u8> {
    let rw = r.width() as usize;
    let mut out = Vec::with_capacity(rw * r.height() as usize * 4);
    for y in r.y0..r.y1 {
        let o = (y as usize * stride_px + r.x0 as usize) * 4;
        out.extend_from_slice(&buf[o..o + rw * 4]);
    }
    out
}

fn swap_region(buf: &mut [u8], stride_px: usize, r: PxRect, data: &mut [u8]) {
    let rw = r.width() as usize * 4;
    for (i, y) in (r.y0..r.y1).enumerate() {
        let o = (y as usize * stride_px + r.x0 as usize) * 4;
        buf[o..o + rw].swap_with_slice(&mut data[i * rw..(i + 1) * rw]);
    }
}

fn region_equals(buf: &[u8], stride_px: usize, r: PxRect, data: &[u8]) -> bool {
    let rw = r.width() as usize * 4;
    for (i, y) in (r.y0..r.y1).enumerate() {
        let o = (y as usize * stride_px + r.x0 as usize) * 4;
        if buf[o..o + rw] != data[i * rw..(i + 1) * rw] {
            return false;
        }
    }
    true
}

// =====================================================================
//  Layer
// =====================================================================

#[derive(Clone, PartialEq)]
pub struct LayerProps {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
}

#[derive(Clone)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    /// width * height * 4 bytes, straight alpha.
    pub pixels: Vec<u8>,
}

impl Layer {
    pub fn new(name: &str, w: u32, h: u32, fill: [u8; 4]) -> Self {
        let n = w as usize * h as usize * 4;
        let pixels = if fill == [0, 0, 0, 0] {
            vec![0u8; n]
        } else {
            let mut v = Vec::with_capacity(n);
            for _ in 0..n / 4 {
                v.extend_from_slice(&fill);
            }
            v
        };
        Self { name: name.to_string(), visible: true, opacity: 1.0, blend: BlendMode::Normal, pixels }
    }
    pub fn props(&self) -> LayerProps {
        LayerProps { name: self.name.clone(), visible: self.visible, opacity: self.opacity, blend: self.blend }
    }
    pub fn opacity_u8(&self) -> u32 {
        (self.opacity.clamp(0.0, 1.0) * 255.0).round() as u32
    }
}

// =====================================================================
//  Selection (bounds + optional coverage mask over the bounds only)
// =====================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelShape {
    Rect,
    Ellipse,
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelOp {
    Replace,
    Add,
    Subtract,
}

#[derive(Clone)]
pub struct Selection {
    pub bounds: PxRect,
    pub mask: Option<Vec<u8>>,
    pub shape: SelShape,
}

/// Signed distance (pixels, negative inside) to an axis-aligned ellipse centred at the origin.
pub fn ellipse_sd(px: f32, py: f32, rx: f32, ry: f32) -> f32 {
    let k0 = ((px / rx).powi(2) + (py / ry).powi(2)).sqrt();
    let k1 = ((px / (rx * rx)).powi(2) + (py / (ry * ry)).powi(2)).sqrt();
    if k1 > 1e-6 { k0 * (k0 - 1.0) / k1 } else { -rx.min(ry) }
}

impl Selection {
    pub fn rect(r: PxRect) -> Selection {
        Selection { bounds: r, mask: None, shape: SelShape::Rect }
    }

    pub fn ellipse(r: PxRect) -> Selection {
        let (w, h) = (r.width(), r.height());
        let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
        let (rx, ry) = (cx.max(0.5), cy.max(0.5));
        let mut mask = vec![0u8; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let sd = ellipse_sd(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, rx, ry);
                let c = (0.5 - sd).clamp(0.0, 1.0);
                mask[(y * w + x) as usize] = (c * 255.0 + 0.5) as u8;
            }
        }
        Selection { bounds: r, mask: Some(mask), shape: SelShape::Ellipse }
    }

    pub fn polygon(points: &[(f32, f32)], w: u32, h: u32) -> Option<Selection> {
        let n = points.len();
        if n < 3 {
            return None;
        }
        let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in points {
            minx = minx.min(p.0);
            miny = miny.min(p.1);
            maxx = maxx.max(p.0);
            maxy = maxy.max(p.1);
        }
        let bnd = PxRect::from_f32(minx, miny, maxx, maxy).clamp(w, h);
        if bnd.is_empty() {
            return None;
        }
        let bw = bnd.width() as usize;
        let mut mask = vec![0u8; bw * bnd.height() as usize];
        let mut xs: Vec<f32> = Vec::new();
        let mut any = false;
        for y in bnd.y0..bnd.y1 {
            let yc = y as f32 + 0.5;
            xs.clear();
            for i in 0..n {
                let (x0, y0) = points[i];
                let (x1, y1) = points[(i + 1) % n];
                if (y0 <= yc && yc < y1) || (y1 <= yc && yc < y0) {
                    xs.push(x0 + (yc - y0) * (x1 - x0) / (y1 - y0));
                }
            }
            xs.sort_by(|p, q| p.partial_cmp(q).unwrap_or(std::cmp::Ordering::Equal));
            for pair in xs.chunks_exact(2) {
                let xa = ((pair[0] - 0.5).ceil() as i32).max(bnd.x0);
                let xb = ((pair[1] - 0.5).ceil() as i32).min(bnd.x1);
                for x in xa..xb {
                    mask[(y - bnd.y0) as usize * bw + (x - bnd.x0) as usize] = 255;
                    any = true;
                }
            }
        }
        if any { Some(Selection { bounds: bnd, mask: Some(mask), shape: SelShape::Free }) } else { None }
    }

    pub fn coverage(&self, x: i32, y: i32) -> u8 {
        if !self.bounds.contains(x, y) {
            return 0;
        }
        match &self.mask {
            None => 255,
            Some(m) => m[((y - self.bounds.y0) * self.bounds.width() + (x - self.bounds.x0)) as usize],
        }
    }

    pub fn translated(&self, dx: i32, dy: i32) -> Selection {
        Selection {
            bounds: PxRect {
                x0: self.bounds.x0 + dx,
                y0: self.bounds.y0 + dy,
                x1: self.bounds.x1 + dx,
                y1: self.bounds.y1 + dy,
            },
            mask: self.mask.clone(),
            shape: self.shape,
        }
    }

    pub fn bytes(&self) -> usize {
        self.mask.as_ref().map_or(0, |m| m.len())
    }

    /// Combine with another selection. `Replace` is handled by the caller.
    pub fn combine(&self, other: &Selection, op: SelOp) -> Option<Selection> {
        let bounds = match op {
            SelOp::Subtract => self.bounds,
            _ => self.bounds.union(other.bounds),
        };
        if bounds.is_empty() || bounds.width() as u64 * bounds.height() as u64 > MAX_PIXELS {
            return None;
        }
        let bw = bounds.width() as usize;
        let mut mask = vec![0u8; bw * bounds.height() as usize];
        let mut any = false;
        for y in bounds.y0..bounds.y1 {
            for x in bounds.x0..bounds.x1 {
                let a = self.coverage(x, y);
                let b = other.coverage(x, y);
                let v = match op {
                    SelOp::Replace => b,
                    SelOp::Add => a.max(b),
                    SelOp::Subtract => ((a as u32 * (255 - b as u32) + 127) / 255) as u8,
                };
                if v != 0 {
                    any = true;
                }
                mask[(y - bounds.y0) as usize * bw + (x - bounds.x0) as usize] = v;
            }
        }
        if any { Some(Selection { bounds, mask: Some(mask), shape: SelShape::Free }) } else { None }
    }

    pub fn inverted(&self, w: u32, h: u32) -> Option<Selection> {
        let bounds = PxRect { x0: 0, y0: 0, x1: w as i32, y1: h as i32 };
        let mut mask = vec![0u8; w as usize * h as usize];
        let mut any = false;
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let v = 255 - self.coverage(x, y);
                if v != 0 {
                    any = true;
                }
                mask[y as usize * w as usize + x as usize] = v;
            }
        }
        if any { Some(Selection { bounds, mask: Some(mask), shape: SelShape::Free }) } else { None }
    }
}

// =====================================================================
//  Undo / redo (each entry is the *inverse* operation; applying it yields the redo)
// =====================================================================

struct TileData {
    rect: PxRect,
    data: Vec<u8>,
}

enum Op {
    /// Swap these tile contents with the layer's current ones.
    Pixels { layer: usize, tiles: Vec<TileData> },
    Insert { index: usize, layer: Layer },
    Remove { index: usize },
    Move { from: usize, to: usize },
    Props { index: usize, props: LayerProps },
    Sel(Option<Selection>),
    Group(Vec<Op>),
}

fn op_bytes(op: &Op) -> usize {
    match op {
        Op::Pixels { tiles, .. } => tiles.iter().map(|t| t.data.len()).sum(),
        Op::Insert { layer, .. } => layer.pixels.len(),
        Op::Sel(Some(s)) => s.bytes() + 64,
        Op::Group(v) => v.iter().map(op_bytes).sum(),
        _ => 64,
    }
}

struct Entry {
    label: String,
    op: Op,
    bytes: usize,
}

#[derive(Default)]
struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

struct EditSession {
    layer: usize,
    label: String,
    /// tile index -> pixels *before* the edit
    tiles: HashMap<u32, Vec<u8>>,
}

// =====================================================================
//  Paint context (borrow-splitting helper for tools)
// =====================================================================

pub struct PaintCtx<'a> {
    pub w: i32,
    #[allow(dead_code)]
    pub h: i32,
    pub px: &'a mut [u8],
    pub sel: Option<&'a Selection>,
}

impl<'a> PaintCtx<'a> {
    #[inline]
    pub fn sel_cov(&self, x: i32, y: i32) -> u32 {
        match self.sel {
            None => 255,
            Some(s) => s.coverage(x, y) as u32,
        }
    }
}

// =====================================================================
//  ImageDocument
// =====================================================================

pub struct ImageDocument {
    pub id: u64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    /// Index 0 is the bottom layer.
    pub layers: Vec<Layer>,
    pub active: usize,
    pub selection: Option<Selection>,
    pub modified: bool,
    pub view: View,
    pub fit_pending: bool,
    /// Texture id in the engine's TextureLib after "Send to engine".
    pub sent_texture: Option<u32>,
    pub live_link: bool,
    pub live_dirty: bool,

    composite: Vec<u8>,
    /// Region that needs re-compositing.
    pending: PxRect,
    /// Region that needs re-uploading to the display texture.
    upload: PxRect,
    edit: Option<EditSession>,
    props_pending: Option<(usize, LayerProps)>,
    history: History,
    /// Counts every history entry ever pushed (lets the UI detect "did this edit change anything").
    serial: u64,
}

impl ImageDocument {
    pub fn new(id: u64, name: &str, w: u32, h: u32, bg: [u8; 4]) -> Result<Self, String> {
        Self::check_size(w, h)?;
        Ok(Self::build(id, name, w, h, vec![Layer::new("Background", w, h, bg)]))
    }

    pub fn from_rgba(id: u64, name: &str, w: u32, h: u32, rgba: Vec<u8>) -> Result<Self, String> {
        Self::check_size(w, h)?;
        if rgba.len() != w as usize * h as usize * 4 {
            return Err("Pixel buffer size mismatch".into());
        }
        let layer = Layer { name: "Layer 1".into(), visible: true, opacity: 1.0, blend: BlendMode::Normal, pixels: rgba };
        Ok(Self::build(id, name, w, h, vec![layer]))
    }

    /// Replace size + layers (used by crop / resize / rotate / flip canvas).
    /// The undo history of this document is cleared; the selection is dropped.
    pub fn rebuild(&mut self, w: u32, h: u32, layers: Vec<Layer>, active: usize) -> Result<(), String> {
        Self::check_size(w, h)?;
        let need = w as usize * h as usize * 4;
        if layers.is_empty() || layers.iter().any(|l| l.pixels.len() != need) {
            return Err("Layer buffer size mismatch".into());
        }
        self.width = w;
        self.height = h;
        self.active = active.min(layers.len() - 1);
        self.layers = layers;
        self.selection = None;
        self.edit = None;
        self.props_pending = None;
        self.history = History::default();
        self.composite = vec![0u8; need];
        self.pending = PxRect::EMPTY;
        let full = self.full_rect();
        self.recomposite(full);
        self.upload = full;
        self.modified = true;
        self.live_dirty = true;
        self.fit_pending = true;
        Ok(())
    }

    fn check_size(w: u32, h: u32) -> Result<(), String> {
        if w == 0 || h == 0 {
            Err("Size must be at least 1x1".into())
        } else if w > MAX_DIM || h > MAX_DIM || w as u64 * h as u64 > MAX_PIXELS {
            Err(format!("Maximum size is {MAX_DIM}x{MAX_DIM} pixels"))
        } else {
            Ok(())
        }
    }

    fn build(id: u64, name: &str, w: u32, h: u32, layers: Vec<Layer>) -> Self {
        let mut d = Self {
            id,
            name: name.to_string(),
            path: None,
            width: w,
            height: h,
            layers,
            active: 0,
            selection: None,
            modified: false,
            view: View::new(),
            fit_pending: true,
            sent_texture: None,
            live_link: false,
            live_dirty: false,
            composite: vec![0u8; w as usize * h as usize * 4],
            pending: PxRect::EMPTY,
            upload: PxRect::EMPTY,
            edit: None,
            props_pending: None,
            history: History::default(),
            serial: 0,
        };
        let full = d.full_rect();
        d.recomposite(full);
        d.upload = full;
        d
    }

    pub fn full_rect(&self) -> PxRect {
        PxRect { x0: 0, y0: 0, x1: self.width as i32, y1: self.height as i32 }
    }

    pub fn composite(&self) -> &[u8] {
        &self.composite
    }

    pub fn layer_pixels(&self) -> &[u8] {
        &self.layers[self.active.min(self.layers.len() - 1)].pixels
    }

    pub fn active_region(&self, r: PxRect) -> Vec<u8> {
        copy_region(self.layer_pixels(), self.width as usize, r.clamp(self.width, self.height))
    }

    pub fn can_paint(&self) -> bool {
        self.layers.get(self.active).map_or(false, |l| l.visible)
    }

    pub fn memory_bytes(&self) -> u64 {
        let layers: u64 = self.layers.iter().map(|l| l.pixels.len() as u64).sum();
        let hist: u64 = self
            .history
            .undo
            .iter()
            .chain(self.history.redo.iter())
            .map(|e| e.bytes as u64)
            .sum();
        layers + self.composite.len() as u64 + hist + self.selection.as_ref().map_or(0, |s| s.bytes() as u64)
    }

    pub fn edit_serial(&self) -> u64 {
        self.serial
    }

    pub fn history_bytes(&self) -> usize {
        self.history.undo.iter().chain(self.history.redo.iter()).map(|e| e.bytes).sum()
    }

    // ------------------------------------------------------------
    //  Compositing (dirty-rect based)
    // ------------------------------------------------------------

    pub fn mark_dirty(&mut self, r: PxRect) {
        self.pending = self.pending.union(r.clamp(self.width, self.height));
    }

    pub fn mark_all(&mut self) {
        let f = self.full_rect();
        self.mark_dirty(f);
    }

    /// Re-composite pending regions. Call once per frame. Returns true if anything changed.
    pub fn refresh(&mut self) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        let r = self.pending;
        self.pending = PxRect::EMPTY;
        self.recomposite(r);
        self.upload = self.upload.union(r);
        true
    }

    /// Region to upload to the display texture since the last call.
    pub fn take_upload(&mut self) -> Option<PxRect> {
        let r = self.upload;
        self.upload = PxRect::EMPTY;
        if r.is_empty() { None } else { Some(r) }
    }

    fn recomposite(&mut self, r: PxRect) {
        let r = r.clamp(self.width, self.height);
        if r.is_empty() {
            return;
        }
        let w = self.width as usize;
        let (x0, x1) = (r.x0 as usize, r.x1 as usize);
        let n = (x1 - x0) * 4;
        for y in r.y0 as usize..r.y1 as usize {
            let off = (y * w + x0) * 4;
            self.composite[off..off + n].fill(0);
        }
        for l in &self.layers {
            if !l.visible || l.opacity <= 0.0 {
                continue;
            }
            let op = l.opacity_u8();
            for y in r.y0 as usize..r.y1 as usize {
                let off = (y * w + x0) * 4;
                blend_row(&mut self.composite[off..off + n], &l.pixels[off..off + n], l.blend, op);
            }
        }
    }

    pub fn sample(&self, x: i32, y: i32, composite: bool) -> Option<[u8; 4]> {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let buf: &[u8] = if composite { &self.composite } else { &self.layers.get(self.active)?.pixels };
        Some([buf[i], buf[i + 1], buf[i + 2], buf[i + 3]])
    }

    // ------------------------------------------------------------
    //  Edit sessions (tile copy-on-write for undo)
    // ------------------------------------------------------------

    pub fn in_edit(&self) -> bool {
        self.edit.is_some()
    }

    pub fn begin_edit(&mut self, label: &str) {
        self.end_edit();
        self.edit = Some(EditSession { layer: self.active, label: label.to_string(), tiles: HashMap::new() });
    }

    /// Must be called with the region *before* modifying pixels in it.
    pub fn touch(&mut self, r: PxRect) {
        let r = r.clamp(self.width, self.height);
        if r.is_empty() {
            return;
        }
        let w = self.width as usize;
        let tiles_x = (self.width as i32 + TILE - 1) / TILE;
        let (cw, ch) = (self.width, self.height);
        let Some(ed) = self.edit.as_mut() else { return };
        let Some(layer) = self.layers.get(ed.layer) else { return };
        for ty in r.y0 / TILE..=(r.y1 - 1) / TILE {
            for tx in r.x0 / TILE..=(r.x1 - 1) / TILE {
                let id = (ty * tiles_x + tx) as u32;
                if ed.tiles.contains_key(&id) {
                    continue;
                }
                let tr = tile_rect(tx, ty, cw, ch);
                ed.tiles.insert(id, copy_region(&layer.pixels, w, tr));
            }
        }
    }

    fn finish_edit_op(&mut self) -> Option<(String, Op, usize)> {
        let ed = self.edit.take()?;
        let w = self.width as usize;
        let tiles_x = (self.width as i32 + TILE - 1) / TILE;
        let layer = self.layers.get(ed.layer)?;
        let mut out: Vec<TileData> = Vec::new();
        let mut bytes = 0usize;
        for (id, before) in ed.tiles {
            let (tx, ty) = (id as i32 % tiles_x, id as i32 / tiles_x);
            let tr = tile_rect(tx, ty, self.width, self.height);
            if !region_equals(&layer.pixels, w, tr, &before) {
                bytes += before.len();
                out.push(TileData { rect: tr, data: before });
            }
        }
        if out.is_empty() {
            return None;
        }
        out.sort_by_key(|t| (t.rect.y0, t.rect.x0));
        Some((ed.label, Op::Pixels { layer: ed.layer, tiles: out }, bytes))
    }

    pub fn end_edit(&mut self) {
        if let Some((label, op, bytes)) = self.finish_edit_op() {
            self.push_history(&label, op, bytes);
            self.live_dirty = true;
        }
    }

    pub fn paint_ctx(&mut self) -> Option<PaintCtx<'_>> {
        let layer = self.edit.as_ref().map(|e| e.layer).unwrap_or(self.active);
        let (w, h) = (self.width as i32, self.height as i32);
        let l = self.layers.get_mut(layer)?;
        Some(PaintCtx { w, h, px: &mut l.pixels, sel: self.selection.as_ref() })
    }

    // ------------------------------------------------------------
    //  History
    // ------------------------------------------------------------

    fn push_history(&mut self, label: &str, op: Op, bytes: usize) {
        self.history.redo.clear();
        self.serial += 1;
        self.history.undo.push(Entry { label: label.to_string(), op, bytes });
        self.modified = true;
        let h = &mut self.history;
        while h.undo.len() > HISTORY_STEPS {
            h.undo.remove(0);
        }
        loop {
            let total: usize = h.undo.iter().chain(h.redo.iter()).map(|e| e.bytes).sum();
            if total <= HISTORY_BYTES || h.undo.len() <= 1 {
                break;
            }
            h.undo.remove(0);
        }
    }

    fn apply_op(&mut self, op: Op) -> Op {
        match op {
            Op::Pixels { layer, mut tiles } => {
                let w = self.width as usize;
                let mut dirty = PxRect::EMPTY;
                if let Some(l) = self.layers.get_mut(layer) {
                    for t in tiles.iter_mut() {
                        swap_region(&mut l.pixels, w, t.rect, &mut t.data);
                        dirty = dirty.union(t.rect);
                    }
                    self.active = layer.min(self.layers.len() - 1);
                }
                self.mark_dirty(dirty);
                Op::Pixels { layer, tiles }
            }
            Op::Insert { index, layer } => {
                let i = index.min(self.layers.len());
                self.layers.insert(i, layer);
                self.active = i;
                self.mark_all();
                Op::Remove { index: i }
            }
            Op::Remove { index } => {
                if index < self.layers.len() && self.layers.len() > 1 {
                    let l = self.layers.remove(index);
                    self.active = index.saturating_sub(1).min(self.layers.len() - 1);
                    self.mark_all();
                    Op::Insert { index, layer: l }
                } else {
                    Op::Group(Vec::new())
                }
            }
            Op::Move { from, to } => {
                if from < self.layers.len() && to < self.layers.len() {
                    let l = self.layers.remove(from);
                    self.layers.insert(to, l);
                    self.active = to;
                    self.mark_all();
                    Op::Move { from: to, to: from }
                } else {
                    Op::Group(Vec::new())
                }
            }
            Op::Props { index, mut props } => {
                if let Some(l) = self.layers.get_mut(index) {
                    std::mem::swap(&mut l.name, &mut props.name);
                    std::mem::swap(&mut l.visible, &mut props.visible);
                    std::mem::swap(&mut l.opacity, &mut props.opacity);
                    std::mem::swap(&mut l.blend, &mut props.blend);
                }
                self.mark_all();
                Op::Props { index, props }
            }
            Op::Sel(mut s) => {
                std::mem::swap(&mut self.selection, &mut s);
                Op::Sel(s)
            }
            Op::Group(ops) => {
                let mut out = Vec::with_capacity(ops.len());
                for o in ops.into_iter().rev() {
                    out.push(self.apply_op(o));
                }
                Op::Group(out)
            }
        }
    }

    pub fn undo(&mut self) -> bool {
        self.props_end();
        self.end_edit();
        let Some(e) = self.history.undo.pop() else { return false };
        let inv = self.apply_op(e.op);
        let bytes = op_bytes(&inv);
        self.history.redo.push(Entry { label: e.label, op: inv, bytes });
        self.modified = true;
        self.live_dirty = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        self.props_end();
        self.end_edit();
        let Some(e) = self.history.redo.pop() else { return false };
        let inv = self.apply_op(e.op);
        let bytes = op_bytes(&inv);
        self.history.undo.push(Entry { label: e.label, op: inv, bytes });
        self.modified = true;
        self.live_dirty = true;
        true
    }

    /// (labels: undo entries then redo entries, cursor = number of applied steps)
    pub fn history_list(&self) -> (Vec<String>, usize) {
        let mut v: Vec<String> = self.history.undo.iter().map(|e| e.label.clone()).collect();
        let cur = v.len();
        v.extend(self.history.redo.iter().rev().map(|e| e.label.clone()));
        (v, cur)
    }

    pub fn history_jump(&mut self, target: usize) {
        self.props_end();
        self.end_edit();
        while self.history.undo.len() > target {
            if !self.undo() {
                break;
            }
        }
        while self.history.undo.len() < target {
            if !self.redo() {
                break;
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    // ------------------------------------------------------------
    //  Layer operations (all undoable)
    // ------------------------------------------------------------

    fn memory_ok(&self, extra_layers: u64) -> bool {
        let per = self.width as u64 * self.height as u64 * 4;
        (self.layers.len() as u64 + 1 + extra_layers) * per <= MEMORY_BUDGET
    }

    pub fn add_layer(&mut self) -> Result<(), String> {
        self.props_end();
        self.end_edit();
        if self.layers.len() >= MAX_LAYERS {
            return Err(format!("Maximum {MAX_LAYERS} layers"));
        }
        if !self.memory_ok(1) {
            return Err("Not enough memory budget for another layer".into());
        }
        let idx = (self.active + 1).min(self.layers.len());
        let name = format!("Layer {}", self.layers.len() + 1);
        self.layers.insert(idx, Layer::new(&name, self.width, self.height, [0, 0, 0, 0]));
        self.active = idx;
        self.push_history("Add layer", Op::Remove { index: idx }, 0);
        Ok(())
    }

    pub fn duplicate_layer(&mut self, i: usize) -> Result<(), String> {
        self.props_end();
        self.end_edit();
        if i >= self.layers.len() {
            return Err("No such layer".into());
        }
        if self.layers.len() >= MAX_LAYERS {
            return Err(format!("Maximum {MAX_LAYERS} layers"));
        }
        if !self.memory_ok(1) {
            return Err("Not enough memory budget for another layer".into());
        }
        let mut l = self.layers[i].clone();
        l.name = format!("{} copy", l.name);
        self.layers.insert(i + 1, l);
        self.active = i + 1;
        self.mark_all();
        self.push_history("Duplicate layer", Op::Remove { index: i + 1 }, 0);
        Ok(())
    }

    pub fn delete_layer(&mut self, i: usize) -> Result<(), String> {
        self.props_end();
        self.end_edit();
        if self.layers.len() <= 1 {
            return Err("A document needs at least one layer".into());
        }
        if i >= self.layers.len() {
            return Err("No such layer".into());
        }
        let l = self.layers.remove(i);
        self.active = i.saturating_sub(1).min(self.layers.len() - 1);
        self.mark_all();
        let bytes = l.pixels.len();
        self.push_history("Delete layer", Op::Insert { index: i, layer: l }, bytes);
        Ok(())
    }

    pub fn move_layer(&mut self, i: usize, up: bool) -> bool {
        self.props_end();
        self.end_edit();
        let to = if up { i + 1 } else { i.wrapping_sub(1) };
        if i >= self.layers.len() || to >= self.layers.len() {
            return false;
        }
        let l = self.layers.remove(i);
        self.layers.insert(to, l);
        self.active = to;
        self.mark_all();
        self.push_history("Reorder layer", Op::Move { from: to, to: i }, 0);
        true
    }

    pub fn merge_down(&mut self, i: usize) -> Result<(), String> {
        self.props_end();
        self.end_edit();
        if i == 0 || i >= self.layers.len() {
            return Err("No layer below to merge into".into());
        }
        let lower = i - 1;
        self.active = lower;
        self.begin_edit("Merge down");
        let full = self.full_rect();
        self.touch(full);
        {
            let (a, b) = self.layers.split_at_mut(i);
            let (lo, up) = (&mut a[lower], &b[0]);
            if up.visible && up.opacity > 0.0 {
                let op = up.opacity_u8();
                let stride = self.width as usize * 4;
                for y in 0..self.height as usize {
                    let r = y * stride..(y + 1) * stride;
                    blend_row(&mut lo.pixels[r.clone()], &up.pixels[r], up.blend, op);
                }
            }
        }
        let px = self.finish_edit_op();
        let upper = self.layers.remove(i);
        self.active = lower;
        self.mark_all();
        let mut ops: Vec<Op> = Vec::new();
        let mut bytes = upper.pixels.len();
        if let Some((_, op, b)) = px {
            bytes += b;
            ops.push(op);
        }
        ops.push(Op::Insert { index: i, layer: upper });
        self.push_history("Merge down", Op::Group(ops), bytes);
        Ok(())
    }

    pub fn push_props(&mut self, i: usize, before: LayerProps, label: &str) {
        self.push_history(label, Op::Props { index: i, props: before }, 64);
        self.live_dirty = true;
        self.mark_all();
    }

    pub fn toggle_visible(&mut self, i: usize) {
        self.props_end();
        if let Some(l) = self.layers.get_mut(i) {
            let before = l.props();
            l.visible = !l.visible;
            self.push_props(i, before, "Toggle layer visibility");
        }
    }

    pub fn set_blend(&mut self, i: usize, mode: BlendMode) {
        self.props_end();
        if let Some(l) = self.layers.get_mut(i) {
            if l.blend != mode {
                let before = l.props();
                l.blend = mode;
                self.push_props(i, before, "Layer blend mode");
            }
        }
    }

    /// Call every frame before drawing opacity/name widgets for layer `i`.
    pub fn props_begin(&mut self, i: usize) {
        let same = matches!(&self.props_pending, Some((pi, _)) if *pi == i);
        if same {
            return;
        }
        if self.props_pending.is_some() {
            self.props_end();
        }
        if let Some(l) = self.layers.get(i) {
            self.props_pending = Some((i, l.props()));
        }
    }

    /// Commit pending property edits (opacity drag, rename) as one history step.
    pub fn props_end(&mut self) {
        if let Some((i, before)) = self.props_pending.take() {
            if let Some(l) = self.layers.get(i) {
                if l.props() != before {
                    self.push_props(i, before, "Layer properties");
                }
            }
        }
    }

    pub fn flip_layer(&mut self, horizontal: bool) -> bool {
        if !self.can_paint() {
            return false;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        self.begin_edit(if horizontal { "Flip horizontal" } else { "Flip vertical" });
        let full = self.full_rect();
        self.touch(full);
        let layer = self.edit.as_ref().map(|e| e.layer).unwrap_or(self.active);
        if let Some(l) = self.layers.get_mut(layer) {
            let stride = w * 4;
            if horizontal {
                for y in 0..h {
                    let row = &mut l.pixels[y * stride..(y + 1) * stride];
                    for x in 0..w / 2 {
                        for c in 0..4 {
                            row.swap(x * 4 + c, (w - 1 - x) * 4 + c);
                        }
                    }
                }
            } else {
                for y in 0..h / 2 {
                    let (top, bottom) = l.pixels.split_at_mut((h - 1 - y) * stride);
                    top[y * stride..(y + 1) * stride].swap_with_slice(&mut bottom[..stride]);
                }
            }
        }
        self.mark_all();
        self.end_edit();
        true
    }

    // ------------------------------------------------------------
    //  Selection (undoable)
    // ------------------------------------------------------------

    pub fn set_selection(&mut self, sel: Option<Selection>, label: &str) {
        self.props_end();
        self.end_edit();
        if self.selection.is_none() && sel.is_none() {
            return;
        }
        let old = std::mem::replace(&mut self.selection, sel);
        let bytes = old.as_ref().map_or(64, |s| s.bytes() + 64);
        self.push_history(label, Op::Sel(old), bytes);
    }

    /// Move the selected pixels (or the whole layer) by an integer offset. One undo step.
    pub fn move_content(&mut self, dx: i32, dy: i32) -> bool {
        if (dx == 0 && dy == 0) || !self.can_paint() {
            return false;
        }
        let full = self.full_rect();
        let region = match &self.selection {
            Some(s) => s.bounds.intersect(full),
            None => full,
        };
        if region.is_empty() {
            return false;
        }
        let dest = PxRect { x0: region.x0 + dx, y0: region.y0 + dy, x1: region.x1 + dx, y1: region.y1 + dy }
            .intersect(full);
        self.begin_edit("Move");
        self.touch(region.union(dest));
        let sel = self.selection.clone();
        let layer = self.edit.as_ref().map(|e| e.layer).unwrap_or(self.active);
        let (w, h) = (self.width as usize, self.height as i32);
        if let Some(l) = self.layers.get_mut(layer) {
            let rw = region.width() as usize;
            let mut lifted = vec![0u8; rw * region.height() as usize * 4];
            for y in region.y0..region.y1 {
                for x in region.x0..region.x1 {
                    let cov = sel.as_ref().map_or(255, |s| s.coverage(x, y) as u32);
                    if cov == 0 {
                        continue;
                    }
                    let i = (y as usize * w + x as usize) * 4;
                    let li = ((y - region.y0) as usize * rw + (x - region.x0) as usize) * 4;
                    let a = l.pixels[i + 3] as u32;
                    lifted[li..li + 3].copy_from_slice(&l.pixels[i..i + 3]);
                    lifted[li + 3] = ((a * cov + 127) / 255) as u8;
                    l.pixels[i + 3] = ((a * (255 - cov) + 127) / 255) as u8;
                }
            }
            for y in region.y0..region.y1 {
                for x in region.x0..region.x1 {
                    let (tx, ty) = (x + dx, y + dy);
                    if tx < 0 || ty < 0 || tx >= w as i32 || ty >= h {
                        continue;
                    }
                    let li = ((y - region.y0) as usize * rw + (x - region.x0) as usize) * 4;
                    let a = lifted[li + 3] as u32;
                    if a == 0 {
                        continue;
                    }
                    let i = (ty as usize * w + tx as usize) * 4;
                    composite_px(
                        &mut l.pixels[i..i + 4],
                        lifted[li] as u32,
                        lifted[li + 1] as u32,
                        lifted[li + 2] as u32,
                        a,
                        BlendMode::Normal,
                    );
                }
            }
        }
        self.mark_dirty(region.union(dest));
        let px = self.finish_edit_op();
        let mut ops: Vec<Op> = Vec::new();
        let mut bytes = 0usize;
        if let Some((_, op, b)) = px {
            bytes += b;
            ops.push(op);
        }
        if let Some(old) = sel {
            let moved = old.translated(dx, dy);
            bytes += old.bytes();
            ops.push(Op::Sel(Some(old)));
            self.selection = Some(moved);
        }
        if !ops.is_empty() {
            self.push_history("Move", Op::Group(ops), bytes);
            self.live_dirty = true;
        }
        true
    }
}

// =====================================================================
//  Tests
// =====================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_editor::tools::{self, BrushKind, BrushSettings, PaintStyle, Stroke};

    fn doc(w: u32, h: u32) -> ImageDocument {
        ImageDocument::new(1, "t", w, h, [255, 255, 255, 255]).unwrap()
    }
    fn px(d: &ImageDocument, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * d.width + x) * 4) as usize;
        let c = d.composite();
        [c[i], c[i + 1], c[i + 2], c[i + 3]]
    }
    fn fill_layer(d: &mut ImageDocument, i: usize, c: [u8; 4]) {
        for p in d.layers[i].pixels.chunks_exact_mut(4) {
            p.copy_from_slice(&c);
        }
    }
    fn red() -> PaintStyle {
        PaintStyle { color: [255, 0, 0, 255], opacity: 1.0, mode: BlendMode::Normal }
    }

    #[test]
    fn compositing_normal_with_opacity() {
        let mut d = ImageDocument::new(1, "t", 4, 4, [255, 0, 0, 255]).unwrap();
        d.add_layer().unwrap();
        fill_layer(&mut d, 1, [0, 0, 255, 255]);
        d.layers[1].opacity = 0.5;
        d.mark_all();
        d.refresh();
        assert_eq!(px(&d, 1, 1), [127, 0, 128, 255]);
    }

    #[test]
    fn compositing_multiply_and_hidden_layer() {
        let mut d = ImageDocument::new(1, "t", 4, 4, [200, 100, 50, 255]).unwrap();
        d.add_layer().unwrap();
        fill_layer(&mut d, 1, [128, 128, 128, 255]);
        d.layers[1].blend = BlendMode::Multiply;
        d.mark_all();
        d.refresh();
        assert_eq!(px(&d, 0, 0), [100, 50, 25, 255]);
        d.layers[1].visible = false;
        d.mark_all();
        d.refresh();
        assert_eq!(px(&d, 0, 0), [200, 100, 50, 255]);
    }

    #[test]
    fn recomposite_only_touches_dirty_rect() {
        let mut d = doc(16, 16);
        d.take_upload();
        d.layers[0].pixels[(2 * 16 + 2) * 4..(2 * 16 + 2) * 4 + 4].copy_from_slice(&[0, 0, 0, 255]);
        assert!(!d.refresh());
        assert_eq!(px(&d, 2, 2), [255, 255, 255, 255]);
        d.mark_dirty(PxRect::new(0, 0, 4, 4));
        assert!(d.refresh());
        assert_eq!(px(&d, 2, 2), [0, 0, 0, 255]);
        assert_eq!(d.take_upload(), Some(PxRect::new(0, 0, 4, 4)));
        assert_eq!(d.take_upload(), None);
    }

    #[test]
    fn flood_fill_stops_at_walls_and_edges() {
        let mut d = doc(8, 8);
        for y in 0..8usize {
            let i = (y * 8 + 4) * 4;
            d.layers[0].pixels[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
        d.mark_all();
        let r = tools::flood_fill(&mut d, 0, 0, &red(), 0, true).unwrap();
        assert_eq!(r, PxRect::new(0, 0, 4, 8));
        d.refresh();
        assert_eq!(px(&d, 0, 0), [255, 0, 0, 255]);
        assert_eq!(px(&d, 3, 7), [255, 0, 0, 255]);
        assert_eq!(px(&d, 4, 3), [0, 0, 0, 255]);
        assert_eq!(px(&d, 5, 3), [255, 255, 255, 255]);
        assert!(tools::flood_fill(&mut d, 4, 0, &red(), 0, true).is_some()); // the wall itself
        assert!(tools::flood_fill(&mut d, -1, 0, &red(), 0, true).is_none());
        assert!(tools::flood_fill(&mut d, 8, 0, &red(), 0, true).is_none());
    }

    #[test]
    fn flood_fill_large_area_does_not_overflow() {
        let mut d = doc(512, 512);
        let r = tools::flood_fill(&mut d, 100, 100, &red(), 0, true).unwrap();
        assert_eq!(r, PxRect::new(0, 0, 512, 512));
        d.refresh();
        assert_eq!(px(&d, 511, 511), [255, 0, 0, 255]);
    }

    #[test]
    fn flood_fill_respects_selection() {
        let mut d = doc(10, 10);
        d.set_selection(Some(Selection::rect(PxRect::new(2, 2, 6, 6))), "sel");
        tools::flood_fill(&mut d, 3, 3, &red(), 0, true).unwrap();
        d.refresh();
        assert_eq!(px(&d, 3, 3), [255, 0, 0, 255]);
        assert_eq!(px(&d, 5, 5), [255, 0, 0, 255]);
        assert_eq!(px(&d, 1, 1), [255, 255, 255, 255]);
        assert_eq!(px(&d, 6, 6), [255, 255, 255, 255]);
    }

    #[test]
    fn undo_redo_restores_exact_bytes_with_tile_diffs() {
        let mut d = doc(256, 256);
        let original = d.layers[0].pixels.clone();
        assert!(tools::fill_rect(&mut d, PxRect::new(10, 10, 13, 13), &red()));
        // a 3x3 edit inside one tile must cost exactly one tile, not the whole layer
        assert_eq!(d.history_bytes(), (TILE * TILE * 4) as usize);
        let after1 = d.layers[0].pixels.clone();
        let line = PaintStyle { color: [0, 0, 255, 255], opacity: 1.0, mode: BlendMode::Normal };
        assert!(tools::draw_line(&mut d, (100.0, 100.0), (200.0, 150.0), 3.0, &line));
        let after2 = d.layers[0].pixels.clone();
        assert_ne!(after1, after2);

        assert!(d.undo());
        assert_eq!(d.layers[0].pixels, after1);
        assert!(d.undo());
        assert_eq!(d.layers[0].pixels, original);
        assert!(!d.undo());
        assert!(d.redo());
        assert_eq!(d.layers[0].pixels, after1);
        assert!(d.redo());
        assert_eq!(d.layers[0].pixels, after2);

        // composite follows undo/redo
        d.refresh();
        assert_eq!(px(&d, 11, 11), [255, 0, 0, 255]);

        // a new edit clears the redo stack
        d.undo();
        assert!(d.can_redo());
        assert!(tools::fill_rect(&mut d, PxRect::new(0, 0, 2, 2), &red()));
        assert!(!d.can_redo());
    }

    #[test]
    fn layer_operations_roundtrip() {
        let mut d = doc(8, 8);
        d.add_layer().unwrap();
        fill_layer(&mut d, 1, [0, 255, 0, 255]);
        d.mark_all();
        d.refresh();
        let lower = d.layers[0].pixels.clone();

        d.merge_down(1).unwrap();
        assert_eq!(d.layers.len(), 1);
        d.refresh();
        assert_eq!(px(&d, 0, 0), [0, 255, 0, 255]);

        assert!(d.undo()); // un-merge
        assert_eq!(d.layers.len(), 2);
        assert_eq!(d.layers[0].pixels, lower);
        d.refresh();
        assert_eq!(px(&d, 0, 0), [0, 255, 0, 255]);

        assert!(d.redo());
        assert_eq!(d.layers.len(), 1);

        d.undo();
        d.duplicate_layer(1).unwrap();
        assert_eq!(d.layers.len(), 3);
        d.delete_layer(2).unwrap();
        assert_eq!(d.layers.len(), 2);
        d.undo();
        assert_eq!(d.layers.len(), 3);
        assert!(d.delete_layer(0).is_ok());
        d.undo();
        assert_eq!(d.layers.len(), 3);
    }

    #[test]
    fn stroke_opacity_is_capped_not_accumulated() {
        let mut d = doc(64, 32);
        let style = PaintStyle { color: [0, 0, 0, 255], opacity: 0.5, mode: BlendMode::Normal };
        let brush = BrushSettings { size: 8.0, hardness: 1.0, flow: 1.0, spacing: 0.25 };
        let mut s = Stroke::begin(&mut d, BrushKind::Paint, brush, style, "Brush").unwrap();
        s.add_point(&mut d, 10.0, 16.0);
        s.add_point(&mut d, 50.0, 16.0);
        s.finish(&mut d);
        d.refresh();
        let v = px(&d, 30, 16)[0];
        assert!((127..=128).contains(&v), "got {v}");
        assert_eq!(px(&d, 30, 2), [255, 255, 255, 255]);
        assert!(d.undo());
        assert_eq!(d.layers[0].pixels.iter().filter(|&&b| b != 255).count(), 0);
    }
}