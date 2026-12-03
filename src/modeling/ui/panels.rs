//! Docked panels of the Modeling workspace (Blender style):
//! tool shelf (left), viewport header, properties editor with tabs (right), status bar.

use egui::{Align, DragValue, Layout, RichText};

use crate::game_engine::logic::{EntityId, GameState};
use crate::modeling::logic::{ModalKind, ModelState, SelMode};

use super::actions::{Act, MPrefs};
use super::icons::{self, Icon};
use super::{hint_text, set_view, AXIS_COL};

// =====================================================================
//  Tool shelf (left, icons only)
// =====================================================================

pub fn shelf(ctx: &egui::Context, ms: &ModelState, prefs: &mut MPrefs, todo: &mut Vec<Act>) {
    let sel = !ms.mesh.sel_v.is_empty();
    let running = ms.modal.as_ref().map(|m| m.kind);
    egui::SidePanel::left("model_shelf").exact_width(44.0).resizable(false).show(ctx, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(2.0);
            for (icon, kind, tip) in [
                (Icon::Move, ModalKind::Grab, "Move  (G)"),
                (Icon::Rotate, ModalKind::Rotate, "Rotate  (R)"),
                (Icon::Scale, ModalKind::Scale, "Scale  (S)"),
            ] {
                if icons::button(ui, icon, prefs.tool == Some(kind), sel, 34.0, tip).clicked() {
                    prefs.tool = if prefs.tool == Some(kind) { None } else { Some(kind) };
                }
            }
            ui.separator();
            if icons::button(ui, Icon::Extrude, false, sel, 34.0, "Extrude  (E)").clicked() {
                todo.push(Act::Extrude);
            }
            if icons::button(ui, Icon::Inset, running == Some(ModalKind::Inset), sel, 34.0, "Inset  (I)").clicked() {
                todo.push(Act::Inset);
            }
            if icons::button(ui, Icon::LoopCut, false, true, 34.0, "Loop cut  (Ctrl+R)").clicked() {
                todo.push(Act::LoopCut);
            }
            ui.separator();
            let r = icons::button(ui, Icon::Cube, prefs.add_menu.is_some(), true, 34.0, "Add  (Shift+A)");
            if r.clicked() {
                prefs.add_menu = Some(r.rect.right_top());
            }
        });
    });
}

// =====================================================================
//  Header (docked above the viewport)
// =====================================================================

/// Returns true when the user wants to go back to the Game Engine.
pub fn header(ctx: &egui::Context, ms: &mut ModelState, prefs: &mut MPrefs) -> bool {
    let mut leave = false;
    egui::TopBottomPanel::top("model_header").exact_height(34.0).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            if ui.button("◀ Game Engine").on_hover_text("Back to the scene  (Tab)").clicked() {
                leave = true;
            }
            let label = if ms.target.is_some() {
                format!("Edit Mode · {}", ms.target_name)
            } else {
                "Edit Mode · scratch mesh".to_string()
            };
            ui.label(RichText::new(label).strong().color(egui::Color32::from_rgb(255, 190, 80)));
            ui.separator();

            for (m, icon, tip) in [
                (SelMode::Vertex, Icon::Vertex, "Vertex select  (1)"),
                (SelMode::Edge, Icon::Edge, "Edge select  (2)"),
                (SelMode::Face, Icon::Face, "Face select  (3)"),
            ] {
                if icons::button(ui, icon, ms.mode == m, true, 28.0, tip).clicked() {
                    ms.set_mode(m);
                }
            }
            ui.separator();
            if icons::button(ui, Icon::Proportional, ms.proportional, true, 28.0, "Proportional editing  (O)").clicked() {
                ms.proportional = !ms.proportional;
            }
            if icons::button(ui, Icon::Snap, ms.snap, true, 28.0, "Snap  (or hold Ctrl)").clicked() {
                ms.snap = !ms.snap;
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.menu_button("Overlays", |ui| {
                    ui.checkbox(&mut ms.grid, "Grid");
                    ui.checkbox(&mut ms.show_edges, "Edges");
                    ui.checkbox(&mut ms.normals, "Face normals");
                    ui.checkbox(&mut ms.cull, "Backface culling");
                    ui.checkbox(&mut ms.show_context, "Other scene objects");
                    ui.separator();
                    ui.checkbox(&mut ms.smooth_shade, "Smooth shading");
                    ui.checkbox(&mut ms.material, "Material color");
                    ui.separator();
                    ui.checkbox(&mut prefs.stats, "Viewport info");
                    ui.checkbox(&mut prefs.hints, "Key hints (status bar)");
                });
                if ui.selectable_label(ms.xray, "X-Ray").on_hover_text("Alt+Z").clicked() {
                    ms.xray = !ms.xray;
                }
                if ui.selectable_label(ms.solid, "Solid").clicked() {
                    ms.solid = true;
                }
                if ui.selectable_label(!ms.solid, "Wire").clicked() {
                    ms.solid = false;
                    ms.show_edges = true;
                }
                ui.separator();
                if ui.button(if ms.ortho { "Ortho" } else { "Persp" }).on_hover_text("Toggle  (5)").clicked() {
                    ms.ortho = !ms.ortho;
                }
                ui.menu_button("View", |ui| {
                    for (n, axis, positive) in [
                        ("Front", 2, true),
                        ("Back", 2, false),
                        ("Right", 0, true),
                        ("Left", 0, false),
                        ("Top", 1, true),
                        ("Bottom", 1, false),
                    ] {
                        if ui.button(n).clicked() {
                            set_view(ms, axis, if positive { 1.0 } else { -1.0 });
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if ui.add(egui::Button::new("Frame selected").shortcut_text("Home")).clicked() {
                        ms.frame_selected();
                        ui.close_menu();
                    }
                    if ui.button("Frame all").clicked() {
                        ms.frame_all();
                        ui.close_menu();
                    }
                });
            });
        });
    });
    leave
}

// =====================================================================
//  Status bar (key hints on the left, statistics on the right)
// =====================================================================

pub fn status_bar(ctx: &egui::Context, ms: &ModelState, prefs: &MPrefs) {
    egui::TopBottomPanel::bottom("model_status").exact_height(24.0).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            if prefs.hints && ui.available_width() > 820.0 {
                ui.label(RichText::new(hint_text(ms)).size(12.0).weak());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let m = &ms.mesh;
                ui.label(format!(
                    "Verts {}/{}   Edges {}   Faces {}/{}   Tris {}",
                    m.sel_v.len(),
                    m.verts.len(),
                    m.edges.len(),
                    m.sel_f.len(),
                    m.faces.len(),
                    m.tri_count()
                ));
                if m.sel_v.len() == 2 {
                    let mut it = m.sel_v.iter();
                    if let (Some(&a), Some(&b)) = (it.next(), it.next()) {
                        let d = (m.verts[a as usize] - m.verts[b as usize]).length();
                        ui.separator();
                        ui.label(format!("Distance {d:.4}"));
                    }
                }
                if !ms.status.is_empty() {
                    ui.separator();
                    ui.label(RichText::new(&ms.status).color(egui::Color32::from_rgb(120, 190, 255)));
                }
            });
        });
    });
}

// =====================================================================
//  Properties editor (right, tabs)
// =====================================================================

const TABS: [&str; 5] = ["Item", "Tool", "Object", "Modifiers", "View"];

pub fn props(ctx: &egui::Context, ms: &mut ModelState, gs: &mut GameState, prefs: &mut MPrefs, todo: &mut Vec<Act>) {
    egui::SidePanel::right("model_props").default_width(280.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (i, n) in TABS.iter().enumerate() {
                if ui.selectable_label(prefs.tab == i, *n).clicked() {
                    prefs.tab = i;
                }
            }
        });
        ui.separator();
        let tab = prefs.tab;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match tab {
            0 => tab_item(ui, ms),
            1 => tab_tool(ui, ms, prefs, todo),
            2 => tab_object(ui, ms, gs),
            3 => tab_modifiers(ui, ms, todo),
            _ => tab_view(ui, ms),
        });
    });
}

fn tab_item(ui: &mut egui::Ui, ms: &mut ModelState) {
    ui.strong("Median");
    let m0 = ms.mesh.median();
    let mut m1 = m0;
    let mut start = false;
    ui.horizontal(|ui| {
        for (k, l) in ["X", "Y", "Z"].iter().enumerate() {
            ui.colored_label(AXIS_COL[k], *l);
            let r = ui.add(DragValue::new(&mut m1[k]).speed(0.01).max_decimals(3));
            if r.drag_started() || r.gained_focus() {
                start = true;
            }
        }
    });
    if ms.mesh.sel_v.is_empty() {
        ui.weak("Nothing selected");
    } else {
        if start {
            ms.push_undo();
        }
        if m1 != m0 {
            ms.translate_selection(m1 - m0);
        }
    }
    if let Some((lo, hi)) = ms.mesh.bounds() {
        let d = hi - lo;
        ui.weak(format!("Dimensions {:.2} × {:.2} × {:.2}", d.x, d.y, d.z));
    }
    ui.add_space(8.0);
    ui.separator();
    ui.strong("3D Cursor");
    ui.horizontal(|ui| {
        for (k, l) in ["X", "Y", "Z"].iter().enumerate() {
            ui.colored_label(AXIS_COL[k], *l);
            ui.add(DragValue::new(&mut ms.cursor[k]).speed(0.01).max_decimals(3));
        }
    });
    ui.weak("New shapes are added at the 3D cursor.");
}

fn tab_tool(ui: &mut egui::Ui, ms: &mut ModelState, prefs: &mut MPrefs, todo: &mut Vec<Act>) {
    egui::CollapsingHeader::new("Transform").default_open(true).show(ui, |ui| {
        ui.checkbox(&mut ms.proportional, "Proportional editing");
        if ms.proportional {
            ui.add(egui::Slider::new(&mut ms.prop_radius, 0.05..=20.0).text("Radius"));
        }
        ui.checkbox(&mut ms.snap, "Snap (or hold Ctrl)");
    });
    egui::CollapsingHeader::new("Add").default_open(true).show(ui, |ui| {
        ui.add(egui::Slider::new(&mut ms.add_size, 0.1..=10.0).text("Size"));
        ui.checkbox(&mut ms.grab_on_add, "Grab after add");
    });
    egui::CollapsingHeader::new("Operator settings").default_open(true).show(ui, |ui| {
        ui.weak("Set a value, then press Apply.");
        egui::Grid::new("tool_ops").num_columns(3).spacing([8.0, 6.0]).show(ui, |ui| {
            ui.label("Loop cut");
            ui.add(DragValue::new(&mut ms.cuts).clamp_range(1..=16).suffix(" cuts"));
            if ui.small_button("Apply").clicked() {
                todo.push(Act::LoopCut);
            }
            ui.end_row();

            ui.label("Solidify");
            ui.add(DragValue::new(&mut ms.solidify_t).speed(0.005).max_decimals(3));
            if ui.small_button("Apply").clicked() {
                todo.push(Act::Solidify);
            }
            ui.end_row();

            ui.label("To sphere");
            ui.add(DragValue::new(&mut ms.sphere_f).speed(0.01).clamp_range(0.0..=1.0));
            if ui.small_button("Apply").clicked() {
                todo.push(Act::ToSphere);
            }
            ui.end_row();

            ui.label("Merge distance");
            ui.add(DragValue::new(&mut ms.weld_eps).speed(0.0001).max_decimals(5));
            if ui.small_button("Apply").clicked() {
                todo.push(Act::MergeDistance);
            }
            ui.end_row();

            ui.label("Smooth");
            ui.horizontal(|ui| {
                ui.add(DragValue::new(&mut ms.smooth_iter).clamp_range(1..=10).suffix(" it"));
                ui.add(DragValue::new(&mut ms.smooth_amt).speed(0.01).clamp_range(0.0..=1.0));
            });
            if ui.small_button("Apply").clicked() {
                todo.push(Act::SmoothVerts);
            }
            ui.end_row();

            ui.label("Snap to grid");
            ui.add(DragValue::new(&mut prefs.grid_step).speed(0.01).clamp_range(0.01..=10.0));
            if ui.small_button("Apply").clicked() {
                todo.push(Act::SnapGrid);
            }
            ui.end_row();

            ui.label("Randomize");
            ui.add(DragValue::new(&mut prefs.rand_amt).speed(0.005).clamp_range(0.0..=5.0));
            if ui.small_button("Apply").clicked() {
                todo.push(Act::Randomize);
            }
            ui.end_row();

            ui.label("Random select");
            ui.add(DragValue::new(&mut prefs.sel_ratio).speed(0.01).clamp_range(0.05..=1.0));
            if ui.small_button("Apply").clicked() {
                todo.push(Act::SelectRandom);
            }
            ui.end_row();

            ui.label("Shrink / Fatten");
            ui.add(DragValue::new(&mut prefs.inflate_amt).speed(0.01).max_decimals(3));
            if ui.small_button("Apply").clicked() {
                todo.push(Act::Inflate);
            }
            ui.end_row();
        });
    });
    egui::CollapsingHeader::new("Spin (lathe)").default_open(false).show(ui, |ui| {
        ui.weak("Select a profile (edges), set the 3D cursor on the axis.");
        ui.horizontal(|ui| {
            ui.label("Axis");
            for (i, n) in ["X", "Y", "Z"].iter().enumerate() {
                ui.selectable_value(&mut prefs.spin_axis, i, *n);
            }
        });
        ui.horizontal(|ui| {
            ui.add(DragValue::new(&mut prefs.spin_angle).speed(1.0).clamp_range(-360.0..=360.0).suffix("°"));
            ui.add(DragValue::new(&mut prefs.spin_steps).clamp_range(2..=256).suffix(" steps"));
            if ui.button("Spin").clicked() {
                todo.push(Act::Spin);
            }
        });
    });
}

fn tab_object(ui: &mut egui::Ui, ms: &mut ModelState, gs: &mut GameState) {
    ui.strong("Linked object");
    let names: Vec<(EntityId, String)> = gs.scene.entities.iter().map(|e| (e.id, e.name.clone())).collect();
    let current = if ms.target.is_some() { ms.target_name.clone() } else { "(scratch mesh)".to_string() };
    let mut pick: Option<EntityId> = None;
    egui::ComboBox::from_id_source("model_target").selected_text(current).width(220.0).show_ui(ui, |ui| {
        for (id, n) in &names {
            if ui.selectable_label(ms.target == Some(*id), n.as_str()).clicked() {
                pick = Some(*id);
            }
        }
    });
    if let Some(id) = pick {
        ms.load_entity(gs, id);
    }
    ui.checkbox(&mut ms.live, "Live sync to the Game Engine");
    ui.horizontal(|ui| {
        if ui.button("Send as new object").clicked() {
            ms.send_as_new(gs);
        }
        if ui.button("Detach").clicked() {
            ms.detach();
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label("Color");
        if ui.color_edit_button_rgb(&mut ms.color).changed() {
            ms.needs_sync = true;
        }
    });
}

fn tab_modifiers(ui: &mut egui::Ui, ms: &mut ModelState, todo: &mut Vec<Act>) {
    ui.group(|ui| {
        ui.strong("Mirror");
        ui.horizontal(|ui| {
            for (i, n) in ["X", "Y", "Z"].iter().enumerate() {
                if ui.checkbox(&mut ms.mirror[i], *n).changed() {
                    ms.needs_sync = true;
                }
            }
        });
    });
    ui.group(|ui| {
        ui.strong("Subdivision surface");
        if ui.add(egui::Slider::new(&mut ms.subsurf, 0..=3).text("Levels")).changed() {
            ms.needs_sync = true;
        }
    });
    ui.add_space(6.0);
    let any = ms.mirror.iter().any(|&m| m) || ms.subsurf > 0;
    if ui.add_enabled(any, egui::Button::new("Apply modifiers")).clicked() {
        todo.push(Act::ApplyModifiers);
    }
    ui.weak("Modifiers are non-destructive until applied.");
}

fn tab_view(ui: &mut egui::Ui, ms: &mut ModelState) {
    ui.strong("Camera");
    ui.add(egui::Slider::new(&mut ms.cam.fov, 20.0..=100.0).text("Field of view"));
    ui.checkbox(&mut ms.ortho, "Orthographic");
    ui.add_space(8.0);
    egui::CollapsingHeader::new("Info log").default_open(false).show(ui, |ui| {
        egui::ScrollArea::vertical().id_source("model_log").max_height(220.0).stick_to_bottom(true).show(ui, |ui| {
            for l in &ms.log {
                ui.label(RichText::new(l).monospace().size(11.0));
            }
        });
    });
}