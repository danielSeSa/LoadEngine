//! Workspace bar: switch, turn on and turn off workspaces. Only turned-on workspaces appear.

use super::state::{AppState, Workspace};

pub(super) fn top_bar(ctx: &egui::Context, app: &mut AppState) {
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
