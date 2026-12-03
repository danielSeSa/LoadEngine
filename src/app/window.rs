// Copyright (c) 2026 Seyed Daniel Seyed Saadat.
// Licensed under the LoadEngine Community Source-Available License (LCSAL) v1.0.

//! The native window side of the app: wgpu surface and device, egui integration, the frame loop
//! (`State::render`) and repaint scheduling. It owns the `AppState` and draws it every frame.

use std::fs;
use std::sync::Arc;
use std::time::Duration;
use winit::window::Window;

use crate::game_engine::render::{Link, SceneRenderer};

use super::state::{AppState, Screen, Workspace, PREFS_FILE};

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
        let want = self.app.screen == Screen::Workspaces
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
            super::draw(ctx, &mut self.app);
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
