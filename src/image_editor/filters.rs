//! Pixel filters. They run on the selection bounds (or the whole layer), read a padded
//! copy so blurs have no seams, and blend back through the selection mask. Per-pixel work
//! and horizontal blur passes are split across up to 4 scoped threads (safe Rust).

use std::thread;

use super::canvas::ImageDocument;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Filter {
    /// Both in -1..=1.
    BrightnessContrast { brightness: f32, contrast: f32 },
    /// hue in degrees, saturation/lightness in -1..=1.
    HueSaturation { hue: f32, saturation: f32, lightness: f32 },
    GaussianBlur { radius: f32 },
    BoxBlur { radius: u32 },
    Sharpen { amount: f32, radius: f32 },
    Invert,
    Grayscale,
    Sepia,
    /// level 0..=255 (luminance cut-off)
    Threshold { level: u8 },
    /// levels per channel, 2..=16
    Posterize { levels: u32 },
    /// amount 0..=1 (darkens the corners of the region)
    Vignette { amount: f32 },
    /// amount 0..=1
    Noise { amount: f32 },
    /// block size in pixels, 2..=128
    Pixelate { size: u32 },
    EdgeDetect,
    /// Stretches each colour channel to the full 0..255 range.
    AutoLevels,
}

impl Filter {
    pub fn name(&self) -> &'static str {
        match self {
            Filter::BrightnessContrast { .. } => "Brightness/Contrast",
            Filter::HueSaturation { .. } => "Hue/Saturation",
            Filter::GaussianBlur { .. } => "Gaussian blur",
            Filter::BoxBlur { .. } => "Box blur",
            Filter::Sharpen { .. } => "Sharpen",
            Filter::Invert => "Invert",
            Filter::Grayscale => "Grayscale",
            Filter::Sepia => "Sepia",
            Filter::Threshold { .. } => "Threshold",
            Filter::Posterize { .. } => "Posterize",
            Filter::Vignette { .. } => "Vignette",
            Filter::Noise { .. } => "Add noise",
            Filter::Pixelate { .. } => "Pixelate",
            Filter::EdgeDetect => "Edge detect",
            Filter::AutoLevels => "Auto levels",
        }
    }

    fn padding(&self) -> i32 {
        match self {
            Filter::GaussianBlur { radius } | Filter::Sharpen { radius, .. } => (radius.clamp(0.0, 64.0) * 3.0).ceil() as i32 + 3,
            Filter::BoxBlur { radius } => (*radius).min(64) as i32 + 1,
            Filter::EdgeDetect => 1,
            _ => 0,
        }
    }
}

pub fn apply(doc: &mut ImageDocument, f: Filter) -> bool {
    if !doc.can_paint() {
        return false;
    }
    let full = doc.full_rect();
    let region = doc.selection.as_ref().map_or(full, |s| s.bounds.intersect(full));
    if region.is_empty() {
        return false;
    }
    let ext = region.expand(f.padding()).clamp(doc.width, doc.height);
    let mut buf = doc.active_region(ext);
    run(&mut buf, ext.width() as usize, ext.height() as usize, f);

    doc.begin_edit(f.name());
    doc.touch(region);
    if let Some(ctx) = doc.paint_ctx() {
        let (w, ew) = (ctx.w as usize, ext.width() as usize);
        let px = ctx.px;
        for y in region.y0..region.y1 {
            for x in region.x0..region.x1 {
                let cov = match ctx.sel {
                    None => 255,
                    Some(s) => s.coverage(x, y) as u32,
                };
                if cov == 0 {
                    continue;
                }
                let bi = ((y - ext.y0) as usize * ew + (x - ext.x0) as usize) * 4;
                let pi = (y as usize * w + x as usize) * 4;
                if cov == 255 {
                    px[pi..pi + 4].copy_from_slice(&buf[bi..bi + 4]);
                } else {
                    for c in 0..4 {
                        let (o, n) = (px[pi + c] as u32, buf[bi + c] as u32);
                        px[pi + c] = ((o * (255 - cov) + n * cov + 127) / 255) as u8;
                    }
                }
            }
        }
    }
    doc.mark_dirty(region);
    doc.end_edit();
    true
}

// =====================================================================
//  Threading helper
// =====================================================================

fn threads_for(bytes: usize) -> usize {
    if bytes < 256 * 1024 {
        return 1;
    }
    thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(4)
}

/// Run `f(row_index, row)` over all rows, splitting contiguous row bands across threads.
fn par_rows<F: Fn(usize, &mut [u8]) + Sync>(buf: &mut [u8], row_bytes: usize, f: F) {
    if row_bytes == 0 || buf.is_empty() {
        return;
    }
    let rows = buf.len() / row_bytes;
    let n = threads_for(buf.len()).min(rows.max(1));
    if n <= 1 {
        for (y, row) in buf.chunks_mut(row_bytes).enumerate() {
            f(y, row);
        }
        return;
    }
    let per = rows.div_ceil(n);
    thread::scope(|s| {
        for (ci, chunk) in buf.chunks_mut(per * row_bytes).enumerate() {
            let f = &f;
            s.spawn(move || {
                for (j, row) in chunk.chunks_mut(row_bytes).enumerate() {
                    f(ci * per + j, row);
                }
            });
        }
    });
}

// =====================================================================
//  Filters
// =====================================================================

fn run(buf: &mut Vec<u8>, w: usize, h: usize, f: Filter) {
    match f {
        Filter::Invert => par_rows(buf, w * 4, |_, row| {
            for p in row.chunks_exact_mut(4) {
                p[0] = 255 - p[0];
                p[1] = 255 - p[1];
                p[2] = 255 - p[2];
            }
        }),
        Filter::Grayscale => par_rows(buf, w * 4, |_, row| {
            for p in row.chunks_exact_mut(4) {
                let l = ((299 * p[0] as u32 + 587 * p[1] as u32 + 114 * p[2] as u32 + 500) / 1000) as u8;
                p[0] = l;
                p[1] = l;
                p[2] = l;
            }
        }),
        Filter::BrightnessContrast { brightness, contrast } => {
            let c255 = (contrast.clamp(-1.0, 1.0) * 255.0).min(254.0);
            let factor = 259.0 * (c255 + 255.0) / (255.0 * (259.0 - c255));
            let off = brightness.clamp(-1.0, 1.0) * 255.0;
            let mut lut = [0u8; 256];
            for (i, l) in lut.iter_mut().enumerate() {
                *l = (factor * (i as f32 - 128.0) + 128.0 + off).round().clamp(0.0, 255.0) as u8;
            }
            par_rows(buf, w * 4, |_, row| {
                for p in row.chunks_exact_mut(4) {
                    p[0] = lut[p[0] as usize];
                    p[1] = lut[p[1] as usize];
                    p[2] = lut[p[2] as usize];
                }
            });
        }
        Filter::HueSaturation { hue, saturation, lightness } => {
            let (s_adj, l_adj) = (saturation.clamp(-1.0, 1.0), lightness.clamp(-1.0, 1.0));
            par_rows(buf, w * 4, |_, row| {
                for p in row.chunks_exact_mut(4) {
                    let (mut hh, mut ss, mut ll) = rgb_to_hsl(p[0], p[1], p[2]);
                    hh = (hh + hue / 360.0).rem_euclid(1.0);
                    ss = if s_adj >= 0.0 { ss + (1.0 - ss) * s_adj } else { ss * (1.0 + s_adj) };
                    ll = if l_adj >= 0.0 { ll + (1.0 - ll) * l_adj } else { ll * (1.0 + l_adj) };
                    let (r, g, b) = hsl_to_rgb(hh, ss.clamp(0.0, 1.0), ll.clamp(0.0, 1.0));
                    p[0] = r;
                    p[1] = g;
                    p[2] = b;
                }
            });
        }
        Filter::BoxBlur { radius } => {
            premultiply(buf);
            box_blur(buf, w, h, radius.min(64) as usize);
            unpremultiply(buf);
        }
        Filter::GaussianBlur { radius } => {
            premultiply(buf);
            gaussian(buf, w, h, radius);
            unpremultiply(buf);
        }
        Filter::Sepia => par_rows(buf, w * 4, |_, row| {
            for p in row.chunks_exact_mut(4) {
                let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
                p[0] = (0.393 * r + 0.769 * g + 0.189 * b).min(255.0) as u8;
                p[1] = (0.349 * r + 0.686 * g + 0.168 * b).min(255.0) as u8;
                p[2] = (0.272 * r + 0.534 * g + 0.131 * b).min(255.0) as u8;
            }
        }),
        Filter::Threshold { level } => par_rows(buf, w * 4, |_, row| {
            for p in row.chunks_exact_mut(4) {
                let l = (299 * p[0] as u32 + 587 * p[1] as u32 + 114 * p[2] as u32 + 500) / 1000;
                let v = if l >= level as u32 { 255 } else { 0 };
                p[0] = v;
                p[1] = v;
                p[2] = v;
            }
        }),
        Filter::Posterize { levels } => {
            let n = (levels.clamp(2, 16) - 1) as f32;
            let mut lut = [0u8; 256];
            for (i, l) in lut.iter_mut().enumerate() {
                *l = ((i as f32 / 255.0 * n).round() / n * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            par_rows(buf, w * 4, |_, row| {
                for p in row.chunks_exact_mut(4) {
                    p[0] = lut[p[0] as usize];
                    p[1] = lut[p[1] as usize];
                    p[2] = lut[p[2] as usize];
                }
            });
        }
        Filter::Vignette { amount } => {
            let amt = amount.clamp(0.0, 1.0);
            let cx = (w as f32 - 1.0) * 0.5;
            let cy = (h as f32 - 1.0) * 0.5;
            let maxd = (cx * cx + cy * cy).sqrt().max(1.0);
            par_rows(buf, w * 4, |y, row| {
                let dy = y as f32 - cy;
                for (x, p) in row.chunks_exact_mut(4).enumerate() {
                    let dx = x as f32 - cx;
                    let d = ((dx * dx + dy * dy).sqrt() / maxd).clamp(0.0, 1.0);
                    let t = ((d - 0.35) / 0.65).clamp(0.0, 1.0);
                    let k = 1.0 - amt * t * t;
                    for c in 0..3 {
                        p[c] = (p[c] as f32 * k).round().clamp(0.0, 255.0) as u8;
                    }
                }
            });
        }
        Filter::Noise { amount } => {
            let amt = amount.clamp(0.0, 1.0) * 80.0;
            par_rows(buf, w * 4, |y, row| {
                for (x, p) in row.chunks_exact_mut(4).enumerate() {
                    let mut s = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ 0x27D4_EB2F;
                    s ^= s >> 15;
                    s = s.wrapping_mul(0x2C1B_3C6D);
                    s ^= s >> 12;
                    s = s.wrapping_mul(0x297A_2D39);
                    s ^= s >> 15;
                    let n = ((s & 0xFFFF) as f32 / 65535.0 - 0.5) * 2.0 * amt;
                    for c in 0..3 {
                        p[c] = (p[c] as f32 + n).round().clamp(0.0, 255.0) as u8;
                    }
                }
            });
        }
        Filter::Pixelate { size } => {
            let bs = size.clamp(2, 128) as usize;
            premultiply(buf);
            let mut by = 0;
            while by < h {
                let bh = bs.min(h - by);
                let mut bx = 0;
                while bx < w {
                    let bw = bs.min(w - bx);
                    let mut sum = [0u32; 4];
                    for y in by..by + bh {
                        for x in bx..bx + bw {
                            let i = (y * w + x) * 4;
                            for c in 0..4 {
                                sum[c] += buf[i + c] as u32;
                            }
                        }
                    }
                    let n = (bw * bh) as u32;
                    let mut avg = [0u8; 4];
                    for c in 0..4 {
                        avg[c] = ((sum[c] + n / 2) / n) as u8;
                    }
                    for y in by..by + bh {
                        for x in bx..bx + bw {
                            let i = (y * w + x) * 4;
                            buf[i..i + 4].copy_from_slice(&avg);
                        }
                    }
                    bx += bs;
                }
                by += bs;
            }
            unpremultiply(buf);
        }
        Filter::EdgeDetect => {
            let src = buf.clone();
            let lum = |x: isize, y: isize| -> f32 {
                let xx = x.clamp(0, w as isize - 1) as usize;
                let yy = y.clamp(0, h as isize - 1) as usize;
                let i = (yy * w + xx) * 4;
                0.299 * src[i] as f32 + 0.587 * src[i + 1] as f32 + 0.114 * src[i + 2] as f32
            };
            par_rows(buf, w * 4, |y, row| {
                for (x, p) in row.chunks_exact_mut(4).enumerate() {
                    let (xi, yi) = (x as isize, y as isize);
                    let gx = -lum(xi - 1, yi - 1) - 2.0 * lum(xi - 1, yi) - lum(xi - 1, yi + 1)
                        + lum(xi + 1, yi - 1)
                        + 2.0 * lum(xi + 1, yi)
                        + lum(xi + 1, yi + 1);
                    let gy = -lum(xi - 1, yi - 1) - 2.0 * lum(xi, yi - 1) - lum(xi + 1, yi - 1)
                        + lum(xi - 1, yi + 1)
                        + 2.0 * lum(xi, yi + 1)
                        + lum(xi + 1, yi + 1);
                    let m = (gx * gx + gy * gy).sqrt().min(255.0) as u8;
                    p[0] = m;
                    p[1] = m;
                    p[2] = m;
                }
            });
        }
        Filter::AutoLevels => {
            let mut lo = [255u8; 3];
            let mut hi = [0u8; 3];
            for p in buf.chunks_exact(4) {
                if p[3] == 0 {
                    continue;
                }
                for c in 0..3 {
                    lo[c] = lo[c].min(p[c]);
                    hi[c] = hi[c].max(p[c]);
                }
            }
            let mut luts = [[0u8; 256]; 3];
            for c in 0..3 {
                let (l, hh) = (lo[c] as f32, hi[c] as f32);
                for i in 0..256 {
                    luts[c][i] = if hh > l {
                        ((i as f32 - l) / (hh - l) * 255.0).round().clamp(0.0, 255.0) as u8
                    } else {
                        i as u8
                    };
                }
            }
            par_rows(buf, w * 4, |_, row| {
                for p in row.chunks_exact_mut(4) {
                    for c in 0..3 {
                        p[c] = luts[c][p[c] as usize];
                    }
                }
            });
        }
        Filter::Sharpen { amount, radius } => {
            let orig = buf.clone();
            premultiply(buf);
            gaussian(buf, w, h, radius);
            unpremultiply(buf);
            let amount = amount.clamp(0.0, 5.0);
            for (o, b) in orig.chunks_exact(4).zip(buf.chunks_exact_mut(4)) {
                if o[3] == 0 {
                    b.copy_from_slice(o);
                    continue;
                }
                for c in 0..3 {
                    let (ov, bv) = (o[c] as f32, b[c] as f32);
                    b[c] = (ov + amount * (ov - bv)).round().clamp(0.0, 255.0) as u8;
                }
                b[3] = o[3];
            }
        }
    }
}

fn premultiply(buf: &mut [u8]) {
    for p in buf.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            for c in 0..3 {
                p[c] = ((p[c] as u32 * a + 127) / 255) as u8;
            }
        }
    }
}

fn unpremultiply(buf: &mut [u8]) {
    for p in buf.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a == 0 {
            p[0] = 0;
            p[1] = 0;
            p[2] = 0;
        } else if a < 255 {
            for c in 0..3 {
                p[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// Three box blurs approximate a Gaussian of the given sigma.
fn gaussian(buf: &mut [u8], w: usize, h: usize, sigma: f32) {
    let sigma = sigma.clamp(0.0, 64.0);
    if sigma < 0.3 {
        return;
    }
    let n = 3.0_f32;
    let w_ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wl = wl.max(1);
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - n * (wl * wl) as f32 - 4.0 * n * wl as f32 - 3.0 * n) / (-4.0 * wl as f32 - 4.0);
    let m = m_ideal.round() as i32;
    for i in 0..3 {
        let size = if i < m { wl } else { wu };
        box_blur(buf, w, h, ((size - 1) / 2).max(0) as usize);
    }
}

fn box_blur(buf: &mut [u8], w: usize, h: usize, r: usize) {
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0u8; buf.len()];
    {
        let src: &[u8] = buf;
        par_rows(&mut tmp, w * 4, |y, row| box_h_row(&src[y * w * 4..(y + 1) * w * 4], row, w, r));
    }
    box_v(&tmp, buf, w, h, r);
}

fn box_h_row(s: &[u8], d: &mut [u8], w: usize, r: usize) {
    let div = (2 * r + 1) as u32;
    let half = div / 2;
    let px = |i: usize| -> [u32; 4] {
        let k = i.min(w - 1) * 4;
        [s[k] as u32, s[k + 1] as u32, s[k + 2] as u32, s[k + 3] as u32]
    };
    let p0 = px(0);
    let mut sum = [0u32; 4];
    for c in 0..4 {
        sum[c] = p0[c] * (r as u32 + 1);
    }
    for i in 1..=r {
        let p = px(i);
        for c in 0..4 {
            sum[c] += p[c];
        }
    }
    for x in 0..w {
        for c in 0..4 {
            d[x * 4 + c] = ((sum[c] + half) / div) as u8;
        }
        let add = px(x + r + 1);
        let sub = px(x.saturating_sub(r));
        for c in 0..4 {
            sum[c] = sum[c] + add[c] - sub[c];
        }
    }
}

/// Row-oriented vertical pass with per-column running sums (cache friendly).
fn box_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let stride = w * 4;
    let div = (2 * r + 1) as u32;
    let half = div / 2;
    let row = |y: usize| -> &[u8] {
        let y = y.min(h - 1);
        &src[y * stride..(y + 1) * stride]
    };
    let mut sums = vec![0u32; stride];
    let r0 = row(0);
    for i in 0..stride {
        sums[i] = r0[i] as u32 * (r as u32 + 1);
    }
    for k in 1..=r {
        let rk = row(k);
        for i in 0..stride {
            sums[i] += rk[i] as u32;
        }
    }
    for y in 0..h {
        let out = &mut dst[y * stride..(y + 1) * stride];
        for i in 0..stride {
            out[i] = ((sums[i] + half) / div) as u8;
        }
        let add = row(y + r + 1);
        let sub = row(y.saturating_sub(r));
        for i in 0..stride {
            sums[i] = sums[i] + add[i] as u32 - sub[i] as u32;
        }
    }
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) * 0.5;
    let d = mx - mn;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h * 6.0;
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match hp as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    let q = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (q(r1), q(g1), q(b1))
}