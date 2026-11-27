// Copyright (c) 2026 Seyed Daniel Seyed Saadat.
// Licensed under the LoadEngine Community Source-Available License (LCSAL) v1.0.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use winit::window::Window;

use crate::editor::EditorState;
use crate::game::{GameState, PlayMode};
use crate::image_editor::ImageEditorState;
use crate::modeling::ModelState;
use crate::render::{Link, SceneRenderer};
use crate::ui;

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

const PREFS_FILE: &str = "loadengine_workspaces.cfg";

/// Whatever is shared between workspaces lives in `game` (scene, mesh library, texture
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
    pub audio: Option<crate::audio::state::AudioState>,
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
                    self.audio = Some(crate::audio::state::AudioState::default());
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
    pub fn open_in_modeling(&mut self, id: crate::game::EntityId) {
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

/// Same pixels as last time? Compares the tessellated meshes byte by byte.
fn prims_equal(a: &[egui::ClippedPrimitive], b: &[egui::ClippedPrimitive]) -> bool {
    use egui::epaint::{Primitive, Vertex};
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.clip_rect == y.clip_rect
                && match (&x.primitive, &y.primitive) {
                    (Primitive::Mesh(m), Primitive::Mesh(n)) => {
                        m.texture_id == n.texture_id
                            && m.indices == n.indices
                            && bytemuck::cast_slice::<Vertex, u8>(&m.vertices)
                                == bytemuck::cast_slice::<Vertex, u8>(&n.vertices)
                    }
                    _ => false,
                }
        })
}

/// Integrated GPU unless the Game Engine is part of the saved choice (or LOADENGINE_GPU=high|low).
fn adapter_power_preference() -> wgpu::PowerPreference {
    if let Ok(v) = std::env::var("LOADENGINE_GPU") {
        match v.to_ascii_lowercase().as_str() {
            "high" => return wgpu::PowerPreference::HighPerformance,
            "low" => return wgpu::PowerPreference::LowPower,
            _ => {}
        }
    }
    if let Ok(text) = fs::read_to_string(PREFS_FILE) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == "enabled" {
                    return if v.split(',').any(|s| s.trim() == Workspace::GameEngine.key()) {
                        wgpu::PowerPreference::HighPerformance
                    } else {
                        wgpu::PowerPreference::LowPower
                    };
                }
            }
        }
    }
    wgpu::PowerPreference::HighPerformance
}

/// وضعیت رندر (wgpu + egui) و داده‌های برنامه
pub struct State {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    #[allow(dead_code)]
    size: winit::dpi::PhysicalSize<u32>,
    window: Arc<Window>,

    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    /// Exists only while the Game Engine workspace is on.
    scene: Option<SceneRenderer>,
    repaint_delay: Duration,
    /// Tessellated output of the last frame that reached the GPU.
    last_prims: Vec<egui::ClippedPrimitive>,
    /// Draw the next frame even if it looks identical (resize, lost surface).
    force_redraw: bool,

    pub app: AppState,
}

impl State {
    pub async fn new(window: Arc<Window>) -> Self {
        let size = window.inner_size();

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: if cfg!(windows) {
                wgpu::Backends::DX12
            } else {
                wgpu::Backends::PRIMARY
            },
            // Validation / debug layers cost CPU and GPU time; opt in with LOADENGINE_GPU_DEBUG=1.
            flags: if std::env::var_os("LOADENGINE_GPU_DEBUG").is_some() {
                wgpu::InstanceFlags::from_build_config()
            } else {
                wgpu::InstanceFlags::empty()
            },
            ..Default::default()
        });
        let surface = instance.create_surface(Arc::clone(&window)).unwrap();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: adapter_power_preference(),
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .unwrap();

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: None,
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
            .await
            .unwrap();

        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(surface_caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: if surface_caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::Opaque)
            {
                wgpu::CompositeAlphaMode::Opaque
            } else {
                surface_caps.alpha_modes[0]
            },
            desired_maximum_frame_latency: 1,
            view_formats: vec![],
        };
        surface.configure(&device, &config);

        let egui_ctx = egui::Context::default();
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            None,
            None,
        );
        let egui_renderer = egui_wgpu::Renderer::new(&device, surface_format, None, 1);

        let app = AppState::new();

        Self {
            surface,
            device,
            queue,
            config,
            size,
            window,
            egui_ctx,
            egui_state,
            egui_renderer,
            scene: None,
            repaint_delay: Duration::ZERO,
            last_prims: Vec::new(),
            force_redraw: true,
            app,
        }
    }

    pub fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            self.size = new_size;
            self.config.width = new_size.width;
            self.config.height = new_size.height;
            self.surface.configure(&self.device, &self.config);
            self.force_redraw = true;
        }
    }

    pub fn reconfigure(&mut self) {
        self.surface.configure(&self.device, &self.config);
        self.force_redraw = true;
    }

    /// Creates the 3D renderer when the Game Engine is on and frees all of its GPU
    /// memory (targets, pipelines, mesh and texture buffers) when it is turned off.
    fn sync_gpu(&mut self) {
        let want = self.app.screen == crate::state::Screen::Workspaces
            && self.app.is_enabled(Workspace::GameEngine);
        if want && self.scene.is_none() {
            let scene = SceneRenderer::new(&self.device, &self.queue);
            self.app.link.tex = self.egui_renderer.register_native_texture(
                &self.device,
                scene.color_view(),
                wgpu::FilterMode::Linear,
            );
            self.app.link.gpu_ready = true;
            self.scene = Some(scene);
        } else if !want && self.scene.is_some() {
            self.egui_renderer.free_texture(&self.app.link.tex);
            self.scene = None;
            let settings = self.app.link.settings;
            self.app.link = Link::new();
            self.app.link.settings = settings;
            self.device.poll(wgpu::Maintain::Poll);
        }
    }

    pub fn handle_event(&mut self, event: &winit::event::WindowEvent) -> bool {
        self.egui_state.on_window_event(&self.window, event).repaint
    }

    pub fn repaint_delay(&self) -> Duration {
        self.repaint_delay
    }

    pub fn render(&mut self) -> Result<(), wgpu::SurfaceError> {
        if self.window.is_minimized() == Some(true) {
            return Ok(());
        }

        let raw_input = self.egui_state.take_egui_input(&self.window);
        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            ui::draw(ctx, &mut self.app);
        });
        self.sync_gpu();
        self.repaint_delay = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);

        let clipped_primitives = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Encoder"),
            });

        // 3D scene (it skips itself when nothing in it changed).
        let mut scene_redrawn = false;
        if self.app.link.req.valid {
            self.app.link.req.valid = false;
            if let Some(scene) = self.scene.as_mut() {
                let res = scene.render(
                    &self.device,
                    &self.queue,
                    &mut encoder,
                    &self.app.link.req,
                    &self.app.game.meshes,
                    &self.app.game.textures,
                );
                if res.resized {
                    self.egui_renderer.update_egui_texture_from_wgpu_texture(
                        &self.device,
                        scene.color_view(),
                        wgpu::FilterMode::Linear,
                        self.app.link.tex,
                    );
                }
                scene_redrawn = true;
                self.app.link.tris = res.tris;
                self.app.link.draw_calls = res.draw_calls;
            }
        }

        // Nothing changed since the last frame that reached the screen: no upload, no draw,
        // no present. Moving the mouse over static content then costs the GPU nothing.
        let textures_changed =
            !full_output.textures_delta.set.is_empty() || !full_output.textures_delta.free.is_empty();
        if !scene_redrawn
            && !textures_changed
            && !self.force_redraw
            && prims_equal(&clipped_primitives, &self.last_prims)
        {
            self.egui_state
                .handle_platform_output(&self.window, full_output.platform_output);
            return Ok(());
        }

        for (id, delta) in &full_output.textures_delta.set {
            self.egui_renderer
                .update_texture(&self.device, &self.queue, *id, delta);
        }
        for id in &full_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        self.egui_renderer.update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            &clipped_primitives,
            &screen_descriptor,
        );

        let output = match self.surface.get_current_texture() {
            Ok(o) => o,
            Err(e) => {
                self.force_redraw = true;
                return Err(e);
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.12,
                            g: 0.12,
                            b: 0.14,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });

            self.egui_renderer
                .render(&mut render_pass, &clipped_primitives, &screen_descriptor);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        self.last_prims = clipped_primitives;
        self.force_redraw = false;
        self.egui_state
            .handle_platform_output(&self.window, full_output.platform_output);

        Ok(())
    }
}