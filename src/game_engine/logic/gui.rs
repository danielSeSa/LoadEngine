//! UI-only state of the Game Engine workspace: panels, dialogs, 2D camera, texture cache for
//! the 2D view, recent scenes. (The scene itself lives in `GameState`.)

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use egui::{ColorImage, TextureHandle, TextureId, TextureOptions};

use crate::shared::texture::TextureLib;
use super::EntityId;

pub const SCENE_EXT: &str = "lescene";
const CFG_FILE: &str = "loadengine_game.cfg";

#[derive(Clone)]
pub struct Cam2D {
    /// World position at the center of the view.
    pub pos: [f32; 2],
    /// Pixels per world unit.
    pub zoom: f32,
}

impl Cam2D {
    pub fn new() -> Self {
        Self { pos: [0.0, 0.0], zoom: 64.0 }
    }
}

/// Mouse drag in the 2D view (move / rotate / scale the selected object).
#[derive(Clone)]
pub struct Drag2D {
    pub id: EntityId,
    /// 0 = move, 1 = rotate, 2 = scale
    pub kind: u8,
    pub start_mouse: [f32; 2],
    pub start_world: [f32; 3],
    pub start_rot: f32,
    pub start_scale: [f32; 2],
    pub start_angle: f32,
    pub start_dist: f32,
}

/// Something the user asked for that must wait for the "unsaved changes" question.
#[derive(Clone, PartialEq)]
pub enum Pending {
    NewScene(bool),
    OpenScene(PathBuf),
}

#[derive(Clone, PartialEq)]
pub enum GameDialog {
    None,
    OpenScene,
    SaveAs,
    ImportImage,
    Help,
    Unsaved(Pending),
}

/// Small built-in file browser (no native dialogs, no extra crates).
pub struct FileBrowser {
    pub dir: PathBuf,
    pub dir_text: String,
    pub file_name: String,
    pub exts: Vec<String>,
    /// (name, is_dir): folders first, then files with a matching extension.
    pub entries: Vec<(String, bool)>,
    pub drives: Vec<String>,
    pub error: Option<String>,
}

impl FileBrowser {
    pub fn new() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let scenes = cwd.join("scenes");
        let dir = if scenes.is_dir() { scenes } else { cwd };
        Self {
            dir_text: dir.to_string_lossy().into_owned(),
            dir,
            file_name: String::new(),
            exts: vec![SCENE_EXT.to_string()],
            entries: Vec::new(),
            drives: Vec::new(),
            error: None,
        }
    }

    /// Prepares the browser for a new dialog.
    pub fn start(&mut self, exts: &[&str], file_name: &str) {
        self.exts = exts.iter().map(|s| s.to_string()).collect();
        self.file_name = file_name.to_string();
        self.refresh();
    }

    pub fn go(&mut self, dir: PathBuf) {
        self.dir_text = dir.to_string_lossy().into_owned();
        self.dir = dir;
        self.refresh();
    }

    pub fn up(&mut self) {
        if let Some(p) = self.dir.parent() {
            if !p.as_os_str().is_empty() {
                let p = p.to_path_buf();
                self.go(p);
            }
        }
    }

    pub fn refresh(&mut self) {
        self.entries.clear();
        self.error = None;
        match fs::read_dir(&self.dir) {
            Ok(rd) => {
                let mut dirs: Vec<(String, bool)> = Vec::new();
                let mut files: Vec<(String, bool)> = Vec::new();
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') {
                        continue;
                    }
                    let path = e.path();
                    if path.is_dir() {
                        dirs.push((name, true));
                    } else {
                        let ext = path.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
                        if self.exts.iter().any(|x| *x == ext) {
                            files.push((name, false));
                        }
                    }
                }
                dirs.sort_by_key(|(n, _)| n.to_lowercase());
                files.sort_by_key(|(n, _)| n.to_lowercase());
                self.entries.extend(dirs);
                self.entries.extend(files);
            }
            Err(e) => self.error = Some(format!("Cannot read this folder: {e}")),
        }
        self.drives.clear();
        if cfg!(windows) {
            for c in b'A'..=b'Z' {
                let d = format!("{}:\\", c as char);
                if Path::new(&d).exists() {
                    self.drives.push(d);
                }
            }
        }
    }
}

pub struct GameUi {
    pub show_hierarchy: bool,
    pub show_inspector: bool,
    pub show_bottom: bool,
    pub show_names: bool,
    pub cam2d: Cam2D,
    pub dlg: GameDialog,
    pub browser: FileBrowser,
    pub recent: Vec<PathBuf>,
    /// Message waiting to be shown in the status bar.
    pub pending_toast: Option<String>,
    /// (message, time when it disappears)
    pub toast: Option<(String, f64)>,
    /// Tilemap painting mode and the tile being painted (index + 1, 0 = none).
    pub painting: bool,
    pub brush: u16,
    pub drag2d: Option<Drag2D>,
    /// Set by the inspector; the menu code opens the "import image" dialog.
    pub request_import: bool,
    tex_cache: HashMap<u32, (u64, TextureHandle)>,
    scripts_cache: Vec<PathBuf>,
    scripts_time: f64,
}

impl GameUi {
    pub fn new() -> Self {
        let mut g = Self {
            show_hierarchy: true,
            show_inspector: true,
            show_bottom: true,
            show_names: false,
            cam2d: Cam2D::new(),
            dlg: GameDialog::None,
            browser: FileBrowser::new(),
            recent: Vec::new(),
            pending_toast: None,
            toast: None,
            painting: false,
            brush: 1,
            drag2d: None,
            request_import: false,
            tex_cache: HashMap::new(),
            scripts_cache: Vec::new(),
            scripts_time: -100.0,
        };
        g.load_cfg();
        g
    }

    pub fn say(&mut self, msg: impl Into<String>) {
        self.pending_toast = Some(msg.into());
    }

    fn load_cfg(&mut self) {
        if let Ok(text) = fs::read_to_string(CFG_FILE) {
            for line in text.lines() {
                if let Some(("recent", v)) = line.split_once('=') {
                    let p = PathBuf::from(v.trim());
                    if p.is_file() && self.recent.len() < 8 {
                        self.recent.push(p);
                    }
                }
            }
        }
    }

    pub fn add_recent(&mut self, p: PathBuf) {
        self.recent.retain(|x| *x != p);
        self.recent.insert(0, p);
        self.recent.truncate(8);
        let s: String = self.recent.iter().map(|r| format!("recent={}\n", r.display())).collect();
        let _ = fs::write(CFG_FILE, s);
    }

    /// Texture of the library as an egui texture (uploaded when new or changed).
    pub fn tex(&mut self, ctx: &egui::Context, lib: &TextureLib, id: u32) -> Option<TextureId> {
        if id == 0 {
            return None;
        }
        let td = lib.get(id)?;
        if let Some((rev, h)) = self.tex_cache.get(&id) {
            if *rev == td.rev {
                return Some(h.id());
            }
        }
        if td.w == 0 || td.h == 0 || td.rgba.len() != td.w as usize * td.h as usize * 4 {
            return None;
        }
        let img = ColorImage::from_rgba_unmultiplied([td.w as usize, td.h as usize], &td.rgba);
        let opts = TextureOptions {
            magnification: egui::TextureFilter::Nearest,
            minification: egui::TextureFilter::Linear,
            ..TextureOptions::NEAREST
        };
        let h = ctx.load_texture(format!("game_tex_{id}"), img, opts);
        let tid = h.id();
        self.tex_cache.insert(id, (td.rev, h));
        Some(tid)
    }

    /// `.les` scripts found on disk (used while the Code Editor is off). Rescans every few seconds.
    pub fn scripts_fallback(&mut self, now: f64) -> Vec<PathBuf> {
        if now - self.scripts_time > 3.0 {
            self.scripts_time = now;
            let mut v = Vec::new();
            scan_scripts(Path::new("scripts"), 4, &mut v);
            self.scripts_cache = v;
        }
        self.scripts_cache.clone()
    }
}

fn scan_scripts(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    if let Ok(rd) = fs::read_dir(dir) {
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                scan_scripts(&p, depth - 1, out);
            } else if p.extension().map_or(false, |e| e == "les") {
                out.push(p);
            }
        }
    }
}

/// Resizes a tile grid and keeps the tiles that still fit.
pub fn resize_tiles(old: &[u16], ow: u32, oh: u32, nw: u32, nh: u32) -> Vec<u16> {
    let mut out = vec![0u16; nw as usize * nh as usize];
    for y in 0..nh.min(oh) {
        for x in 0..nw.min(ow) {
            let (o, n) = ((y * ow + x) as usize, (y * nw + x) as usize);
            if let Some(v) = old.get(o) {
                out[n] = *v;
            }
        }
    }
    out
}