//! Menu bar of the Modeling workspace: File, Edit, Select, Add, Mesh, View, Help.

use egui::{Button, Ui};

use crate::modeling::logic::{ModelState, PrimKind, SelMode};

use super::actions::{self, Act, MPrefs};

pub(super) fn item(ui: &mut Ui, ms: &ModelState, p: &MPrefs, act: Act, name: &str, key: &str, out: &mut Option<Act>) {
    let label = match actions::checked(act, ms, p) {
        Some(true) => format!("✔  {name}"),
        Some(false) => format!("     {name}"),
        None => name.to_string(),
    };
    let mut b = Button::new(label);
    if !key.is_empty() {
        b = b.shortcut_text(key);
    }
    if ui.add_enabled(actions::enabled(act, ms), b).clicked() {
        *out = Some(act);
        ui.close_menu();
    }
}

/// Draws the bar and returns the command the user picked (if any).
pub fn bar(ctx: &egui::Context, ms: &mut ModelState, p: &mut MPrefs) -> Option<Act> {
    let mut out: Option<Act> = None;

    egui::TopBottomPanel::top("model_menu").show(ctx, |ui| {
        egui::menu::bar(ui, |ui| {
            // ---------------- File ----------------
            ui.menu_button("File", |ui| {
                item(ui, ms, p, Act::NewMesh, "New (clear mesh)", "", &mut out);
                ui.separator();
                item(ui, ms, p, Act::ImportObj, "Import OBJ…", "", &mut out);
                item(ui, ms, p, Act::ExportObj, "Export OBJ…", "", &mut out);
                ui.add_enabled_ui(!p.recent.is_empty(), |ui| {
                    ui.menu_button("Recent OBJ files", |ui| {
                        for path in p.recent.clone() {
                            if ui.button(&path).clicked() {
                                ms.obj_path = path.clone();
                                ms.import_obj();
                                ui.close_menu();
                            }
                        }
                    });
                });
                ui.separator();
                item(ui, ms, p, Act::SendAsNew, "Send to Game Engine as new object", "", &mut out);
                item(ui, ms, p, Act::Detach, "Detach from object", "", &mut out);
                ui.separator();
                item(ui, ms, p, Act::BackToGame, "Back to Game Engine", "Tab", &mut out);
            });

            // ---------------- Edit ----------------
            ui.menu_button("Edit", |ui| {
                item(ui, ms, p, Act::Undo, "Undo", "Ctrl+Z", &mut out);
                item(ui, ms, p, Act::Redo, "Redo", "Ctrl+Y", &mut out);
                ui.add_enabled(false, Button::new(format!("     History: {} steps", ms.undo.len())));
                ui.separator();
                item(ui, ms, p, Act::Duplicate, "Duplicate", "Shift+D", &mut out);
                item(ui, ms, p, Act::Delete, "Delete", "X", &mut out);
                item(ui, ms, p, Act::Dissolve, "Dissolve edges", "Ctrl+X", &mut out);
                ui.separator();
                item(ui, ms, p, Act::Grab, "Grab / move", "G", &mut out);
                item(ui, ms, p, Act::Rotate, "Rotate", "R", &mut out);
                item(ui, ms, p, Act::Scale, "Scale", "S", &mut out);
                ui.separator();
                item(ui, ms, p, Act::Proportional, "Proportional editing", "O", &mut out);
                item(ui, ms, p, Act::Snap, "Snap", "hold Ctrl", &mut out);
                ui.separator();
                item(ui, ms, p, Act::ShowPalette, "Search commands…", "F3", &mut out);
            });

            // ---------------- Select ----------------
            ui.menu_button("Select", |ui| {
                item(ui, ms, p, Act::Mode(SelMode::Vertex), "Vertex mode", "1", &mut out);
                item(ui, ms, p, Act::Mode(SelMode::Edge), "Edge mode", "2", &mut out);
                item(ui, ms, p, Act::Mode(SelMode::Face), "Face mode", "3", &mut out);
                ui.separator();
                item(ui, ms, p, Act::SelectAll, "All", "A", &mut out);
                item(ui, ms, p, Act::SelectNone, "None", "Alt+A", &mut out);
                item(ui, ms, p, Act::SelectInvert, "Invert", "Ctrl+I", &mut out);
                ui.separator();
                item(ui, ms, p, Act::SelectLinked, "Linked", "L", &mut out);
                item(ui, ms, p, Act::SelectMore, "More", "", &mut out);
                item(ui, ms, p, Act::SelectLess, "Less", "", &mut out);
                item(ui, ms, p, Act::SelectBoundary, "Boundary (open edges)", "", &mut out);
                item(ui, ms, p, Act::SelectRing, "Edge ring", "", &mut out);
                ui.separator();
                item(ui, ms, p, Act::SelectRandom, "Random", "", &mut out);
                ui.add(egui::Slider::new(&mut p.sel_ratio, 0.05..=1.0).text("Ratio"));
                ui.weak("Alt+Click selects an edge loop");
            });

            // ---------------- Add ----------------
            ui.menu_button("Add", |ui| {
                for (k, n) in [
                    (PrimKind::Cube, "Cube"),
                    (PrimKind::Grid, "Grid"),
                    (PrimKind::Sphere, "UV Sphere"),
                    (PrimKind::Cylinder, "Cylinder"),
                    (PrimKind::Cone, "Cone"),
                    (PrimKind::Torus, "Torus"),
                ] {
                    item(ui, ms, p, Act::Add(k), n, "", &mut out);
                }
                ui.separator();
                ui.add(egui::Slider::new(&mut ms.add_size, 0.1..=10.0).text("Size"));
                ui.checkbox(&mut ms.grab_on_add, "Grab after add");
            });

            // ---------------- Mesh ----------------
            ui.menu_button("Mesh", |ui| {
                item(ui, ms, p, Act::Extrude, "Extrude", "E", &mut out);
                item(ui, ms, p, Act::Inset, "Inset", "I", &mut out);
                item(ui, ms, p, Act::LoopCut, "Loop cut", "Ctrl+R", &mut out);
                item(ui, ms, p, Act::Fill, "Fill", "F", &mut out);
                item(ui, ms, p, Act::Bridge, "Bridge edge loops", "", &mut out);
                item(ui, ms, p, Act::Spin, "Spin (lathe)", "", &mut out);
                ui.separator();
                item(ui, ms, p, Act::SubdivideFlat, "Subdivide", "", &mut out);
                item(ui, ms, p, Act::Subdivide, "Subdivide smooth", "", &mut out);
                item(ui, ms, p, Act::Poke, "Poke faces", "", &mut out);
                item(ui, ms, p, Act::Triangulate, "Triangulate", "", &mut out);
                item(ui, ms, p, Act::Solidify, "Solidify", "", &mut out);
                item(ui, ms, p, Act::Inflate, "Shrink / Fatten", "", &mut out);
                ui.separator();
                item(ui, ms, p, Act::MergeCenter, "Merge at center", "M", &mut out);
                item(ui, ms, p, Act::MergeDistance, "Merge by distance", "", &mut out);
                item(ui, ms, p, Act::MergeCursor, "Merge at 3D cursor", "", &mut out);
                item(ui, ms, p, Act::Collapse, "Collapse edges", "", &mut out);
                ui.separator();
                item(ui, ms, p, Act::FlipNormals, "Flip normals", "", &mut out);
                item(ui, ms, p, Act::RecalcNormals, "Recalculate normals", "Shift+N", &mut out);
                item(ui, ms, p, Act::SmoothVerts, "Smooth vertices", "", &mut out);
                ui.menu_button("Mirror (apply)", |ui| {
                    item(ui, ms, p, Act::Mirror(0), "X axis", "", &mut out);
                    item(ui, ms, p, Act::Mirror(1), "Y axis", "", &mut out);
                    item(ui, ms, p, Act::Mirror(2), "Z axis", "", &mut out);
                });
                item(ui, ms, p, Act::ToSphere, "To sphere", "", &mut out);
                ui.separator();
                ui.menu_button("Selection tools", |ui| {
                    item(ui, ms, p, Act::SnapGrid, "Snap to grid", "", &mut out);
                    ui.add(egui::DragValue::new(&mut p.grid_step).speed(0.01).clamp_range(0.01..=10.0).prefix("Step "));
                    item(ui, ms, p, Act::Align(0), "Align to X", "", &mut out);
                    item(ui, ms, p, Act::Align(1), "Align to Y", "", &mut out);
                    item(ui, ms, p, Act::Align(2), "Align to Z", "", &mut out);
                    item(ui, ms, p, Act::Randomize, "Randomize", "", &mut out);
                    ui.add(egui::DragValue::new(&mut p.rand_amt).speed(0.005).clamp_range(0.0..=5.0).prefix("Amount "));
                    item(ui, ms, p, Act::ToOrigin, "Move to origin", "", &mut out);
                    ui.separator();
                    item(ui, ms, p, Act::CursorToSelected, "3D cursor to selection", "", &mut out);
                    item(ui, ms, p, Act::CursorToOrigin, "3D cursor to origin", "", &mut out);
                });
                ui.menu_button("Clean up", |ui| {
                    item(ui, ms, p, Act::Cleanup, "Remove loose vertices", "", &mut out);
                    item(ui, ms, p, Act::FitUnit, "Fit to unit size", "", &mut out);
                    item(ui, ms, p, Act::OriginCenter, "Origin to center", "", &mut out);
                    item(ui, ms, p, Act::OriginBottom, "Origin to bottom", "", &mut out);
                });
                item(ui, ms, p, Act::Separate, "Separate selection to new object", "", &mut out);
                ui.separator();
                item(ui, ms, p, Act::ApplyModifiers, "Apply modifiers", "", &mut out);
            });

            // ---------------- View ----------------
            ui.menu_button("View", |ui| {
                ui.menu_button("Shading", |ui| {
                    item(ui, ms, p, Act::ToggleSolid, "Solid", "", &mut out);
                    item(ui, ms, p, Act::ToggleEdges, "Edges", "", &mut out);
                    item(ui, ms, p, Act::ToggleXray, "X-Ray", "Alt+Z", &mut out);
                    item(ui, ms, p, Act::ToggleSmooth, "Smooth shading", "", &mut out);
                    item(ui, ms, p, Act::ToggleMaterial, "Material color", "", &mut out);
                    item(ui, ms, p, Act::ToggleCull, "Backface culling", "", &mut out);
                });
                ui.menu_button("Overlays", |ui| {
                    item(ui, ms, p, Act::ToggleGrid, "Grid", "", &mut out);
                    item(ui, ms, p, Act::ToggleNormals, "Face normals", "", &mut out);
                    item(ui, ms, p, Act::ToggleContext, "Other scene objects", "", &mut out);
                    item(ui, ms, p, Act::ToggleStats, "Viewport info", "", &mut out);
                    item(ui, ms, p, Act::ToggleHints, "Key hints (status bar)", "", &mut out);
                });
                item(ui, ms, p, Act::ToggleOrtho, "Orthographic", "5", &mut out);
                ui.menu_button("Viewpoint", |ui| {
                    item(ui, ms, p, Act::View(2, true), "Front", "", &mut out);
                    item(ui, ms, p, Act::View(2, false), "Back", "", &mut out);
                    item(ui, ms, p, Act::View(0, true), "Right", "", &mut out);
                    item(ui, ms, p, Act::View(0, false), "Left", "", &mut out);
                    item(ui, ms, p, Act::View(1, true), "Top", "", &mut out);
                    item(ui, ms, p, Act::View(1, false), "Bottom", "", &mut out);
                });
                item(ui, ms, p, Act::FrameSelected, "Frame selected", "Home", &mut out);
                item(ui, ms, p, Act::FrameAll, "Frame all", "", &mut out);
                item(ui, ms, p, Act::ResetView, "Reset view", "", &mut out);
                ui.separator();
                ui.menu_button("Panels", |ui| {
                    item(ui, ms, p, Act::ToggleTools, "Tool shelf", "", &mut out);
                    item(ui, ms, p, Act::ToggleProps, "Properties panel", "", &mut out);
                    item(ui, ms, p, Act::ToggleStatus, "Status bar", "", &mut out);
                    ui.separator();
                    item(ui, ms, p, Act::ResetLayout, "Reset layout", "", &mut out);
                });
            });

            // ---------------- Help ----------------
            ui.menu_button("Help", |ui| {
                item(ui, ms, p, Act::ShowHelp, "Keyboard shortcuts", "F1", &mut out);
                item(ui, ms, p, Act::ShowQuickStart, "Quick start", "", &mut out);
                item(ui, ms, p, Act::ShowPalette, "Search commands…", "F3", &mut out);
                ui.separator();
                item(ui, ms, p, Act::ShowAbout, "About Modeling", "", &mut out);
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("🔍 Search commands  F3").clicked() {
                    out = Some(Act::ShowPalette);
                }
            });
        });
    });

    out
}