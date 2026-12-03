//! "Unsaved changes" question shown before a workspace is turned off.

use super::state::{AppState, Workspace};

pub(super) fn close_dialog(ctx: &egui::Context, app: &mut AppState) {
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
