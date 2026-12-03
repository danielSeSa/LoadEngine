//! Floating windows of the Modeling workspace: command search, shortcuts, quick start,
//! about and OBJ import / export.

use egui::{Align, Align2, Key, Layout, Modifiers, RichText};

use crate::modeling::logic::ModelState;

use super::actions::{self, Act, MPrefs};

pub fn windows(ctx: &egui::Context, ms: &mut ModelState, p: &mut MPrefs, out: &mut Vec<Act>) {
    palette(ctx, p, out);
    obj_window(ctx, ms, p);
    shortcuts(ctx, &mut p.help);
    quick_start(ctx, &mut p.quickstart);
    about(ctx, &mut p.about);
}

// =====================================================================
//  Command search (F3)
// =====================================================================

fn palette(ctx: &egui::Context, p: &mut MPrefs, out: &mut Vec<Act>) {
    if !p.palette {
        return;
    }
    let all = actions::catalog();
    let toks: Vec<String> = p.palette_q.to_lowercase().split_whitespace().map(|s| s.to_string()).collect();
    let hits: Vec<&actions::ActInfo> = all
        .iter()
        .filter(|a| {
            let hay = format!("{} {}", a.cat, a.name).to_lowercase();
            toks.iter().all(|t| hay.contains(t.as_str()))
        })
        .take(12)
        .collect();

    let (up, down, enter, esc) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    if esc {
        p.palette = false;
        return;
    }
    let n = hits.len();
    if n == 0 {
        p.palette_sel = 0;
    } else {
        if down {
            p.palette_sel = (p.palette_sel + 1) % n;
        }
        if up {
            p.palette_sel = (p.palette_sel + n - 1) % n;
        }
        p.palette_sel = p.palette_sel.min(n - 1);
    }

    let mut chosen: Option<Act> = if enter { hits.get(p.palette_sel).map(|a| a.act) } else { None };

    egui::Window::new("Search commands")
        .title_bar(false)
        .anchor(Align2::CENTER_TOP, [0.0, 80.0])
        .collapsible(false)
        .resizable(false)
        .default_width(480.0)
        .show(ctx, |ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut p.palette_q)
                    .hint_text("Type a command…  (↑↓ choose, Enter run, Esc close)")
                    .desired_width(f32::INFINITY),
            );
            r.request_focus();
            ui.separator();
            if hits.is_empty() {
                ui.weak("No command matches");
            }
            for (idx, a) in hits.iter().enumerate() {
                ui.horizontal(|ui| {
                    let text = format!("{}  ›  {}", a.cat, a.name);
                    if ui.selectable_label(idx == p.palette_sel, text).clicked() {
                        chosen = Some(a.act);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.weak(a.key);
                    });
                });
            }
        });

    if let Some(a) = chosen {
        p.palette = false;
        out.push(a);
    }
}

// =====================================================================
//  OBJ import / export
// =====================================================================

fn obj_window(ctx: &egui::Context, ms: &mut ModelState, p: &mut MPrefs) {
    if !p.obj {
        return;
    }
    let mut open = true;
    egui::Window::new("OBJ import / export")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(400.0)
        .show(ctx, |ui| {
            ui.label("File path (absolute, or relative to the program folder):");
            ui.add(egui::TextEdit::singleline(&mut ms.obj_path).desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                if ui.button("⬇ Import").clicked() {
                    let path = ms.obj_path.clone();
                    ms.import_obj();
                    p.remember_path(&path);
                }
                if ui.button("⬆ Export").clicked() {
                    let path = ms.obj_path.clone();
                    ms.export_obj();
                    p.remember_path(&path);
                }
            });
            ui.label(RichText::new(&ms.status).weak());
            if !p.recent.is_empty() {
                ui.separator();
                ui.label("Recent files");
                for path in p.recent.clone() {
                    if ui.link(&path).clicked() {
                        ms.obj_path = path;
                    }
                }
            }
        });
    p.obj = open;
}

// =====================================================================
//  Help windows
// =====================================================================

fn shortcuts(ctx: &egui::Context, open: &mut bool) {
    const SECTIONS: &[(&str, &[(&str, &str)])] = &[
        (
            "Navigation",
            &[
                ("Right-drag  /  Alt + Left-drag", "Orbit"),
                ("Middle-drag", "Pan"),
                ("Scroll", "Zoom"),
                ("Home", "Frame selected"),
                ("5", "Orthographic / perspective"),
                ("Click an axis ball", "Look along that axis"),
                ("Tab", "Back to the Game Engine"),
                ("Right-click", "Context menu for the current mode"),
            ],
        ),
        (
            "Selection",
            &[
                ("Click  /  Shift + Click", "Select  /  add to selection"),
                ("Drag", "Box select"),
                ("Alt + Click", "Edge loop"),
                ("A  /  Alt + A", "Select all  /  none"),
                ("Ctrl + I", "Invert"),
                ("L", "Linked"),
                ("1  2  3", "Vertex  Edge  Face mode"),
            ],
        ),
        (
            "Transform",
            &[
                ("G  R  S", "Grab  Rotate  Scale"),
                ("X  Y  Z  N", "Constrain to axis / normal"),
                ("Type a number", "Exact value"),
                ("Hold Ctrl", "Snap"),
                ("Enter or Click  /  Esc or Right-click", "Confirm  /  cancel"),
                ("O", "Proportional editing"),
            ],
        ),
        (
            "Mesh",
            &[
                ("E  /  I", "Extrude  /  Inset"),
                ("Shift + D", "Duplicate"),
                ("Ctrl + R", "Loop cut"),
                ("F  /  M", "Fill  /  Merge at center"),
                ("X or Delete  /  Ctrl + X", "Delete  /  Dissolve"),
                ("Shift + N", "Recalculate normals"),
            ],
        ),
        (
            "General",
            &[
                ("Shift + A", "Add menu"),
                ("Ctrl + Z  /  Ctrl + Y", "Undo  /  Redo"),
                ("Alt + Z", "X-Ray"),
                ("F1", "This window"),
                ("F3", "Search commands"),
            ],
        ),
    ];

    egui::Window::new("Keyboard shortcuts")
        .open(open)
        .collapsible(false)
        .default_width(460.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                for (title, rows) in SECTIONS {
                    ui.add_space(4.0);
                    ui.strong(*title);
                    egui::Grid::new(*title).num_columns(2).striped(true).spacing([24.0, 4.0]).show(ui, |ui| {
                        for (k, d) in rows.iter() {
                            ui.label(RichText::new(*k).monospace());
                            ui.label(*d);
                            ui.end_row();
                        }
                    });
                }
            });
        });
}

fn quick_start(ctx: &egui::Context, open: &mut bool) {
    egui::Window::new("Quick start")
        .open(open)
        .collapsible(false)
        .default_width(420.0)
        .show(ctx, |ui| {
            for (n, t) in [
                "In the Game Engine select an object and press Tab to edit its mesh, or start from a scratch mesh here.",
                "Add a shape from the Add menu, or press Shift+A in the viewport.",
                "Pick Vertex, Edge or Face mode (1 / 2 / 3), click or drag a box to select.",
                "Press G to move, R to rotate, S to scale. Press X / Y / Z to lock an axis, or type a number.",
                "Press E to extrude and I to inset faces. Ctrl+R adds a loop cut.",
                "Use Mirror and Subdivision in the Properties panel for non-destructive modeling.",
                "Changes sync live to the Game Engine object. Export to OBJ from File.",
                "Lost? Press F3 and type what you want to do.",
            ]
            .iter()
            .enumerate()
            {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{}.", n + 1)).strong());
                    ui.label(*t);
                });
            }
        });
}

fn about(ctx: &egui::Context, open: &mut bool) {
    egui::Window::new("About Modeling")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.strong("LoadEngine · Modeling workspace");
            ui.label("Polygon modeling with vertex / edge / face editing, loop cuts, extrude, inset,");
            ui.label("non-destructive Mirror and Subdivision modifiers, OBJ import / export");
            ui.label("and live sync with Game Engine objects.");
        });
}
