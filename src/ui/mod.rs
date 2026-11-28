// ui folder

pub mod editor;
pub mod game_engine;
pub mod game_menu;
pub mod image_editor;
pub mod inspector2d;
pub mod launcher;
pub mod modeling;
pub mod viewport;
pub mod viewport2d;

use egui::{Id, TextureHandle};

use crate::state::{AppState, Screen, Workspace};

pub fn draw(ctx: &egui::Context, app: &mut AppState) {
    // Display textures of image documents that belonged to a workspace we turned off.
    for id in app.freed_image_docs.drain(..) {
        ctx.data_mut(|d| d.remove::<TextureHandle>(Id::new(("img_tex", id))));
    }

    if app.screen == Screen::Launcher {
        launcher::draw(ctx, app);
        return;
    }

    top_bar(ctx, app);
    close_dialog(ctx, app);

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
        Workspace::GameEngine => game_engine::draw(ctx, app),
        Workspace::Modeling => modeling::draw(ctx, app),
        Workspace::CodeEditor => editor::code_editor(ctx, app),
        Workspace::ImageEditor => image_editor::draw(ctx, app),
        Workspace::Audio => {
            if let Some(audio_state) = app.audio.as_mut() {
                crate::audio::audio_workspace(ctx, &mut app.active_workspace, audio_state);
            }
        },
    }
}

// =====================================================================
//  Top bar: only turned-on workspaces appear here
// =====================================================================

fn top_bar(ctx: &egui::Context, app: &mut AppState) {
    let enabled = app.enabled_list();
    let off: Vec<Workspace> = Workspace::ALL.into_iter().filter(|w| !app.is_enabled(*w)).collect();
    let active = app.active_workspace;
    let mut skip = app.skip_launcher;

    let mut switch_to: Option<Workspace> = None;
    let mut turn_off: Option<Workspace> = None;
    let mut turn_on: Option<Workspace> = None;

    egui::TopBottomPanel::top("workspace_bar").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.heading("LoadEngine");
            ui.separator();
            for ws in &enabled {
                if ui.selectable_label(active == *ws, ws.label()).clicked() {
                    switch_to = Some(*ws);
                }
                if ui
                    .small_button("✕")
                    .on_hover_text(format!("Turn off {} and free its memory", ws.title()))
                    .clicked()
                {
                    turn_off = Some(*ws);
                }
                ui.add_space(8.0);
            }
            if !off.is_empty() {
                ui.menu_button("➕", |ui| {
                    ui.label(weak_label("Turn on a workspace"));
                    for ws in &off {
                        if ui.button(ws.label()).on_hover_text(ws.description()).clicked() {
                            turn_on = Some(*ws);
                            ui.close_menu();
                        }
                    }
                })
                .response
                .on_hover_text("Turn on another workspace");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.checkbox(&mut skip, "Skip start screen")
                    .on_hover_text("Start directly with the current set of workspaces");
            });
        });
    });

    if let Some(ws) = switch_to {
        app.active_workspace = ws;
    }
    if let Some(ws) = turn_on {
        app.enable(ws);
    }
    if let Some(ws) = turn_off {
        app.request_disable(ws);
        ctx.request_repaint();
    }
    if skip != app.skip_launcher {
        app.skip_launcher = skip;
        app.persist();
    }
}

fn weak_label(s: &str) -> egui::RichText {
    egui::RichText::new(s).weak()
}

// =====================================================================
//  "Unsaved changes" question before a workspace is turned off
// =====================================================================

fn close_dialog(ctx: &egui::Context, app: &mut AppState) {
    let Some(ws) = app.pending_close else { return };
    let names = app.unsaved(ws);
    if names.is_empty() {
        app.disable_now(ws);
        return;
    }

    enum Choice {
        None,
        Save,
        Discard,
        Cancel,
    }
    let mut choice = Choice::None;

    egui::Window::new(format!("Turn off {}?", ws.title()))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label("These have unsaved changes:");
            for n in names.iter().take(8) {
                ui.label(format!("  • {n}"));
            }
            if names.len() > 8 {
                ui.label(format!("  … and {} more", names.len() - 8));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ws == Workspace::CodeEditor && ui.button("💾 Save all & turn off").clicked() {
                    choice = Choice::Save;
                }
                if ui.button("Discard & turn off").clicked() {
                    choice = Choice::Discard;
                }
                if ui.button("Cancel").clicked() {
                    choice = Choice::Cancel;
                }
            });
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        choice = Choice::Cancel;
    }

    match choice {
        Choice::None => {}
        Choice::Save => {
            if let Some(ed) = app.editor.as_mut() {
                ed.save_all();
            }
            if app.unsaved(ws).is_empty() {
                app.disable_now(ws);
            } else {
                // Saving failed for some file: keep the workspace on, the error is in the console.
                app.pending_close = None;
            }
        }
        Choice::Discard => app.disable_now(ws),
        Choice::Cancel => app.pending_close = None,
    }
    ctx.request_repaint();
}