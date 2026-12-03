//! Game Engine: menu bar, status bar, file dialogs and the help window.

use std::path::PathBuf;
use std::time::Duration;

use egui::{Align, Align2, Color32, Key, Modifiers, RichText};

use super::panels::create_menu;
use crate::game_engine::logic::gui::{Cam2D, GameDialog, Pending, SCENE_EXT};
use crate::game_engine::logic::{Component, GameState, OrbitCam, PlayMode, Shading};
use crate::game_engine::render::Link;

const IMAGE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "bmp", "tga"];

// =====================================================================
//  Keyboard shortcuts
// =====================================================================

pub fn shortcuts(ctx: &egui::Context, gs: &mut GameState) {
    if ctx.wants_keyboard_input() || gs.gui.dlg != GameDialog::None {
        return;
    }
    let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
    if k(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
        gs.open_save_as();
    } else if k(Modifiers::COMMAND, Key::S) {
        gs.quick_save();
    } else if k(Modifiers::COMMAND, Key::O) {
        open_scene_dialog(gs);
    } else if k(Modifiers::COMMAND, Key::N) {
        let m = gs.mode2d;
        gs.request_new(m);
    } else if k(Modifiers::NONE, Key::F1) {
        gs.gui.dlg = GameDialog::Help;
    }
}

fn open_scene_dialog(gs: &mut GameState) {
    gs.gui.browser.start(&[SCENE_EXT], "");
    gs.gui.dlg = GameDialog::OpenScene;
}

// =====================================================================
//  Menu bar
// =====================================================================

fn item(ui: &mut egui::Ui, text: &str, shortcut: &str, enabled: bool) -> bool {
    let mut b = egui::Button::new(text);
    if !shortcut.is_empty() {
        b = b.shortcut_text(shortcut);
    }
    let r = ui.add_enabled(enabled, b);
    if r.clicked() {
        ui.close_menu();
        true
    } else {
        false
    }
}

fn check(on: bool, label: &str) -> String {
    format!("{}  {label}", if on { "✔" } else { "    " })
}

pub fn menu_bar(ctx: &egui::Context, gs: &mut GameState) {
    egui::TopBottomPanel::top("game_menu").show(ctx, |ui| {
        egui::menu::bar(ui, |ui| {
            let editing = gs.mode == PlayMode::Edit;
            let has_sel = gs.selected.is_some();

            ui.menu_button("File", |ui| {
                if item(ui, "New 3D scene", "", editing) {
                    gs.request_new(false);
                }
                if item(ui, "New 2D scene", "", editing) {
                    gs.request_new(true);
                }
                ui.separator();
                if item(ui, "Open scene…", "Ctrl+O", editing) {
                    open_scene_dialog(gs);
                }
                ui.menu_button("Open recent", |ui| {
                    if gs.gui.recent.is_empty() {
                        ui.weak("Nothing yet");
                    }
                    let recent = gs.gui.recent.clone();
                    for p in recent {
                        let label = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if ui.add_enabled(editing, egui::Button::new(label)).on_hover_text(p.display().to_string()).clicked() {
                            gs.request_open(p);
                            ui.close_menu();
                        }
                    }
                });
                ui.separator();
                if item(ui, "Save", "Ctrl+S", editing) {
                    gs.quick_save();
                }
                if item(ui, "Save as…", "Ctrl+Shift+S", editing) {
                    gs.open_save_as();
                }
                ui.separator();
                if item(ui, "Import image as texture…", "", true) {
                    gs.gui.request_import = true;
                }
            });

            ui.menu_button("Edit", |ui| {
                if item(ui, "Undo", "Ctrl+Z", editing && !gs.undo.is_empty()) {
                    gs.undo();
                }
                if item(ui, "Redo", "Ctrl+Y", editing && !gs.redo.is_empty()) {
                    gs.redo();
                }
                ui.separator();
                if item(ui, "Duplicate", "Ctrl+D", editing && has_sel) {
                    if let Some(id) = gs.selected {
                        gs.duplicate(id);
                    }
                }
                if item(ui, "Delete", "Del", editing && has_sel) {
                    if let Some(id) = gs.selected {
                        gs.delete(id);
                    }
                }
                if item(ui, "Deselect", "", has_sel) {
                    gs.selected = None;
                }
                ui.separator();
                if item(ui, "Focus on selected", "F", has_sel) {
                    if let Some(id) = gs.selected {
                        gs.focus(id);
                    }
                }
                if item(ui, &check(gs.snap, "Snap to grid"), "", true) {
                    gs.snap = !gs.snap;
                }
            });

            ui.menu_button("GameObject", |ui| {
                create_menu(ui, gs, None);
                if has_sel {
                    ui.separator();
                    ui.menu_button("Add as child of selected", |ui| {
                        let sel = gs.selected;
                        create_menu(ui, gs, sel);
                    });
                }
            });

            ui.menu_button("View", |ui| {
                ui.label(RichText::new("Panels").weak());
                ui.checkbox(&mut gs.gui.show_hierarchy, "Hierarchy");
                ui.checkbox(&mut gs.gui.show_inspector, "Inspector");
                ui.checkbox(&mut gs.gui.show_bottom, "Project / Console");
                ui.separator();
                ui.label(RichText::new("Scene type").weak());
                ui.selectable_value(&mut gs.mode2d, false, "3D scene");
                ui.selectable_value(&mut gs.mode2d, true, "2D scene (sprites & tilemaps)");
                ui.separator();
                ui.checkbox(&mut gs.show_grid, "Grid");
                if gs.mode2d {
                    ui.checkbox(&mut gs.gui.show_names, "Object names");
                } else {
                    ui.menu_button("Shading", |ui| {
                        for s in Shading::ALL {
                            if ui.selectable_label(gs.shading == s, s.label()).clicked() {
                                gs.shading = s;
                                ui.close_menu();
                            }
                        }
                    });
                }
                ui.separator();
                if item(ui, "Reset view", "", true) {
                    gs.cam = OrbitCam::new();
                    gs.gui.cam2d = Cam2D::new();
                }
            });

            ui.menu_button("Play", |ui| match gs.mode {
                PlayMode::Edit => {
                    if item(ui, "▶ Play", "Ctrl+P", true) {
                        gs.play();
                    }
                }
                PlayMode::Playing => {
                    if item(ui, "⏸ Pause", "", true) {
                        gs.pause();
                    }
                    if item(ui, "■ Stop", "Ctrl+P", true) {
                        gs.stop();
                    }
                }
                PlayMode::Paused => {
                    if item(ui, "▶ Resume", "", true) {
                        gs.resume();
                    }
                    if item(ui, "■ Stop", "Ctrl+P", true) {
                        gs.stop();
                    }
                }
            });

            ui.menu_button("Help", |ui| {
                if item(ui, "Shortcuts & tips", "F1", true) {
                    gs.gui.dlg = GameDialog::Help;
                }
            });

            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let dirty = if gs.is_dirty() { " ●" } else { "" };
                ui.weak(format!("{}{dirty}", gs.scene_name()));
            });
        });
    });
}

// =====================================================================
//  Status bar
// =====================================================================

pub fn status_bar(ctx: &egui::Context, gs: &mut GameState, link: &Link) {
    let now = ctx.input(|i| i.time);
    if let Some(m) = gs.gui.pending_toast.take() {
        gs.gui.toast = Some((m, now + 4.0));
        ctx.request_repaint_after(Duration::from_millis(4100));
    }
    let toast = match &gs.gui.toast {
        Some((m, t)) if *t > now => Some(m.clone()),
        _ => None,
    };
    if toast.is_none() {
        gs.gui.toast = None;
    }

    egui::TopBottomPanel::bottom("game_status").exact_height(24.0).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            match toast {
                Some(m) => ui.label(RichText::new(m).color(Color32::from_rgb(120, 190, 255))),
                None => ui.weak("Q W E R tools · Ctrl+P play · Ctrl+S save · F1 help"),
            };
            ui.separator();
            ui.label(if gs.mode2d { "2D scene" } else { "3D scene" });
            ui.separator();
            ui.label(format!("{} objects", gs.scene.entities.len()));
            if let Some(sel) = gs.selected.and_then(|id| gs.scene.get(id)) {
                ui.separator();
                ui.label(format!("Selected: {}", sel.name));
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.weak(format!("{:.0} FPS", gs.fps));
                if !gs.mode2d {
                    ui.weak(format!("{} tris · {} draws", link.tris, link.draw_calls));
                }
                if gs.is_dirty() {
                    ui.colored_label(Color32::from_rgb(235, 190, 80), "unsaved changes");
                }
            });
        });
    });
}

// =====================================================================
//  Dialogs
// =====================================================================

fn centered(title: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0])
}

pub fn dialogs(ctx: &egui::Context, gs: &mut GameState) {
    if gs.gui.request_import {
        gs.gui.request_import = false;
        gs.gui.browser.start(&IMAGE_EXTS, "");
        gs.gui.dlg = GameDialog::ImportImage;
    }
    match gs.gui.dlg.clone() {
        GameDialog::None => {}
        GameDialog::Help => dlg_help(ctx, gs),
        GameDialog::Unsaved(p) => dlg_unsaved(ctx, gs, p),
        GameDialog::OpenScene => dlg_files(ctx, gs, 0),
        GameDialog::SaveAs => dlg_files(ctx, gs, 1),
        GameDialog::ImportImage => dlg_files(ctx, gs, 2),
    }
}

fn dlg_unsaved(ctx: &egui::Context, gs: &mut GameState, pending: Pending) {
    let name = gs.scene_name();
    let has_path = gs.scene_path.is_some();
    let mut save = false;
    let mut discard = false;
    let mut cancel = false;
    centered("Unsaved changes").show(ctx, |ui| {
        ui.label(format!("“{name}” has changes that are not saved."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if has_path {
                if ui.button(RichText::new("Save").strong()).clicked() {
                    save = true;
                }
            } else if ui.button(RichText::new("Save as…").strong()).clicked() {
                save = true;
            }
            if ui.button("Don't save").clicked() {
                discard = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if save {
        if has_path {
            if let Some(p) = gs.scene_path.clone() {
                gs.save_and_report(p);
            }
            gs.gui.dlg = GameDialog::None;
            if !gs.is_dirty() {
                gs.do_pending(pending);
            }
        } else {
            gs.open_save_as();
        }
    } else if discard {
        gs.gui.dlg = GameDialog::None;
        gs.do_pending(pending);
    } else if cancel {
        gs.gui.dlg = GameDialog::None;
    }
}

/// mode: 0 = open scene, 1 = save scene, 2 = import image
fn dlg_files(ctx: &egui::Context, gs: &mut GameState, mode: u8) {
    let save = mode == 1;
    let title = match mode {
        0 => "Open scene",
        1 => "Save scene",
        _ => "Import image",
    };
    let mut action: Option<PathBuf> = None;
    let mut cancel = false;
    let mut nav: Option<PathBuf> = None;
    let mut up = false;
    let mut sel_file: Option<String> = None;

    egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .default_width(540.0)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            let b = &mut gs.gui.browser;
            if !b.drives.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Drives:");
                    for d in b.drives.iter() {
                        if ui.small_button(d.as_str()).clicked() {
                            nav = Some(PathBuf::from(d));
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui.button("⬆ Up").clicked() {
                    up = true;
                }
                let r = ui.add(egui::TextEdit::singleline(&mut b.dir_text).desired_width(ui.available_width()));
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let p = PathBuf::from(b.dir_text.trim());
                    if p.is_dir() {
                        nav = Some(p);
                    } else {
                        b.error = Some("That folder does not exist".into());
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                if let Some(e) = &b.error {
                    ui.colored_label(Color32::LIGHT_RED, e.as_str());
                }
                if b.entries.is_empty() && b.error.is_none() {
                    ui.weak("No folders or matching files here");
                }
                for (name, is_dir) in b.entries.iter() {
                    let selected = !*is_dir && *name == b.file_name;
                    let label = if *is_dir { format!("📁 {name}") } else { format!("📄 {name}") };
                    let r = ui.selectable_label(selected, label);
                    if r.clicked() {
                        if *is_dir {
                            nav = Some(b.dir.join(name));
                        } else {
                            sel_file = Some(name.clone());
                        }
                    }
                    if r.double_clicked() && !*is_dir && !save {
                        action = Some(b.dir.join(name));
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("File name");
                ui.add(egui::TextEdit::singleline(&mut b.file_name).desired_width(260.0));
                let ok = !b.file_name.trim().is_empty();
                let label = match mode {
                    0 => "📂 Open",
                    1 => "💾 Save",
                    _ => "⬇ Import",
                };
                if ui.add_enabled(ok, egui::Button::new(label)).clicked() {
                    action = Some(b.dir.join(b.file_name.trim()));
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
            if save {
                let p = b.dir.join(b.file_name.trim());
                if !b.file_name.trim().is_empty() && p.exists() {
                    ui.colored_label(Color32::YELLOW, "A file with this name exists and will be replaced.");
                }
                ui.weak("Textures used by the scene are saved next to it in a “…_assets” folder.");
            }
        });

    if let Some(f) = sel_file {
        gs.gui.browser.file_name = f;
    }
    if up {
        gs.gui.browser.up();
    }
    if let Some(p) = nav {
        gs.gui.browser.go(p);
    }
    if cancel {
        gs.gui.dlg = GameDialog::None;
    } else if let Some(p) = action {
        match mode {
            0 => {
                gs.gui.dlg = GameDialog::None;
                gs.request_open(p);
            }
            1 => {
                gs.gui.dlg = GameDialog::None;
                gs.save_and_report(p);
            }
            _ => match gs.import_texture(&p) {
                Ok(id) => {
                    gs.gui.dlg = GameDialog::None;
                    gs.gui.say("Image imported");
                    // give it to the selected sprite / tilemap that has no image yet
                    if let Some(sel) = gs.selected {
                        if let Some(e) = gs.scene.get_mut(sel) {
                            for c in e.components.iter_mut() {
                                match c {
                                    Component::Sprite { tex, .. } | Component::Tilemap { tex, .. } if *tex == 0 => {
                                        *tex = id;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                Err(e) => gs.gui.browser.error = Some(e),
            },
        }
    }
}

fn dlg_help(ctx: &egui::Context, gs: &mut GameState) {
    let mut close = false;
    centered("Shortcuts & tips").show(ctx, |ui| {
        egui::Grid::new("game_help_grid").num_columns(2).spacing([20.0, 4.0]).show(ui, |ui| {
            for (k, d) in [
                ("Ctrl+N / Ctrl+O", "New scene / open scene"),
                ("Ctrl+S / Ctrl+Shift+S", "Save / save as"),
                ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
                ("Ctrl+D", "Duplicate selected object"),
                ("Delete", "Delete selected object"),
                ("Q W E R", "Select / Move / Rotate / Scale tool"),
                ("F", "Focus the view on the selected object"),
                ("Ctrl+P", "Play / stop"),
                ("Mouse wheel", "Zoom"),
                ("Middle or right mouse drag", "Pan (2D) / orbit (3D)"),
                ("Shift while dragging (2D)", "Keep to one axis / snap rotation"),
                ("F1", "This window"),
            ] {
                ui.label(RichText::new(k).strong());
                ui.label(d);
                ui.end_row();
            }
        });
        ui.separator();
        ui.label("2D games:");
        ui.label("• GameObject → 2D → Sprite adds an image object. Use Import image in the Inspector.");
        ui.label("• Sprite sheets: set Columns and Rows, then Animation FPS to play frames.");
        ui.label("• GameObject → 2D → Tilemap makes a tile grid. Pick a tile and paint in the viewport.");
        ui.label("• Layers decide what is in front. Higher layer = in front.");
        ui.separator();
        ui.label("Scenes are saved as .lescene files. Their images go into a “…_assets” folder.");
        ui.separator();
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if close {
        gs.gui.dlg = GameDialog::None;
    }
}
