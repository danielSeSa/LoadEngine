//! 2D raster / texture editor workspace: pure state and input handling (no egui).

pub mod canvas;
pub mod filters;
pub mod tools;
pub mod transform;

use std::fs;
use std::path::{Path, PathBuf};

use canvas::{BlendMode, ImageDocument, PxRect, SelOp, MAX_DIM};
use filters::Filter;
use tools::{BrushKind, BrushSettings, PaintStyle, Stroke};

use crate::game_engine::logic::{EntityId, GameState};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Brush,
    Eraser,
    Fill,
    Eyedropper,
    Gradient,
    Line,
    Rect,
    Ellipse,
    SelectRect,
    SelectEllipse,
    Lasso,
    Move,
    Text,
}

impl Tool {
    pub const ALL: [Tool; 13] = [
        Tool::Brush,
        Tool::Eraser,
        Tool::Fill,
        Tool::Gradient,
        Tool::Eyedropper,
        Tool::Line,
        Tool::Rect,
        Tool::Ellipse,
        Tool::SelectRect,
        Tool::SelectEllipse,
        Tool::Lasso,
        Tool::Move,
        Tool::Text,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Tool::Brush => "Brush",
            Tool::Eraser => "Eraser",
            Tool::Fill => "Bucket",
            Tool::Eyedropper => "Eyedropper",
            Tool::Gradient => "Gradient",
            Tool::Line => "Line",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::SelectRect => "Rect select",
            Tool::SelectEllipse => "Ellipse select",
            Tool::Lasso => "Lasso",
            Tool::Move => "Move",
            Tool::Text => "Text",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Tool::Brush => "🖌",
            Tool::Eraser => "⌫",
            Tool::Fill => "🪣",
            Tool::Eyedropper => "💧",
            Tool::Gradient => "▤",
            Tool::Line => "／",
            Tool::Rect => "▭",
            Tool::Ellipse => "◯",
            Tool::SelectRect => "⬚",
            Tool::SelectEllipse => "◌",
            Tool::Lasso => "➰",
            Tool::Move => "✥",
            Tool::Text => "T",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Brush => "Brush (B)",
            Tool::Eraser => "Eraser (E)",
            Tool::Fill => "Paint bucket (G)",
            Tool::Eyedropper => "Eyedropper (I) · Alt = background colour",
            Tool::Gradient => "Gradient (D) · drag from start to end",
            Tool::Line => "Line (U) · Shift = 45° steps",
            Tool::Rect => "Rectangle (R) · Shift = square",
            Tool::Ellipse => "Ellipse (O) · Shift = circle",
            Tool::SelectRect => "Rectangular select (M) · Shift add · Alt subtract",
            Tool::SelectEllipse => "Elliptical select (N) · Shift add · Alt subtract",
            Tool::Lasso => "Lasso (L) · Shift add · Alt subtract",
            Tool::Move => "Move selection content (V)",
            Tool::Text => "Text (T) · click to place",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GradMode {
    FgToBg,
    FgToTransparent,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    #[allow(dead_code)]
    pub ctrl: bool,
}

pub enum Drag {
    None,
    Stroke(Stroke),
    Shape { start: (f32, f32), cur: (f32, f32), mods: Mods },
    Lasso(Vec<(f32, f32)>, Mods),
}

#[derive(Clone, Copy)]
pub struct FilterParams {
    pub brightness: f32,
    pub contrast: f32,
    pub hue: f32,
    pub saturation: f32,
    pub lightness: f32,
    pub blur: f32,
    pub box_radius: u32,
    pub sharpen: f32,
    pub sharpen_radius: f32,
    pub threshold: u8,
    pub posterize: u32,
    pub vignette: f32,
    pub noise: f32,
    pub pixel: u32,
}

impl Default for FilterParams {
    fn default() -> Self {
        Self {
            brightness: 0.0,
            contrast: 0.0,
            hue: 0.0,
            saturation: 0.0,
            lightness: 0.0,
            blur: 3.0,
            box_radius: 3,
            sharpen: 1.0,
            sharpen_radius: 1.5,
            threshold: 128,
            posterize: 4,
            vignette: 0.6,
            noise: 0.2,
            pixel: 8,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FilterKind {
    BrightnessContrast,
    HueSaturation,
    AutoLevels,
    Invert,
    Grayscale,
    Sepia,
    Threshold,
    Posterize,
    GaussianBlur,
    BoxBlur,
    Sharpen,
    Pixelate,
    EdgeDetect,
    Noise,
    Vignette,
}

impl FilterKind {
    pub fn label(self) -> &'static str {
        match self {
            FilterKind::BrightnessContrast => "Brightness / Contrast",
            FilterKind::HueSaturation => "Hue / Saturation",
            FilterKind::AutoLevels => "Auto levels",
            FilterKind::Invert => "Invert colors",
            FilterKind::Grayscale => "Black & white",
            FilterKind::Sepia => "Sepia",
            FilterKind::Threshold => "Threshold",
            FilterKind::Posterize => "Posterize",
            FilterKind::GaussianBlur => "Gaussian blur",
            FilterKind::BoxBlur => "Box blur",
            FilterKind::Sharpen => "Sharpen",
            FilterKind::Pixelate => "Pixelate",
            FilterKind::EdgeDetect => "Edge detect",
            FilterKind::Noise => "Add noise",
            FilterKind::Vignette => "Vignette",
        }
    }

    /// Filters without settings are applied immediately.
    pub fn has_params(self) -> bool {
        !matches!(
            self,
            FilterKind::AutoLevels
                | FilterKind::Invert
                | FilterKind::Grayscale
                | FilterKind::Sepia
                | FilterKind::EdgeDetect
        )
    }
}

pub fn filter_of(k: FilterKind, f: &FilterParams) -> Filter {
    match k {
        FilterKind::BrightnessContrast => Filter::BrightnessContrast { brightness: f.brightness, contrast: f.contrast },
        FilterKind::HueSaturation => {
            Filter::HueSaturation { hue: f.hue, saturation: f.saturation, lightness: f.lightness }
        }
        FilterKind::AutoLevels => Filter::AutoLevels,
        FilterKind::Invert => Filter::Invert,
        FilterKind::Grayscale => Filter::Grayscale,
        FilterKind::Sepia => Filter::Sepia,
        FilterKind::Threshold => Filter::Threshold { level: f.threshold },
        FilterKind::Posterize => Filter::Posterize { levels: f.posterize },
        FilterKind::GaussianBlur => Filter::GaussianBlur { radius: f.blur },
        FilterKind::BoxBlur => Filter::BoxBlur { radius: f.box_radius },
        FilterKind::Sharpen => Filter::Sharpen { amount: f.sharpen, radius: f.sharpen_radius },
        FilterKind::Pixelate => Filter::Pixelate { size: f.pixel },
        FilterKind::EdgeDetect => Filter::EdgeDetect,
        FilterKind::Noise => Filter::Noise { amount: f.noise },
        FilterKind::Vignette => Filter::Vignette { amount: f.vignette },
    }
}

/// Which pop-up window is open (only one at a time).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialog {
    None,
    New,
    Open,
    SaveAs,
    Resize,
    Filter { kind: FilterKind, applied: bool, live: bool },
    CloseConfirm(usize),
    Help,
}

#[derive(Clone, Copy, Debug)]
pub enum CanvasOp {
    CropSelection,
    Resize(u32, u32),
    /// 1 = 90° clockwise, 2 = 180°, 3 = 90° counter-clockwise
    Rotate(u8),
    Flip(bool),
}

/// Internal clipboard (straight-alpha RGBA8).
pub struct Clip {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// Small built-in file browser (no extra crates, no native dialogs).
pub struct Browser {
    pub dir: PathBuf,
    pub dir_text: String,
    pub file_name: String,
    /// (name, is_dir) — folders first, then image files.
    pub entries: Vec<(String, bool)>,
    pub drives: Vec<String>,
    pub error: Option<String>,
}

impl Browser {
    pub fn new() -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let tex = cwd.join("textures");
        let dir = if tex.is_dir() { tex } else { cwd };
        let mut b = Self {
            dir_text: dir.to_string_lossy().into_owned(),
            dir,
            file_name: String::new(),
            entries: Vec::new(),
            drives: Vec::new(),
            error: None,
        };
        b.refresh();
        b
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
                        if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "tga") {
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

pub struct ImageEditorState {
    pub docs: Vec<ImageDocument>,
    pub active: usize,
    next_id: u64,

    pub tool: Tool,
    pub brush: BrushSettings,
    pub opacity: f32,
    pub mode: BlendMode,
    pub fg: [u8; 4],
    pub bg: [u8; 4],
    pub edit_bg_color: bool,
    pub hex: String,

    pub fill_tolerance: u8,
    pub fill_contiguous: bool,
    pub shape_filled: bool,
    pub shape_width: f32,
    pub gradient: GradMode,
    pub text: String,
    pub text_scale: u32,

    pub drag: Drag,
    pub cursor: Option<(f32, f32)>,
    pub status: String,

    pub dlg: Dialog,
    pub browser: Browser,
    pub clip: Option<Clip>,
    pub backup: Option<transform::Backup>,
    pub recent: Vec<[u8; 4]>,
    pub resize_w: u32,
    pub resize_h: u32,
    pub resize_lock: bool,
    /// Ids of closed documents; the UI drops their display textures.
    pub closed_ids: Vec<u64>,
    pub new_w: u32,
    pub new_h: u32,
    pub new_bg: usize,
    pub tiling: f32,
    pub filter: FilterParams,
}

impl ImageEditorState {
    pub fn new() -> Self {
        let mut s = Self {
            docs: Vec::new(),
            active: 0,
            next_id: 1,
            tool: Tool::Brush,
            brush: BrushSettings::default(),
            opacity: 1.0,
            mode: BlendMode::Normal,
            fg: [20, 20, 24, 255],
            bg: [255, 255, 255, 255],
            edit_bg_color: false,
            hex: String::new(),
            fill_tolerance: 24,
            fill_contiguous: true,
            shape_filled: false,
            shape_width: 4.0,
            gradient: GradMode::FgToBg,
            text: "Text".to_string(),
            text_scale: 3,
            drag: Drag::None,
            cursor: None,
            status: "Ready".to_string(),
            dlg: Dialog::None,
            browser: Browser::new(),
            clip: None,
            backup: None,
            recent: Vec::new(),
            resize_w: 512,
            resize_h: 512,
            resize_lock: true,
            closed_ids: Vec::new(),
            new_w: 1024,
            new_h: 1024,
            new_bg: 0,
            tiling: 1.0,
            filter: FilterParams::default(),
        };
        let _ = s.new_doc(512, 512, [255, 255, 255, 255]);
        s
    }

    pub fn doc(&self) -> Option<&ImageDocument> {
        self.docs.get(self.active)
    }
    pub fn doc_mut(&mut self) -> Option<&mut ImageDocument> {
        self.docs.get_mut(self.active)
    }

    fn style(&self) -> PaintStyle {
        PaintStyle { color: self.fg, opacity: self.opacity, mode: self.mode }
    }

    // ------------------------------------------------------------
    //  Documents
    // ------------------------------------------------------------

    pub fn new_doc(&mut self, w: u32, h: u32, bg: [u8; 4]) -> Result<(), String> {
        let id = self.next_id;
        let name = format!("Untitled {id}");
        let doc = ImageDocument::new(id, &name, w.min(MAX_DIM), h.min(MAX_DIM), bg)?;
        self.next_id += 1;
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.status = format!("Created {w}x{h} document");
        Ok(())
    }

    pub fn open_path(&mut self, path: &str) -> Result<(), String> {
        let p = Path::new(path.trim());
        let (w, h, rgba) = crate::shared::image_io::load(p)?;
        let id = self.next_id;
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
        let mut doc = ImageDocument::from_rgba(id, &name, w, h, rgba)?;
        doc.path = Some(p.to_path_buf());
        self.next_id += 1;
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.status = format!("Opened {name} ({w}x{h})");
        Ok(())
    }

    pub fn save_active(&mut self, path: &str) -> Result<(), String> {
        let mut p = path.trim().to_string();
        if Path::new(&p).extension().is_none() {
            p.push_str(".png");
        }
        let doc = self.docs.get_mut(self.active).ok_or("No document")?;
        doc.end_edit();
        doc.refresh();
        crate::shared::image_io::save(Path::new(&p), doc.width, doc.height, doc.composite())?;
        doc.path = Some(Path::new(&p).to_path_buf());
        doc.name = Path::new(&p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(p.clone());
        doc.modified = false;
        self.status = format!("Saved {p}");
        Ok(())
    }

    pub fn close_doc(&mut self, i: usize) -> Option<u64> {
        if i >= self.docs.len() {
            return None;
        }
        self.drag = Drag::None;
        let id = self.docs.remove(i).id;
        self.closed_ids.push(id);
        if self.backup.as_ref().map_or(false, |b| b.doc_id == id) {
            self.backup = None;
        }
        if self.active >= self.docs.len() && self.active > 0 {
            self.active -= 1;
        }
        Some(id)
    }

    pub fn swap_colors(&mut self) {
        std::mem::swap(&mut self.fg, &mut self.bg);
    }
    pub fn reset_colors(&mut self) {
        self.fg = [0, 0, 0, 255];
        self.bg = [255, 255, 255, 255];
    }

    pub fn memory_bytes(&self) -> u64 {
        self.docs.iter().map(|d| d.memory_bytes()).sum()
    }

    // ------------------------------------------------------------
    //  Pointer input (canvas coordinates; pixel (i) covers [i, i+1))
    // ------------------------------------------------------------

    pub fn pointer_down(&mut self, x: f32, y: f32, mods: Mods) {
        if !matches!(self.drag, Drag::None) {
            self.pointer_up(x, y);
        }
        let style = self.style();
        let (brush, tool) = (self.brush, self.tool);
        let (ix, iy) = (x.floor() as i32, y.floor() as i32);
        let (tol, contiguous) = (self.fill_tolerance, self.fill_contiguous);
        let (text, scale) = (self.text.clone(), self.text_scale);
        let Some(doc) = self.docs.get_mut(self.active) else { return };

        let mut status: Option<String> = None;
        let mut next: Option<Drag> = None;
        let mut picked: Option<[u8; 4]> = None;
        match tool {
            Tool::Brush | Tool::Eraser => {
                let kind = if tool == Tool::Eraser { BrushKind::Erase } else { BrushKind::Paint };
                let label = if tool == Tool::Eraser { "Erase" } else { "Brush stroke" };
                match Stroke::begin(doc, kind, brush, style, label) {
                    Some(mut st) => {
                        st.add_point(doc, x, y);
                        next = Some(Drag::Stroke(st));
                    }
                    None => status = Some("The active layer is hidden".into()),
                }
            }
            Tool::Fill => {
                status = Some(match tools::flood_fill(doc, ix, iy, &style, tol, contiguous) {
                    Some(r) => format!("Filled {}x{} px", r.width(), r.height()),
                    None => "Nothing to fill here".into(),
                });
            }
            Tool::Eyedropper => picked = tools::eyedrop(doc, ix, iy, true),
            Tool::Text => {
                if !tools::draw_text(doc, &text, ix, iy, scale, &style) {
                    status = Some("Nothing to draw (empty text or hidden layer)".into());
                }
            }
            Tool::Lasso => next = Some(Drag::Lasso(vec![(x, y)], mods)),
            _ => next = Some(Drag::Shape { start: (x, y), cur: (x, y), mods }),
        }
        if let Some(c) = picked {
            if mods.alt {
                self.bg = c;
            } else {
                self.fg = c;
            }
        }
        if let Some(s) = status {
            self.status = s;
        }
        if let Some(d) = next {
            self.drag = d;
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.cursor = Some((x, y));
        match &mut self.drag {
            Drag::Stroke(st) => {
                if let Some(doc) = self.docs.get_mut(self.active) {
                    st.add_point(doc, x, y);
                }
            }
            Drag::Shape { cur, .. } => *cur = (x, y),
            Drag::Lasso(pts, _) => {
                let far = pts.last().map_or(true, |l| (l.0 - x).hypot(l.1 - y) >= 1.5);
                if far && pts.len() < 20_000 {
                    pts.push((x, y));
                }
            }
            Drag::None => {}
        }
    }

    pub fn pointer_up(&mut self, x: f32, y: f32) {
        let drag = std::mem::replace(&mut self.drag, Drag::None);
        let style = self.style();
        let tool = self.tool;
        let (filled, width, grad) = (self.shape_filled, self.shape_width, self.gradient);
        let (fg, bg) = (self.fg, self.bg);
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let (w, h) = (doc.width, doc.height);
        let mut status: Option<String> = None;
        match drag {
            Drag::None => {}
            Drag::Stroke(mut st) => {
                st.add_point(doc, x, y);
                st.finish(doc);
            }
            Drag::Lasso(pts, mods) => {
                let sel = tools::lasso(&pts, w, h);
                tools::apply_selection(doc, sel, Self::sel_op(mods));
            }
            Drag::Shape { start, mods, .. } => {
                let ok = match tool {
                    Tool::Line => {
                        let end = constrain(start, (x, y), mods.shift, true);
                        tools::draw_line(doc, start, end, width, &style)
                    }
                    Tool::Rect => tools::draw_rect(doc, start, constrain(start, (x, y), mods.shift, false), filled, width, &style),
                    Tool::Ellipse => {
                        tools::draw_ellipse(doc, start, constrain(start, (x, y), mods.shift, false), filled, width, &style)
                    }
                    Tool::Gradient => {
                        let c1 = if grad == GradMode::FgToBg { bg } else { [fg[0], fg[1], fg[2], 0] };
                        tools::gradient(doc, start, (x, y), fg, c1, &style)
                    }
                    Tool::SelectRect => {
                        let sel = tools::marquee_rect(start, (x, y), w, h);
                        tools::apply_selection(doc, sel, Self::sel_op(mods));
                        true
                    }
                    Tool::SelectEllipse => {
                        let sel = tools::marquee_ellipse(start, (x, y), w, h);
                        tools::apply_selection(doc, sel, Self::sel_op(mods));
                        true
                    }
                    Tool::Move => {
                        let (dx, dy) = ((x - start.0).round() as i32, (y - start.1).round() as i32);
                        doc.move_content(dx, dy)
                    }
                    _ => true,
                };
                if !ok {
                    status = Some("Nothing was changed (hidden layer or empty region)".into());
                }
            }
        }
        if let Some(s) = status {
            self.status = s;
        }
    }

    fn sel_op(m: Mods) -> SelOp {
        if m.alt {
            SelOp::Subtract
        } else if m.shift {
            SelOp::Add
        } else {
            SelOp::Replace
        }
    }

    // ------------------------------------------------------------
    //  Filters
    // ------------------------------------------------------------

    pub fn apply_filter(&mut self, f: Filter) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        self.status = if filters::apply(doc, f) {
            format!("Applied {}", f.name())
        } else {
            "Filter not applied (hidden layer or empty selection)".into()
        };
    }

    // ------------------------------------------------------------
    //  Dialogs, files
    // ------------------------------------------------------------

    pub fn open_dialog(&mut self, d: Dialog) {
        match d {
            Dialog::Open => self.browser.refresh(),
            Dialog::SaveAs => {
                let (name, dir) = match self.docs.get(self.active) {
                    Some(doc) => (doc.name.clone(), doc.path.as_ref().and_then(|p| p.parent().map(|x| x.to_path_buf()))),
                    None => ("image".to_string(), None),
                };
                let mut n = name;
                if Path::new(&n).extension().is_none() {
                    n.push_str(".png");
                }
                self.browser.file_name = n;
                match dir {
                    Some(dir) if dir.is_dir() && !dir.as_os_str().is_empty() => self.browser.go(dir),
                    _ => self.browser.refresh(),
                }
            }
            Dialog::Resize => {
                if let Some(doc) = self.docs.get(self.active) {
                    self.resize_w = doc.width;
                    self.resize_h = doc.height;
                }
            }
            _ => {}
        }
        self.dlg = d;
    }

    /// Ctrl+S: save to the known path, or ask for one.
    pub fn quick_save(&mut self) {
        let path = self.docs.get(self.active).and_then(|d| d.path.clone());
        match path {
            Some(p) => {
                if let Err(e) = self.save_active(&p.to_string_lossy()) {
                    self.status = e;
                }
            }
            None => self.open_dialog(Dialog::SaveAs),
        }
    }

    pub fn push_recent(&mut self) {
        let c = [self.fg[0], self.fg[1], self.fg[2], 255];
        if self.recent.first() == Some(&c) {
            return;
        }
        self.recent.retain(|x| *x != c);
        self.recent.insert(0, c);
        self.recent.truncate(12);
    }

    // ------------------------------------------------------------
    //  Filters with live preview (preview = apply, cancel = undo)
    // ------------------------------------------------------------

    pub fn open_filter(&mut self, kind: FilterKind) {
        if !kind.has_params() {
            self.apply_filter(filter_of(kind, &self.filter));
            return;
        }
        let live = self.docs.get(self.active).map_or(false, |d| d.width as u64 * d.height as u64 <= 1_000_000);
        self.dlg = Dialog::Filter { kind, applied: false, live };
        if live {
            self.filter_preview();
        }
    }

    pub fn filter_preview(&mut self) {
        let Dialog::Filter { kind, applied, live } = self.dlg else { return };
        let f = filter_of(kind, &self.filter);
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        if applied {
            doc.undo();
        }
        let before = doc.edit_serial();
        let ok = filters::apply(doc, f);
        let changed = ok && doc.edit_serial() != before;
        self.dlg = Dialog::Filter { kind, applied: changed, live };
        self.status = if changed { format!("Preview: {}", f.name()) } else { "Preview: no visible change".into() };
    }

    pub fn filter_cancel(&mut self) {
        if let Dialog::Filter { applied: true, .. } = self.dlg {
            if let Some(doc) = self.docs.get_mut(self.active) {
                doc.undo();
            }
        }
        self.dlg = Dialog::None;
        self.status = "Filter cancelled".into();
    }

    pub fn filter_commit(&mut self) {
        if let Dialog::Filter { applied: false, .. } = self.dlg {
            self.filter_preview();
        }
        if let Dialog::Filter { kind, .. } = self.dlg {
            self.status = format!("Applied {}", kind.label());
        }
        self.dlg = Dialog::None;
    }

    // ------------------------------------------------------------
    //  Canvas operations (crop / resize / rotate / flip)
    // ------------------------------------------------------------

    pub fn can_undo_canvas(&self) -> bool {
        match (&self.backup, self.docs.get(self.active)) {
            (Some(b), Some(d)) => b.doc_id == d.id,
            _ => false,
        }
    }

    pub fn canvas_op(&mut self, op: CanvasOp) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        doc.end_edit();
        let backup = transform::snapshot(doc);
        let res = match op {
            CanvasOp::CropSelection => transform::crop_to_selection(doc),
            CanvasOp::Resize(w, h) => transform::resize(doc, w, h),
            CanvasOp::Rotate(q) => transform::rotate(doc, q),
            CanvasOp::Flip(h) => transform::flip(doc, h),
        };
        match res {
            Ok(msg) => {
                if backup.bytes() <= 256 * 1024 * 1024 {
                    self.backup = Some(backup);
                    self.status = format!("{msg} (Edit → Undo canvas change)");
                } else {
                    self.backup = None;
                    self.status = format!("{msg} (too large to undo)");
                }
            }
            Err(e) => self.status = e,
        }
    }

    pub fn undo_canvas(&mut self) {
        if !self.can_undo_canvas() {
            return;
        }
        let Some(b) = self.backup.take() else { return };
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        self.status = match transform::restore(doc, b) {
            Ok(m) => m,
            Err(e) => e,
        };
    }

    // ------------------------------------------------------------
    //  Copy / cut / paste (internal clipboard)
    // ------------------------------------------------------------

    pub fn copy_selection(&mut self, cut: bool) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let full = doc.full_rect();
        let region = doc.selection.as_ref().map_or(full, |s| s.bounds.intersect(full));
        if region.is_empty() {
            self.status = "Nothing to copy".into();
            return;
        }
        let w = doc.width as usize;
        let (rw, rh) = (region.width() as usize, region.height() as usize);
        let mut out = vec![0u8; rw * rh * 4];
        {
            let src = doc.layer_pixels();
            let sel = doc.selection.as_ref();
            for y in region.y0..region.y1 {
                for x in region.x0..region.x1 {
                    let cov = sel.map_or(255, |s| s.coverage(x, y) as u32);
                    if cov == 0 {
                        continue;
                    }
                    let i = (y as usize * w + x as usize) * 4;
                    let o = ((y - region.y0) as usize * rw + (x - region.x0) as usize) * 4;
                    out[o..o + 3].copy_from_slice(&src[i..i + 3]);
                    out[o + 3] = ((src[i + 3] as u32 * cov + 127) / 255) as u8;
                }
            }
        }
        let mut msg = format!("Copied {rw}x{rh} px (Ctrl+V to paste)");
        if cut {
            msg = if tools::clear_selection_content(doc) {
                format!("Cut {rw}x{rh} px (Ctrl+V to paste)")
            } else {
                "Copied, but the layer is hidden so nothing was removed".into()
            };
        }
        self.clip = Some(Clip { w: rw as u32, h: rh as u32, rgba: out });
        self.status = msg;
    }

    /// Pastes into a new layer (centered, or at the selection's corner).
    pub fn paste(&mut self) {
        let (cw, ch, data) = match &self.clip {
            Some(c) => (c.w as i32, c.h as i32, c.rgba.clone()),
            None => {
                self.status = "Clipboard is empty. Copy something first (Ctrl+C)".into();
                return;
            }
        };
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        if let Err(e) = doc.add_layer() {
            self.status = e;
            return;
        }
        let full = doc.full_rect();
        let (x0, y0) = match &doc.selection {
            Some(s) => (s.bounds.x0, s.bounds.y0),
            None => (((doc.width as i32 - cw) / 2).max(0), ((doc.height as i32 - ch) / 2).max(0)),
        };
        let dest = PxRect::new(x0, y0, x0 + cw, y0 + ch).intersect(full);
        if dest.is_empty() {
            self.status = "The pasted image is outside the canvas".into();
            return;
        }
        doc.begin_edit("Paste");
        doc.touch(dest);
        if let Some(ctx) = doc.paint_ctx() {
            let w = ctx.w as usize;
            let px = ctx.px;
            for y in dest.y0..dest.y1 {
                for x in dest.x0..dest.x1 {
                    let s = (((y - y0) * cw + (x - x0)) as usize) * 4;
                    let d = (y as usize * w + x as usize) * 4;
                    px[d..d + 4].copy_from_slice(&data[s..s + 4]);
                }
            }
        }
        doc.mark_dirty(dest);
        doc.end_edit();
        self.status = format!("Pasted {cw}x{ch} px into a new layer. Use the Move tool to place it.");
    }

    // ------------------------------------------------------------
    //  Engine integration ("Send as Texture")
    // ------------------------------------------------------------

    /// Copies the flattened image into the engine's TextureLib (one copy, no disk) and
    /// optionally assigns it to an object. Re-sending updates the same texture in place.
    pub fn send_to_engine(&mut self, gs: &mut GameState, target: Option<EntityId>) -> Result<String, String> {
        let tiling = self.tiling;
        let doc = self.docs.get_mut(self.active).ok_or("No document open")?;
        doc.end_edit();
        doc.refresh();
        let (w, h, name) = (doc.width, doc.height, doc.name.clone());
        let data = doc.composite().to_vec();
        let id = match doc.sent_texture {
            Some(id) if gs.textures.get(id).is_some() => {
                gs.textures.update(id, w, h, data);
                id
            }
            _ => {
                let id = gs.textures.insert(&name, w, h, data);
                doc.sent_texture = Some(id);
                id
            }
        };
        doc.live_dirty = false;
        let msg = match target.and_then(|e| gs.scene.get(e).map(|ent| (e, ent.name.clone()))) {
            Some((e, ent_name)) => {
                gs.assign_texture(e, id, tiling);
                format!("Texture '{name}' assigned to '{ent_name}'")
            }
            None => format!("Texture '{name}' stored in the engine library"),
        };
        gs.log(msg.clone());
        self.status = msg.clone();
        Ok(msg)
    }

    /// Per-frame: push finished edits to the engine when "Live link" is on.
    pub fn sync_live(&mut self, gs: &mut GameState) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        if !doc.live_link || !doc.live_dirty || doc.in_edit() {
            return;
        }
        let Some(id) = doc.sent_texture else { return };
        if gs.textures.get(id).is_none() {
            doc.sent_texture = None;
            return;
        }
        doc.refresh();
        let (w, h) = (doc.width, doc.height);
        gs.textures.update(id, w, h, doc.composite().to_vec());
        doc.live_dirty = false;
    }
}

/// Shift constraints: 45° steps for lines, squares/circles for shapes.
pub fn constrain(start: (f32, f32), end: (f32, f32), shift: bool, line: bool) -> (f32, f32) {
    if !shift {
        return end;
    }
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    if line {
        let len = dx.hypot(dy);
        let step = std::f32::consts::FRAC_PI_4;
        let ang = (dy.atan2(dx) / step).round() * step;
        (start.0 + len * ang.cos(), start.1 + len * ang.sin())
    } else {
        let d = dx.abs().max(dy.abs());
        (start.0 + d * if dx < 0.0 { -1.0 } else { 1.0 }, start.1 + d * if dy < 0.0 { -1.0 } else { 1.0 })
    }
}

pub fn rgba_to_hex(c: [u8; 4]) -> String {
    if c[3] == 255 {
        format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
    } else {
        format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3])
    }
}

pub fn hex_to_rgba(s: &str) -> Option<[u8; 4]> {
    let t = s.trim().trim_start_matches('#');
    if !t.is_ascii() {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok();
    match t.len() {
        3 => {
            let d = |i: usize| u8::from_str_radix(&t[i..i + 1], 16).ok().map(|v| v * 17);
            Some([d(0)?, d(1)?, d(2)?, 255])
        }
        6 => Some([p(0)?, p(2)?, p(4)?, 255]),
        8 => Some([p(0)?, p(2)?, p(4)?, p(6)?]),
        _ => None,
    }
}