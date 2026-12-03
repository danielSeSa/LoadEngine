//! Lightweight PNG / JPEG / BMP / TGA import and export (pure-Rust `image` crate,
//! default features off). Files are flattened RGBA8; layers are not stored on disk.

use std::fs;
use std::path::Path;

/// Largest accepted image side / pixel count (the image editor canvas uses the same limits).
pub const MAX_DIM: u32 = 4096;
pub const MAX_PIXELS: u64 = 4096 * 4096;

/// Returns `(width, height, rgba8)`. Dimensions are checked *before* decoding.
pub fn load(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let (w, h) = image::image_dimensions(path).map_err(|e| e.to_string())?;
    if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM || w as u64 * h as u64 > MAX_PIXELS {
        return Err(format!("Image is {w}x{h}; the maximum is {MAX_DIM}x{MAX_DIM} pixels"));
    }
    let img = image::open(path).map_err(|e| e.to_string())?;
    Ok((w, h, img.into_rgba8().into_raw()))
}

/// Format is chosen by file extension: png, jpg/jpeg, bmp, tga.
pub fn save(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    if rgba.len() != w as usize * h as usize * 4 {
        return Err("Pixel buffer size mismatch".into());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => {
            // JPEG has no alpha: flatten over white.
            let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
            for p in rgba.chunks_exact(4) {
                let a = p[3] as u32;
                for c in 0..3 {
                    rgb.push(((p[c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8);
                }
            }
            let img = image::RgbImage::from_raw(w, h, rgb).ok_or("Could not build JPEG buffer")?;
            img.save(path).map_err(|e| e.to_string())
        }
        "png" | "bmp" | "tga" => {
            let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).ok_or("Could not build image buffer")?;
            img.save(path).map_err(|e| e.to_string())
        }
        other => Err(format!("Unsupported file type '.{other}' (use png, jpg, bmp or tga)")),
    }
}
