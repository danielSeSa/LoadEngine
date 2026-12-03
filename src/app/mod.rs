//! App shell: the window-level screens that connect all workspaces
//! (`state` = what is on, `window` = wgpu/egui window and frame loop, start screen, workspace bar,
//! "unsaved changes" dialog, per-frame routing).

pub mod state;
pub mod window;

mod close_dialog;
mod launcher;
mod top_bar;

use egui::{Id, TextureHandle};

use state::{AppState, Screen, Workspace};

/// Draws one frame: start screen, or the workspace bar plus the active workspace.
pub fn draw(ctx: &egui::Context, app: &mut AppState) {
    // Display textures of image documents that belonged to a workspace we turned off.
    for id in app.freed_image_docs.drain(..) {
        ctx.data_mut(|d| d.remove::<TextureHandle>(Id::new(("img_tex", id))));
    }

    if app.screen == Screen::Launcher {
        launcher::draw(ctx, app);
        return;
    }

    top_bar::top_bar(ctx, app);
    close_dialog::close_dialog(ctx, app);

    // The last workspace was turned off: show the start screen on the next frame.
    if app.screen == Screen::Launcher {
        ctx.request_repaint();
        return;
    }

    match app.active_workspace {
        // The renderer is created right after this frame; show a short placeholder.
        Workspace::GameEngine if !app.link.gpu_ready => {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label("Starting 3D renderer…");
                });
            });
            ctx.request_repaint();
        }
        Workspace::GameEngine => crate::game_engine::ui::draw(ctx, app),
        Workspace::Modeling => crate::modeling::ui::draw(ctx, app),
        Workspace::CodeEditor => crate::code_editor::ui::code_editor(ctx, app),
        Workspace::ImageEditor => crate::image_editor::ui::draw(ctx, app),
        Workspace::Audio => {
            if let Some(audio_state) = app.audio.as_mut() {
                crate::audio_studio::ui::audio_workspace(ctx, &mut app.active_workspace, audio_state);
            }
        },
    }
}