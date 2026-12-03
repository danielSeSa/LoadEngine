//! Whole-document operations: crop, resize, rotate, flip canvas.
//! They rebuild every layer, clear the document's undo history, and keep one `Backup`
//! so the UI can offer "Undo canvas change".

use super::canvas::{copy_region, ImageDocument, Layer, MAX_DIM, MAX_PIXELS};

/// Full copy of a document's size + layers taken before a canvas operation.
pub struct Backup {
    pub doc_id: u64,
    w: u32,
    h: u32,
    layers: Vec<Layer>,
    active: usize,
}

impl Backup {
    pub fn bytes(&self) -> usize {
        self.layers.iter().map(|l| l.pixels.len()).sum()
    }
}

pub fn snapshot(doc: &ImageDocument) -> Backup {
    Backup { doc_id: doc.id, w: doc.width, h: doc.height, layers: doc.layers.clone(), active: doc.active }
}

pub fn restore(doc: &mut ImageDocument, b: Backup) -> Result<String, String> {
    doc.rebuild(b.w, b.h, b.layers, b.active)?;
    Ok("Canvas change undone".into())
}

fn with_pixels(l: &Layer, pixels: Vec<u8>) -> Layer {
    Layer { name: l.name.clone(), visible: l.visible, opacity: l.opacity, blend: l.blend, pixels }
}

pub fn crop_to_selection(doc: &mut ImageDocument) -> Result<String, String> {
    let full = doc.full_rect();
    let r = match &doc.selection {
        Some(s) => s.bounds.intersect(full),
        None => return Err("Make a selection first (Select tool), then crop".into()),
    };
    if r.is_empty() {
        return Err("The selection is empty".into());
    }
    let w = doc.width as usize;
    let layers: Vec<Layer> = doc.layers.iter().map(|l| with_pixels(l, copy_region(&l.pixels, w, r))).collect();
    let active = doc.active;
    let (nw, nh) = (r.width() as u32, r.height() as u32);
    doc.rebuild(nw, nh, layers, active)?;
    Ok(format!("Cropped to {nw}x{nh}"))
}

pub fn resize(doc: &mut ImageDocument, nw: u32, nh: u32) -> Result<String, String> {
    if nw == 0 || nh == 0 {
        return Err("Size must be at least 1x1".into());
    }
    if nw > MAX_DIM || nh > MAX_DIM || nw as u64 * nh as u64 > MAX_PIXELS {
        return Err(format!("Maximum size is {MAX_DIM}x{MAX_DIM} pixels"));
    }
    if nw == doc.width && nh == doc.height {
        return Err("The image already has this size".into());
    }
    let (w, h) = (doc.width as usize, doc.height as usize);
    let layers: Vec<Layer> =
        doc.layers.iter().map(|l| with_pixels(l, resample(&l.pixels, w, h, nw as usize, nh as usize))).collect();
    let active = doc.active;
    doc.rebuild(nw, nh, layers, active)?;
    Ok(format!("Resized to {nw}x{nh}"))
}

/// quarter: 1 = 90° clockwise, 2 = 180°, 3 = 90° counter-clockwise.
pub fn rotate(doc: &mut ImageDocument, quarter: u8) -> Result<String, String> {
    let (w, h) = (doc.width as usize, doc.height as usize);
    let q = quarter % 4;
    if q == 0 {
        return Err("Nothing to rotate".into());
    }
    let (nw, nh) = if q % 2 == 1 { (h, w) } else { (w, h) };
    let layers: Vec<Layer> = doc
        .layers
        .iter()
        .map(|l| {
            let px = remap(&l.pixels, w, h, nw, nh, |x, y| match q {
                1 => (h - 1 - y, x),
                3 => (y, w - 1 - x),
                _ => (w - 1 - x, h - 1 - y),
            });
            with_pixels(l, px)
        })
        .collect();
    let active = doc.active;
    doc.rebuild(nw as u32, nh as u32, layers, active)?;
    Ok(match q {
        1 => "Rotated 90° clockwise".into(),
        3 => "Rotated 90° counter-clockwise".into(),
        _ => "Rotated 180°".into(),
    })
}

pub fn flip(doc: &mut ImageDocument, horizontal: bool) -> Result<String, String> {
    let (w, h) = (doc.width as usize, doc.height as usize);
    let layers: Vec<Layer> = doc
        .layers
        .iter()
        .map(|l| {
            let px = remap(&l.pixels, w, h, w, h, |x, y| if horizontal { (w - 1 - x, y) } else { (x, h - 1 - y) });
            with_pixels(l, px)
        })
        .collect();
    let active = doc.active;
    doc.rebuild(w as u32, h as u32, layers, active)?;
    Ok(if horizontal { "Flipped canvas horizontally".into() } else { "Flipped canvas vertically".into() })
}

/// Moves every source pixel (x, y) to f(x, y) in a (nw x nh) destination.
fn remap<F: Fn(usize, usize) -> (usize, usize)>(
    src: &[u8],
    w: usize,
    h: usize,
    nw: usize,
    nh: usize,
    f: F,
) -> Vec<u8> {
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = f(x, y);
            let s = (y * w + x) * 4;
            let d = (dy * nw + dx) * 4;
            out[d..d + 4].copy_from_slice(&src[s..s + 4]);
        }
    }
    out
}

/// Area average when shrinking, bilinear when enlarging. Alpha-weighted (no dark fringes).
fn resample(src: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    let mut out = vec![0u8; nw * nh * 4];
    let (sx, sy) = (w as f32 / nw as f32, h as f32 / nh as f32);

    if nw <= w && nh <= h {
        for dy in 0..nh {
            let y0 = ((dy as f32 * sy).floor() as usize).min(h - 1);
            let y1 = (((dy + 1) as f32 * sy).ceil() as usize).clamp(y0 + 1, h);
            for dx in 0..nw {
                let x0 = ((dx as f32 * sx).floor() as usize).min(w - 1);
                let x1 = (((dx + 1) as f32 * sx).ceil() as usize).clamp(x0 + 1, w);
                let (mut sr, mut sg, mut sb, mut sa, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let i = (y * w + x) * 4;
                        let a = src[i + 3] as u64;
                        sr += src[i] as u64 * a;
                        sg += src[i + 1] as u64 * a;
                        sb += src[i + 2] as u64 * a;
                        sa += a;
                        n += 1;
                    }
                }
                let o = (dy * nw + dx) * 4;
                if sa > 0 {
                    out[o] = ((sr + sa / 2) / sa) as u8;
                    out[o + 1] = ((sg + sa / 2) / sa) as u8;
                    out[o + 2] = ((sb + sa / 2) / sa) as u8;
                    out[o + 3] = ((sa + n / 2) / n) as u8;
                }
            }
        }
        return out;
    }

    for dy in 0..nh {
        let fy = ((dy as f32 + 0.5) * sy - 0.5).clamp(0.0, (h - 1) as f32);
        let y0 = fy.floor() as usize;
        let y1 = (y0 + 1).min(h - 1);
        let ty = fy - y0 as f32;
        for dx in 0..nw {
            let fx = ((dx as f32 + 0.5) * sx - 0.5).clamp(0.0, (w - 1) as f32);
            let x0 = fx.floor() as usize;
            let x1 = (x0 + 1).min(w - 1);
            let tx = fx - x0 as f32;
            let mut acc = [0.0f32; 4];
            for (yy, wy) in [(y0, 1.0 - ty), (y1, ty)] {
                for (xx, wx) in [(x0, 1.0 - tx), (x1, tx)] {
                    let wgt = wy * wx;
                    let i = (yy * w + xx) * 4;
                    let a = src[i + 3] as f32;
                    acc[0] += src[i] as f32 * a * wgt;
                    acc[1] += src[i + 1] as f32 * a * wgt;
                    acc[2] += src[i + 2] as f32 * a * wgt;
                    acc[3] += a * wgt;
                }
            }
            let o = (dy * nw + dx) * 4;
            if acc[3] > 0.0 {
                out[o] = (acc[0] / acc[3]).round().clamp(0.0, 255.0) as u8;
                out[o + 1] = (acc[1] / acc[3]).round().clamp(0.0, 255.0) as u8;
                out[o + 2] = (acc[2] / acc[3]).round().clamp(0.0, 255.0) as u8;
                out[o + 3] = acc[3].round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}
