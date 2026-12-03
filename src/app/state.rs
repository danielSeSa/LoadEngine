// Copyright (c) 2026 Seyed Daniel Seyed Saadat.
// Licensed under the LoadEngine Community Source-Available License (LCSAL) v1.0.

//! Which workspaces exist and which are turned on: `Workspace`, `Screen`, `AppState`.
//! Turning a workspace on creates its state, turning it off frees it. No window / GPU code here
//! (that lives in `window.rs`).

use std::fs;
use std::path::PathBuf;

use crate::code_editor::logic::EditorState;
use crate::game_engine::logic::{GameState, PlayMode};
use crate::game_engine::render::Link;
use crate::image_editor::logic::ImageEditorState;
use crate::modeling::logic::ModelState;

// =====================================================================
//  Workspaces
// =====================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Workspace {
    GameEngine,
    Modeling,
    CodeEditor,
    ImageEditor,
    Audio,
}

impl Workspace {
    pub const ALL: [Workspace; 5] =
        [Workspace::GameEngine, Workspace::Modeling, Workspace::CodeEditor, Workspace::ImageEditor, Workspace::Audio];

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            Workspace::GameEngine => "🎮 Game Engine",
            Workspace::Modeling => "🧊 Modeling",
            Workspace::CodeEditor => "💻 Code Editor",
            Workspace::ImageEditor => "🖼 Image Editor",
            Workspace::Audio => "🎵 Audio Studio",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Workspace::GameEngine => "Game Engine",
            Workspace::Modeling => "Modeling",
            Workspace::CodeEditor => "Code Editor",
            Workspace::ImageEditor => "Image Editor",
            Workspace::Audio => "Audio Studio",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Workspace::GameEngine => "Build scenes, place objects, write scripts and play your game.",
            Workspace::Modeling => "Create and edit 3D meshes (vertices, edges, faces).",
            Workspace::CodeEditor => "Write scripts and text files with highlighting and auto-complete.",
            Workspace::ImageEditor => "Paint, edit layers, apply filters and make textures.",
            Workspace::Audio => "Compose music, mix audio channels and arrange sound effects.",
        }
    }

    /// What this workspace costs while it is turned on.
    pub fn cost_hint(self) -> &'static str {
        match self {
            Workspace::GameEngine => "Uses the GPU (3D renderer)",
            Workspace::Modeling => "CPU only, light",
            Workspace::CodeEditor => "Very light",
            Workspace::ImageEditor => "Memory grows with open images",
            Workspace::Audio => "Very light",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Workspace::GameEngine => "game",
            Workspace::Modeling => "modeling",
            Workspace::CodeEditor => "code",
            Workspace::ImageEditor => "image",
            Workspace::Audio => "audio",
        }
    }

    pub fn from_key(k: &str) -> Option<Workspace> {
        Workspace::ALL.into_iter().find(|w| w.key() == k)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    /// Start screen: the user picks which workspaces to turn on.
    Launcher,
    Workspaces,
}

pub(super) const PREFS_FILE: &str = "loadengine_workspaces.cfg";

/// Whatever is shared between workspaces lives in `game_engine::logic` (scene, mesh library, texture
/// library). It is small and always present; the heavy parts of every workspace
/// (renderer, documents, edit meshes, caches) exist only while that workspace is on.
pub struct AppState {
    pub screen: Screen,
    pub active_workspace: Workspace,
    enabled: [bool; 5],
    /// Check marks on the start screen.
    pub launcher_pick: [bool; 5],
    /// Start directly with the last set of workspaces.
    pub skip_launcher: bool,
    /// A workspace waiting for the "unsaved changes" answer.
    pub pending_close: Option<Workspace>,
    /// Image documents whose display textures the UI must drop.
    pub freed_image_docs: Vec<u64>,

    pub editor: Option<EditorState>,
    pub game: GameState,
    pub modeling: Option<ModelState>,
    pub link: Link,
    pub image_editor: Option<ImageEditorState>,
    pub audio: Option<crate::audio_studio::logic::state::AudioState>,
}

impl AppState {
    pub fn new() -> Self {
        let mut app = Self {
            screen: Screen::Launcher,
            active_workspace: Workspace::GameEngine,
            enabled: [false; 5],
            launcher_pick: [true, false, false, false, false],
            skip_launcher: false,
            pending_close: None,
            freed_image_docs: Vec::new(),
            editor: None,
            game: GameState::new(),
            modeling: None,
            link: Link::new(),
            image_editor: None,
            audio: None,
        };
        app.load_prefs();
        if app.skip_launcher && app.launcher_pick.iter().any(|&b| b) {
            let pick = app.launcher_pick;
            app.start(pick);
        }
        app
    }

    // ------------------------------------------------------------
    //  Queries
    // ------------------------------------------------------------

    pub fn is_enabled(&self, ws: Workspace) -> bool {
        self.enabled[ws.idx()]
    }

    pub fn enabled_list(&self) -> Vec<Workspace> {
        Workspace::ALL.into_iter().filter(|w| self.is_enabled(*w)).collect()
    }

    /// Names of things that would be lost if `ws` were turned off.
    pub fn unsaved(&self, ws: Workspace) -> Vec<String> {
        match ws {
            Workspace::CodeEditor => self
                .editor
                .as_ref()
                .map(|e| e.docs.iter().filter(|d| d.dirty).map(|d| d.name()).collect())
                .unwrap_or_default(),
            Workspace::ImageEditor => self
                .image_editor
                .as_ref()
                .map(|e| e.docs.iter().filter(|d| d.modified).map(|d| d.name.clone()).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    // ------------------------------------------------------------
    //  Turning workspaces on / off
    // ------------------------------------------------------------

    /// Start screen "Start" button.
    pub fn start(&mut self, pick: [bool; 5]) {
        for ws in Workspace::ALL {
            if pick[ws.idx()] {
                self.enable_state(ws);
            }
        }
        if let Some(first) = Workspace::ALL.into_iter().find(|w| pick[w.idx()]) {
            self.active_workspace = first;
            self.screen = Screen::Workspaces;
        }
        self.persist();
    }

    fn enable_state(&mut self, ws: Workspace) {
        self.enabled[ws.idx()] = true;
        match ws {
            // The GPU renderer is created by `State::sync_gpu`.
            Workspace::GameEngine => {}
            Workspace::Modeling => {
                if self.modeling.is_none() {
                    self.modeling = Some(ModelState::new());
                }
            }
            Workspace::CodeEditor => {
                if self.editor.is_none() {
                    self.editor = Some(EditorState::new());
                }
            }
            Workspace::ImageEditor => {
                if self.image_editor.is_none() {
                    self.image_editor = Some(ImageEditorState::new());
                }
            }
            Workspace::Audio => {
                if self.audio.is_none() {
                    self.audio = Some(crate::audio_studio::logic::state::AudioState::default());
                }
            }
        }
    }

    /// Turns a workspace on (if needed) and switches to it.
    pub fn enable(&mut self, ws: Workspace) {
        if !self.is_enabled(ws) {
            self.enable_state(ws);
            self.persist();
        }
        self.active_workspace = ws;
        self.screen = Screen::Workspaces;
    }

    /// Turns a workspace off; asks first when something would be lost.
    pub fn request_disable(&mut self, ws: Workspace) {
        if self.unsaved(ws).is_empty() {
            self.disable_now(ws);
        } else {
            self.pending_close = Some(ws);
        }
    }

    /// Frees everything the workspace owns.
    pub fn disable_now(&mut self, ws: Workspace) {
        match ws {
            Workspace::GameEngine => {
                if self.game.mode != PlayMode::Edit {
                    self.game.stop();
                }
                self.game.gizmo = None;
            }
            Workspace::Modeling => {
                self.modeling = None;
                self.game.edit_request = None;
            }
            Workspace::CodeEditor => {
                if let Some(ed) = self.editor.take() {
                    ed.save_settings();
                }
            }
            Workspace::ImageEditor => {
                if let Some(ed) = self.image_editor.take() {
                    self.freed_image_docs.extend(ed.docs.iter().map(|d| d.id));
                }
            }
            Workspace::Audio => {
                self.audio = None;
            }
        }
        self.enabled[ws.idx()] = false;
        if self.pending_close == Some(ws) {
            self.pending_close = None;
        }
        if self.active_workspace == ws {
            match self.enabled_list().first() {
                Some(next) => self.active_workspace = *next,
                None => self.screen = Screen::Launcher,
            }
        }
        self.persist();
    }

    /// "Edit mesh" from the Game Engine: opens the object in Modeling.
    pub fn open_in_modeling(&mut self, id: crate::game_engine::logic::EntityId) {
        self.enable(Workspace::Modeling);
        if let Some(ms) = self.modeling.as_mut() {
            ms.load_entity(&mut self.game, id);
        }
    }

    /// Opens a script file in the Code Editor (turning it on if needed).
    pub fn open_script(&mut self, path: PathBuf) {
        self.enable(Workspace::CodeEditor);
        if let Some(ed) = self.editor.as_mut() {
            ed.open_file(path);
        }
    }

    // ------------------------------------------------------------
    //  Remembered choice (plain text file, like the editor settings)
    // ------------------------------------------------------------

    fn load_prefs(&mut self) {
        let Ok(text) = fs::read_to_string(PREFS_FILE) else { return };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "enabled" => {
                    let mut pick = [false; 5];
                    for key in v.split(',') {
                        if let Some(ws) = Workspace::from_key(key.trim()) {
                            pick[ws.idx()] = true;
                        }
                    }
                    if pick.iter().any(|&b| b) {
                        self.launcher_pick = pick;
                    }
                }
                "skip_launcher" => self.skip_launcher = v.trim() == "1",
                _ => {}
            }
        }
    }

    /// Remembers the current set and the "skip start screen" option.
    pub fn persist(&mut self) {
        if self.enabled.iter().any(|&b| b) {
            self.launcher_pick = self.enabled;
        }
        let keys: Vec<&str> =
            Workspace::ALL.into_iter().filter(|w| self.launcher_pick[w.idx()]).map(|w| w.key()).collect();
        let s = format!("enabled={}\nskip_launcher={}\n", keys.join(","), if self.skip_launcher { "1" } else { "0" });
        let _ = fs::write(PREFS_FILE, s);
    }
}