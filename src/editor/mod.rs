//! Code editor workspace: pure state and logic (no drawing). The UI lives in `ui/editor.rs`.
//editor folder

pub mod complete;
pub mod console;
pub mod diagnostics;
pub mod document;
pub mod edit;
pub mod find;
pub mod lexer;
pub mod palette;
pub mod theme;

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use console::{Console, Level};
use document::Document;
use find::{to_char_ranges, FindState};
use lexer::Lang;
use palette::Cmd;
use theme::ThemeId;

const SETTINGS_FILE: &str = "loadengine_editor.cfg";
const DEFAULT_FONT: f32 = 15.0;

const DEFAULT_SCRIPT: &str = r#"// LoadEngine Built-in Scripting
// Ctrl+S save | F5 run | Ctrl+P open file | Ctrl+Shift+P commands | F1 help

struct Player {
    health: f32,
    speed: f32,
}

fn on_start() {
    let player = Player { health: 100.0, speed: 5.5 };
    println!("Player ready: {}", player.health);
}

fn on_update(dt: f32) {
    // game loop
}
"#;

// =====================================================================
//  Small state types
// =====================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Console,
    Problems,
    Search,
}

#[derive(Clone, PartialEq)]
pub enum EDialog {
    None,
    CloseConfirm(usize),
    CloseAllConfirm,
    NewItem { dir: PathBuf, is_dir: bool },
    Rename(PathBuf),
    Delete(PathBuf),
    OpenFolder,
    Settings,
    Help,
}

pub struct TreeRow {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub depth: usize,
    pub open: bool,
}

pub struct Hit {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
    pub text: String,
}

#[derive(Default)]
pub struct ProjectSearch {
    pub query: String,
    pub case: bool,
    pub results: Vec<Hit>,
    pub searched: bool,
    pub truncated: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Commands,
    Files,
    Goto,
}

pub struct Palette {
    pub open: bool,
    pub mode: PaletteMode,
    pub query: String,
    pub sel: usize,
}

pub struct CompleteState {
    pub open: bool,
    pub items: Vec<complete::Item>,
    pub sel: usize,
    /// char index where the typed prefix starts
    pub start: usize,
    pub prefix_len: usize,
    /// (document id, caret) where the user pressed Esc
    pub dismissed: Option<(u64, usize)>,
    /// (document id, revision, caret) of the last evaluation
    pub key: (u64, u64, usize),
}

/// Folder picker used by "Open folder…" (no native dialog, no extra crates).
pub struct FolderBrowser {
    pub dir: PathBuf,
    pub text: String,
    pub dirs: Vec<String>,
    pub drives: Vec<String>,
    pub error: Option<String>,
}

impl FolderBrowser {
    pub fn new(dir: PathBuf) -> Self {
        let mut b = Self { text: dir.to_string_lossy().into_owned(), dir, dirs: Vec::new(), drives: Vec::new(), error: None };
        b.refresh();
        b
    }

    pub fn go(&mut self, dir: PathBuf) {
        self.text = dir.to_string_lossy().into_owned();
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
        self.dirs.clear();
        self.error = None;
        match fs::read_dir(&self.dir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if !name.starts_with('.') && e.path().is_dir() {
                        self.dirs.push(name);
                    }
                }
                self.dirs.sort_by_key(|n| n.to_lowercase());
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

fn hidden(name: &str) -> bool {
    name.starts_with('.') || name == "target" || name == "node_modules"
}

fn is_text_path(p: &Path) -> bool {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "les" | "rs" | "lua" | "py" | "js" | "ts" | "c" | "h" | "cpp" | "hpp" | "cs" | "java" | "json" | "toml" | "txt"
            | "md" | "wgsl" | "glsl" | "ini" | "cfg" | "yaml" | "yml" | "xml" | "html" | "css" | "vert" | "frag"
    )
}

fn scan_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || out.len() >= 5000 {
        return;
    }
    if let Ok(rd) = fs::read_dir(dir) {
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if hidden(&name) {
                continue;
            }
            if p.is_dir() {
                scan_files(&p, depth - 1, out);
            } else {
                out.push(p);
            }
        }
    }
}

fn walk_tree(dir: &Path, depth: usize, expanded: &HashSet<PathBuf>, out: &mut Vec<TreeRow>) {
    if depth > 10 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if hidden(&name) {
            continue;
        }
        if p.is_dir() {
            dirs.push((name, p));
        } else {
            files.push((name, p));
        }
    }
    dirs.sort_by_key(|(n, _)| n.to_lowercase());
    files.sort_by_key(|(n, _)| n.to_lowercase());
    for (name, p) in dirs {
        let open = expanded.contains(&p);
        out.push(TreeRow { path: p.clone(), name, is_dir: true, depth, open });
        if open {
            walk_tree(&p, depth + 1, expanded, out);
        }
    }
    for (name, p) in files {
        out.push(TreeRow { path: p, name, is_dir: false, depth, open: false });
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
}

// =====================================================================
//  EditorState
// =====================================================================

pub struct EditorState {
    pub docs: Vec<Document>,
    pub active: usize,
    next_id: u64,
    pub project_dir: PathBuf,
    /// Every file of the project (used by quick-open and project search).
    pub files: Vec<PathBuf>,
    /// Rows of the explorer tree that are currently visible.
    pub tree: Vec<TreeRow>,
    pub expanded: HashSet<PathBuf>,
    pub explorer_filter: String,
    pub console: Console,
    pub find: FindState,
    pub font_size: f32,
    pub show_explorer: bool,
    pub show_console: bool,
    pub bottom: BottomTab,
    /// Selection/caret that the UI applies in the next frame (char indices).
    pub pending_select: Option<(usize, usize)>,
    pub theme: ThemeId,
    pub auto_save: bool,
    pub trim_on_save: bool,
    pub show_guides: bool,
    pub recent: Vec<PathBuf>,
    pub dlg: EDialog,
    pub dlg_text: String,
    pub dlg_error: Option<String>,
    pub folder: FolderBrowser,
    pub palette: Palette,
    pub search: ProjectSearch,
    pub focus_search: bool,
    pub complete: CompleteState,
    words: Vec<String>,
    words_key: (u64, u64),
    last_autosave: f64,
    pub settings_dirty: bool,
    /// Cached text layout (key, galley) so idle frames never re-highlight.
    pub layout_cache: Option<(u64, Arc<egui::Galley>)>,
}

impl EditorState {
    pub fn new() -> Self {
        let mut s = Self {
            docs: Vec::new(),
            active: 0,
            next_id: 1,
            project_dir: PathBuf::from("scripts"),
            files: Vec::new(),
            tree: Vec::new(),
            expanded: HashSet::new(),
            explorer_filter: String::new(),
            console: Console::new(),
            find: FindState::default(),
            font_size: DEFAULT_FONT,
            show_explorer: true,
            show_console: true,
            bottom: BottomTab::Console,
            pending_select: None,
            theme: ThemeId::OneDark,
            auto_save: false,
            trim_on_save: false,
            show_guides: true,
            recent: Vec::new(),
            dlg: EDialog::None,
            dlg_text: String::new(),
            dlg_error: None,
            folder: FolderBrowser::new(PathBuf::from(".")),
            palette: Palette { open: false, mode: PaletteMode::Commands, query: String::new(), sel: 0 },
            search: ProjectSearch::default(),
            focus_search: false,
            complete: CompleteState {
                open: false,
                items: Vec::new(),
                sel: 0,
                start: 0,
                prefix_len: 0,
                dismissed: None,
                key: (0, 0, 0),
            },
            words: Vec::new(),
            words_key: (0, 0),
            last_autosave: 0.0,
            settings_dirty: false,
            layout_cache: None,
        };
        let (session, active) = s.load_settings();
        let _ = fs::create_dir_all(&s.project_dir);
        s.expanded.insert(s.project_dir.clone());
        s.refresh_files();
        let main_path = s.project_dir.join("main.les");
        if s.files.is_empty() {
            let _ = fs::write(&main_path, DEFAULT_SCRIPT);
            s.refresh_files();
        }
        s.console.info("Editor ready. Press F5 to build the active script, F1 for help.");
        for p in session {
            if p.is_file() {
                s.open_file(p);
            }
        }
        if s.docs.is_empty() && main_path.exists() {
            s.open_file(main_path);
        }
        s.active = active.min(s.docs.len().saturating_sub(1));
        s.folder = FolderBrowser::new(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        s.settings_dirty = false;
        s
    }

    // ------------------------------------------------------------
    //  Settings (plain text file next to the executable's working dir)
    // ------------------------------------------------------------

    fn load_settings(&mut self) -> (Vec<PathBuf>, usize) {
        let mut session = Vec::new();
        let mut active = 0usize;
        let Ok(text) = fs::read_to_string(SETTINGS_FILE) else { return (session, active) };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "theme" => {
                    if let Some(t) = ThemeId::from_key(v) {
                        self.theme = t;
                    }
                }
                "font" => {
                    if let Ok(f) = v.parse::<f32>() {
                        self.font_size = f.clamp(9.0, 40.0);
                    }
                }
                "auto_save" => self.auto_save = v == "1",
                "trim" => self.trim_on_save = v == "1",
                "guides" => self.show_guides = v == "1",
                "explorer" => self.show_explorer = v == "1",
                "console" => self.show_console = v == "1",
                "project" => {
                    let p = PathBuf::from(v);
                    if p.is_dir() {
                        self.project_dir = p;
                    }
                }
                "recent" => {
                    let p = PathBuf::from(v);
                    if p.is_file() && self.recent.len() < 10 {
                        self.recent.push(p);
                    }
                }
                "open" => session.push(PathBuf::from(v)),
                "active" => active = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        (session, active)
    }

    pub fn save_settings(&self) {
        let b = |x: bool| if x { "1" } else { "0" };
        let mut s = String::new();
        s.push_str(&format!("theme={}\n", self.theme.key()));
        s.push_str(&format!("font={}\n", self.font_size));
        s.push_str(&format!("auto_save={}\n", b(self.auto_save)));
        s.push_str(&format!("trim={}\n", b(self.trim_on_save)));
        s.push_str(&format!("guides={}\n", b(self.show_guides)));
        s.push_str(&format!("explorer={}\n", b(self.show_explorer)));
        s.push_str(&format!("console={}\n", b(self.show_console)));
        s.push_str(&format!("project={}\n", self.project_dir.display()));
        for r in &self.recent {
            s.push_str(&format!("recent={}\n", r.display()));
        }
        for d in self.docs.iter().filter(|d| !d.untitled) {
            s.push_str(&format!("open={}\n", d.path.display()));
        }
        s.push_str(&format!("active={}\n", self.active));
        let _ = fs::write(SETTINGS_FILE, s);
    }

    // ------------------------------------------------------------
    //  Files and explorer
    // ------------------------------------------------------------

    pub fn refresh_files(&mut self) {
        let mut files = Vec::new();
        scan_files(&self.project_dir, 8, &mut files);
        self.files = files;
        self.rebuild_tree();
    }

    pub fn rebuild_tree(&mut self) {
        self.tree.clear();
        let filter = self.explorer_filter.trim().to_lowercase();
        if !filter.is_empty() {
            for p in &self.files {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if name.to_lowercase().contains(&filter) {
                    self.tree.push(TreeRow { path: p.clone(), name, is_dir: false, depth: 0, open: false });
                    if self.tree.len() >= 300 {
                        break;
                    }
                }
            }
            return;
        }
        walk_tree(&self.project_dir, 0, &self.expanded, &mut self.tree);
    }

    pub fn toggle_dir(&mut self, p: &Path) {
        if !self.expanded.remove(p) {
            self.expanded.insert(p.to_path_buf());
        }
        self.rebuild_tree();
    }

    pub fn collapse_all(&mut self) {
        self.expanded.clear();
        self.expanded.insert(self.project_dir.clone());
        self.rebuild_tree();
    }

    pub fn rel_path(&self, p: &Path) -> String {
        p.strip_prefix(&self.project_dir).unwrap_or(p).to_string_lossy().replace('\\', "/")
    }

    fn push_recent(&mut self, p: &Path) {
        self.recent.retain(|x| x != p);
        self.recent.insert(0, p.to_path_buf());
        self.recent.truncate(10);
    }

    pub fn open_file(&mut self, path: PathBuf) {
        if let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.active = i;
            return;
        }
        match Document::open(self.next_id, path.clone()) {
            Ok(doc) => {
                self.next_id += 1;
                self.docs.push(doc);
                self.active = self.docs.len() - 1;
                self.push_recent(&path);
                self.settings_dirty = true;
            }
            Err(e) => self.console.error(format!("Cannot open {}: {e}", path.display())),
        }
    }

    pub fn open_at(&mut self, path: PathBuf, line: usize, col: usize) {
        self.open_file(path);
        self.goto(line, col);
    }

    pub fn new_file(&mut self) {
        let mut n = 1;
        let path = loop {
            let p = self.project_dir.join(format!("script_{n}.les"));
            if !p.exists() && !self.docs.iter().any(|d| d.path == p) {
                break p;
            }
            n += 1;
        };
        let mut doc = Document::new(self.next_id, path, "// New script\n".to_string(), true);
        doc.untitled = true;
        self.next_id += 1;
        self.docs.push(doc);
        self.active = self.docs.len() - 1;
        self.settings_dirty = true;
    }

    /// Asks first when the tab has unsaved changes.
    pub fn request_close(&mut self, idx: usize) {
        if idx >= self.docs.len() {
            return;
        }
        if self.docs[idx].dirty {
            self.dlg = EDialog::CloseConfirm(idx);
        } else {
            self.close_tab(idx);
        }
    }

    pub fn close_tab(&mut self, idx: usize) {
        if idx >= self.docs.len() {
            return;
        }
        self.docs.remove(idx);
        if self.active > idx {
            self.active -= 1;
        }
        self.active = self.active.min(self.docs.len().saturating_sub(1));
        self.complete.open = false;
        self.settings_dirty = true;
    }

    pub fn request_close_all(&mut self) {
        if self.docs.iter().any(|d| d.dirty) {
            self.dlg = EDialog::CloseAllConfirm;
        } else {
            self.docs.clear();
            self.active = 0;
            self.settings_dirty = true;
        }
    }

    pub fn save_active(&mut self) {
        let trim = self.trim_on_save;
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let name = doc.name();
        let res = doc.save(trim);
        let sel = doc.sel;
        match res {
            Ok(()) => {
                self.console.success(format!("Saved {name}"));
                if trim {
                    self.pending_select = Some(sel);
                }
                self.refresh_files();
            }
            Err(e) => self.console.error(format!("Failed to save {name}: {e}")),
        }
    }

    pub fn save_all(&mut self) {
        let trim = self.trim_on_save;
        let mut saved = 0;
        let mut errors = Vec::new();
        for d in self.docs.iter_mut().filter(|d| d.dirty) {
            match d.save(trim) {
                Ok(()) => saved += 1,
                Err(e) => errors.push(format!("Failed to save {}: {e}", d.name())),
            }
        }
        for e in errors {
            self.console.error(e);
        }
        if saved > 0 {
            self.console.success(format!("Saved {saved} file(s)"));
            self.refresh_files();
        }
    }

    /// Returns true while an auto-save is still waiting (the UI should repaint soon).
    pub fn autosave_tick(&mut self, now: f64) -> bool {
        if !self.auto_save || !self.docs.iter().any(|d| d.dirty && !d.untitled) {
            return false;
        }
        if now - self.last_autosave < 2.0 {
            return true;
        }
        self.last_autosave = now;
        for d in self.docs.iter_mut().filter(|d| d.dirty && !d.untitled) {
            let _ = d.save(false);
        }
        false
    }

    pub fn run_active(&mut self) {
        if self.docs.get(self.active).map_or(false, |d| d.dirty) {
            self.save_active();
        }
        let Some(doc) = self.docs.get(self.active) else { return };
        let name = doc.name();
        let diags = doc.diagnostics.clone();

        self.console.build(format!("Compiling {name}..."));
        if diags.is_empty() {
            self.console.success(format!("{name}: 0 errors (script runtime not wired yet)"));
            self.bottom = BottomTab::Console;
        } else {
            for d in &diags {
                self.console.push(
                    Level::Error,
                    format!("{name}:{}:{}: {}", d.line + 1, d.col + 1, d.message),
                    Some((d.line, d.col)),
                );
            }
            self.console.error(format!("Build failed with {} error(s)", diags.len()));
            self.bottom = BottomTab::Problems;
        }
        self.show_console = true;
    }

    pub fn goto(&mut self, line: usize, col: usize) {
        if let Some(doc) = self.docs.get(self.active) {
            let total = doc.text.chars().count();
            let line = line.min(doc.line_count() - 1);
            let base = doc.line_chars.get(line).copied().unwrap_or(total);
            let line_len = doc.line_text(line).chars().count();
            let idx = (base + col.min(line_len)).min(total);
            self.pending_select = Some((idx, idx));
        }
    }

    // ------------------------------------------------------------
    //  Project operations
    // ------------------------------------------------------------

    pub fn in_project(&self, p: &Path) -> bool {
        p.starts_with(&self.project_dir) && p != self.project_dir
    }

    pub fn set_project(&mut self, dir: PathBuf) -> Result<(), String> {
        if !dir.is_dir() {
            return Err("That folder does not exist".into());
        }
        self.project_dir = dir;
        self.expanded.clear();
        self.expanded.insert(self.project_dir.clone());
        self.explorer_filter.clear();
        self.refresh_files();
        self.settings_dirty = true;
        self.console.info(format!("Project folder: {}", self.project_dir.display()));
        Ok(())
    }

    pub fn create_item(&mut self, dir: &Path, name: &str, is_dir: bool) -> Result<(), String> {
        let name = name.trim();
        if !valid_name(name) {
            return Err("Please type a valid name (no slashes or special characters)".into());
        }
        let mut fname = name.to_string();
        if !is_dir && Path::new(&fname).extension().is_none() {
            fname.push_str(".les");
        }
        let p = dir.join(&fname);
        if p.exists() {
            return Err("A file or folder with this name already exists".into());
        }
        let res = if is_dir { fs::create_dir_all(&p) } else { fs::write(&p, "") };
        res.map_err(|e| e.to_string())?;
        self.expanded.insert(dir.to_path_buf());
        self.refresh_files();
        if !is_dir {
            self.open_file(p);
        }
        Ok(())
    }

    pub fn rename_item(&mut self, old: &Path, new_name: &str) -> Result<(), String> {
        let new_name = new_name.trim();
        if !self.in_project(old) {
            return Err("This item cannot be renamed".into());
        }
        if !valid_name(new_name) {
            return Err("Please type a valid name (no slashes or special characters)".into());
        }
        let Some(parent) = old.parent() else { return Err("Invalid path".into()) };
        let new = parent.join(new_name);
        if new.exists() {
            return Err("A file or folder with this name already exists".into());
        }
        fs::rename(old, &new).map_err(|e| e.to_string())?;
        for d in self.docs.iter_mut() {
            if d.path == old {
                d.path = new.clone();
                d.lang = Lang::from_path(&new);
                d.refresh();
            } else if let Ok(rel) = d.path.strip_prefix(old) {
                d.path = new.join(rel);
            }
        }
        self.refresh_files();
        self.settings_dirty = true;
        Ok(())
    }

    pub fn delete_item(&mut self, path: &Path) -> Result<(), String> {
        if !self.in_project(path) {
            return Err("This item cannot be deleted".into());
        }
        let mut i = 0;
        while i < self.docs.len() {
            if self.docs[i].path.starts_with(path) {
                self.close_tab(i);
            } else {
                i += 1;
            }
        }
        let res = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
        res.map_err(|e| e.to_string())?;
        self.refresh_files();
        Ok(())
    }

    pub fn search_project(&mut self) {
        let q = self.search.query.clone();
        self.search.results.clear();
        self.search.searched = true;
        self.search.truncated = false;
        if q.is_empty() {
            return;
        }
        let case = self.search.case;
        let qn = if case { q } else { q.to_ascii_lowercase() };
        let mut bytes = 0usize;
        let mut hits: Vec<Hit> = Vec::new();
        'files: for p in &self.files {
            if !is_text_path(p) {
                continue;
            }
            let text = match self.docs.iter().find(|d| &d.path == p) {
                Some(d) => d.text.clone(),
                None => match fs::metadata(p) {
                    Ok(m) if m.len() < 2_000_000 => fs::read_to_string(p).unwrap_or_default(),
                    _ => continue,
                },
            };
            bytes += text.len();
            if bytes > 30_000_000 {
                self.search.truncated = true;
                break;
            }
            let lowered = if case { None } else { Some(text.to_ascii_lowercase()) };
            let hay: &str = lowered.as_deref().unwrap_or(&text);
            for (ln, (line, hline)) in text.lines().zip(hay.lines()).enumerate() {
                if let Some(pos) = hline.find(qn.as_str()) {
                    let col = line.get(..pos).map_or(0, |s| s.chars().count());
                    let shown: String = line.trim().chars().take(140).collect();
                    hits.push(Hit { path: p.clone(), line: ln, col, text: shown });
                    if hits.len() >= 500 {
                        self.search.truncated = true;
                        break 'files;
                    }
                }
            }
        }
        self.search.results = hits;
    }

    // ------------------------------------------------------------
    //  Find & replace in the active file
    // ------------------------------------------------------------

    pub fn find_next(&mut self, forward: bool) {
        let Some(doc) = self.docs.get(self.active) else { return };
        let byte_matches = self.find.matches(&doc.text);
        if byte_matches.is_empty() {
            return;
        }
        let ranges = to_char_ranges(&doc.text, &byte_matches);
        let (lo, hi) = (doc.sel.0.min(doc.sel.1), doc.sel.0.max(doc.sel.1));
        let pick = if forward {
            ranges.iter().find(|r| r.0 >= hi).or(ranges.first())
        } else {
            ranges.iter().rev().find(|r| r.1 <= lo).or(ranges.last())
        };
        self.pending_select = pick.copied();
    }

    pub fn replace_current(&mut self) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let (a, b) = (doc.sel.0.min(doc.sel.1), doc.sel.0.max(doc.sel.1));
        let selected: String = doc.text.chars().skip(a).take(b - a).collect();
        let eq = if self.find.case_sensitive {
            selected == self.find.query
        } else {
            selected.eq_ignore_ascii_case(&self.find.query)
        };
        if a != b && eq {
            let c = edit::replace_range_chars(&mut doc.text, a, b, &self.find.replace);
            doc.sel = (c, c);
            doc.dirty = true;
            doc.refresh();
            self.pending_select = Some((c, c));
        }
        self.find_next(true);
    }

    pub fn replace_all(&mut self) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let m = self.find.matches(&doc.text);
        if m.is_empty() {
            return;
        }
        let mut out = String::with_capacity(doc.text.len());
        let mut last = 0;
        for &(s, e) in &m {
            out.push_str(&doc.text[last..s]);
            out.push_str(&self.find.replace);
            last = e;
        }
        out.push_str(&doc.text[last..]);
        doc.text = out;
        doc.dirty = true;
        doc.refresh();
        let c = doc.sel.1.min(doc.text.chars().count());
        doc.sel = (c, c);
        self.pending_select = Some((c, c));
        self.console.info(format!("Replaced {} occurrence(s)", m.len()));
    }

    // ------------------------------------------------------------
    //  Auto-complete
    // ------------------------------------------------------------

    fn ensure_words(&mut self) {
        let Some(doc) = self.docs.get(self.active) else { return };
        let key = (doc.id, doc.rev);
        if self.words_key == key {
            return;
        }
        let mut set = BTreeSet::new();
        for d in &self.docs {
            if d.text.len() < 1_500_000 {
                complete::collect_words(&d.text, &mut set);
            }
        }
        self.words = set.into_iter().collect();
        self.words_key = key;
    }

    /// Call once per frame after the text editor was shown.
    pub fn update_completion(&mut self, text_changed: bool, manual: bool) {
        let (id, rev, caret, collapsed, in_sc, lang) = match self.docs.get(self.active) {
            Some(d) => (d.id, d.rev, d.sel.1, d.sel.0 == d.sel.1, d.in_string_or_comment(d.sel.1), d.lang),
            None => {
                self.complete.open = false;
                return;
            }
        };
        let key = (id, rev, caret);
        if !collapsed {
            self.complete.open = false;
            self.complete.key = key;
            return;
        }
        if !(text_changed || manual) {
            if key != self.complete.key {
                self.complete.open = false;
            }
            self.complete.key = key;
            return;
        }
        if !manual && (in_sc || self.complete.dismissed == Some((id, caret))) {
            self.complete.open = false;
            self.complete.key = key;
            return;
        }
        let (start, prefix) = match self.docs.get(self.active) {
            Some(d) => edit::word_before(&d.text, caret),
            None => return,
        };
        let min = if manual { 1 } else { 2 };
        if prefix.len() < min || prefix.starts_with(|c: char| c.is_ascii_digit()) {
            self.complete.open = false;
            self.complete.key = key;
            return;
        }
        self.ensure_words();
        let items = complete::candidates(&prefix, lang, &self.words);
        self.complete.key = key;
        if items.is_empty() {
            self.complete.open = false;
            return;
        }
        self.complete.open = true;
        self.complete.items = items;
        self.complete.sel = 0;
        self.complete.start = start;
        self.complete.prefix_len = prefix.chars().count();
    }

    pub fn accept_completion(&mut self, idx: usize) {
        let Some(item) = self.complete.items.get(idx).cloned() else { return };
        let (start, plen) = (self.complete.start, self.complete.prefix_len);
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let indent = edit::indent_of_line(&doc.text, start);
        let mut body = String::new();
        for (i, line) in item.insert.split('\n').enumerate() {
            if i > 0 {
                body.push('\n');
                body.push_str(&indent);
            }
            body.push_str(line);
        }
        let mut caret_off: Option<usize> = None;
        if let Some(pos) = body.find("$0") {
            caret_off = Some(body[..pos].chars().count());
            body = body.replacen("$0", "", 1);
        }
        let new_caret = start + caret_off.unwrap_or_else(|| body.chars().count());
        edit::replace_range_chars(&mut doc.text, start, start + plen, &body);
        doc.sel = (new_caret, new_caret);
        doc.dirty = true;
        doc.refresh();
        let id = doc.id;
        self.pending_select = Some((new_caret, new_caret));
        self.complete.open = false;
        self.complete.dismissed = Some((id, new_caret));
    }

    // ------------------------------------------------------------
    //  Commands (palette, menus, shortcuts)
    // ------------------------------------------------------------

    pub fn open_palette(&mut self, mode: PaletteMode) {
        self.palette.open = true;
        self.palette.mode = mode;
        self.palette.query.clear();
        self.palette.sel = 0;
    }

    fn apply_edit<F: FnOnce(&mut String, (usize, usize)) -> (usize, usize)>(&mut self, f: F) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let sel = f(&mut doc.text, doc.sel);
        doc.sel = sel;
        doc.dirty = true;
        doc.refresh();
        self.pending_select = Some(sel);
    }

    pub fn change_font(&mut self, f: f32) {
        self.font_size = f.clamp(9.0, 40.0);
        self.settings_dirty = true;
    }

    pub fn run_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::NewFile => self.new_file(),
            Cmd::NewFolder => {
                self.dlg_text = "new_folder".into();
                self.dlg_error = None;
                self.dlg = EDialog::NewItem { dir: self.project_dir.clone(), is_dir: true };
            }
            Cmd::OpenFolder => {
                self.folder.refresh();
                self.dlg = EDialog::OpenFolder;
            }
            Cmd::QuickOpen => self.open_palette(PaletteMode::Files),
            Cmd::Save => self.save_active(),
            Cmd::SaveAll => self.save_all(),
            Cmd::CloseTab => {
                let i = self.active;
                self.request_close(i);
            }
            Cmd::CloseAll => self.request_close_all(),
            Cmd::Run => self.run_active(),
            Cmd::Find => {
                self.find.open = true;
                self.find.focus_query = true;
            }
            Cmd::FindInProject => {
                self.show_console = true;
                self.bottom = BottomTab::Search;
                self.focus_search = true;
                self.settings_dirty = true;
            }
            Cmd::GotoLine => self.open_palette(PaletteMode::Goto),
            Cmd::ToggleExplorer => {
                self.show_explorer = !self.show_explorer;
                self.settings_dirty = true;
            }
            Cmd::ToggleBottom => {
                self.show_console = !self.show_console;
                self.settings_dirty = true;
            }
            Cmd::FontBigger => self.change_font(self.font_size + 1.0),
            Cmd::FontSmaller => self.change_font(self.font_size - 1.0),
            Cmd::FontReset => self.change_font(DEFAULT_FONT),
            Cmd::ToggleAutoSave => {
                self.auto_save = !self.auto_save;
                self.settings_dirty = true;
            }
            Cmd::ToggleGuides => {
                self.show_guides = !self.show_guides;
                self.settings_dirty = true;
            }
            Cmd::ToggleTrim => {
                self.trim_on_save = !self.trim_on_save;
                self.settings_dirty = true;
            }
            Cmd::TrimNow => {
                if let Some(doc) = self.docs.get_mut(self.active) {
                    doc.trim_trailing();
                    self.pending_select = Some(doc.sel);
                }
            }
            Cmd::DuplicateLine => self.apply_edit(edit::duplicate_lines),
            Cmd::DeleteLine => self.apply_edit(edit::delete_lines),
            Cmd::MoveLineUp => self.apply_edit(|t, s| edit::move_lines(t, s, true)),
            Cmd::MoveLineDown => self.apply_edit(|t, s| edit::move_lines(t, s, false)),
            Cmd::ToggleComment => {
                let marker = self.docs.get(self.active).map_or("", |d| d.lang.line_comment());
                self.apply_edit(|t, s| edit::toggle_comment(t, s, marker));
            }
            Cmd::RefreshExplorer => self.refresh_files(),
            Cmd::Settings => self.dlg = EDialog::Settings,
            Cmd::Help => self.dlg = EDialog::Help,
            Cmd::Theme(t) => {
                self.theme = t;
                self.settings_dirty = true;
            }
        }
    }
}