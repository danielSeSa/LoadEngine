//! egui UI for the 2D image editor. All state lives in `crate::image_editor::logic`;
//! this file only draws it and forwards pointer / keyboard input.
//!
//! Performance: the canvas is one egui texture per document. It is created once and then
//! updated with `set_partial` for the dirty rectangle only, and only when it is dirty.

use std::path::PathBuf;

use egui::{
    pos2, vec2, Align, Align2, Color32, ColorImage, CursorIcon, Event, FontId, Id, Key, Modifiers, PointerButton,
    Pos2, Rect, RichText, Sense, Shape, Stroke, TextureHandle, TextureOptions,
};

use crate::game_engine::logic::{EntityId, GameState};
use crate::image_editor::logic::canvas::{BlendMode, ImageDocument, SelShape, View};
use crate::image_editor::logic::tools::{self, PaintStyle};
use crate::image_editor::logic::{
    constrain, hex_to_rgba, rgba_to_hex, CanvasOp, Dialog, Drag, FilterKind, GradMode, ImageEditorState, Mods, Tool,
};
use crate::app::state::AppState;

const PALETTE: [[u8; 3]; 16] = [
    [0, 0, 0],
    [255, 255, 255],
    [128, 128, 128],
    [192, 192, 192],
    [237, 28, 36],
    [255, 127, 39],
    [255, 242, 0],
    [34, 177, 76],
    [0, 162, 232],
    [63, 72, 204],
    [163, 73, 164],
    [185, 122, 87],
    [255, 174, 201],
    [181, 230, 29],
    [153, 217, 234],
    [112, 146, 190],
];

pub fn draw(ctx: &egui::Context, app: &mut AppState) {
    let AppState { image_editor, game: gs, modeling, .. } = app;
    let Some(ed) = image_editor.as_mut() else { return };
    let model_target = modeling.as_ref().and_then(|m| m.target);

    // Drop display textures of documents that were closed.
    for id in ed.closed_ids.drain(..) {
        ctx.data_mut(|d| d.remove::<TextureHandle>(Id::new(("img_tex", id))));
    }

    handle_drops(ctx, ed);
    let modal = ed.dlg != Dialog::None;
    if !modal {
        hotkeys(ctx, ed);
    }
    top_panel(ctx, ed, gs, model_target, modal);
    status_bar(ctx, ed);
    tools_panel(ctx, ed, modal);
    side_panel(ctx, ed, modal);
    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(Color32::from_gray(30)))
        .show(ctx, |ui| central(ui, ed, modal));
    dialogs(ctx, ed);
    ed.sync_live(gs);
}

// =====================================================================
//  Drag & drop files
// =====================================================================

fn handle_drops(ctx: &egui::Context, ed: &mut ImageEditorState) {
    let files = ctx.input(|i| i.raw.dropped_files.clone());
    for f in files {
        if let Some(p) = f.path {
            if let Err(e) = ed.open_path(&p.to_string_lossy()) {
                ed.status = e;
            }
        }
    }
    if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::new("img_drop_overlay")));
        let r = ctx.screen_rect();
        painter.rect_filled(r, 0.0, Color32::from_black_alpha(170));
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            "Drop the image here to open it",
            FontId::proportional(28.0),
            Color32::WHITE,
        );
    }
}

// =====================================================================
//  Keyboard
// =====================================================================

fn hotkeys(ctx: &egui::Context, ed: &mut ImageEditorState) {
    if ctx.wants_keyboard_input() {
        return;
    }
    // Ctrl+C / X / V arrive as dedicated events, not as key presses.
    let (copy, cut, paste) = ctx.input(|i| {
        (
            i.events.iter().any(|e| matches!(e, Event::Copy)),
            i.events.iter().any(|e| matches!(e, Event::Cut)),
            i.events.iter().any(|e| matches!(e, Event::Paste(_))),
        )
    });
    if copy {
        ed.copy_selection(false);
    }
    if cut {
        ed.copy_selection(true);
    }
    if paste {
        ed.paste();
    }

    let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
    if k(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || k(Modifiers::COMMAND, Key::Y) {
        if let Some(d) = ed.doc_mut() {
            d.redo();
        }
    } else if k(Modifiers::COMMAND, Key::Z) {
        if let Some(d) = ed.doc_mut() {
            d.undo();
        }
    } else if k(Modifiers::COMMAND, Key::S) {
        ed.quick_save();
    } else if k(Modifiers::COMMAND, Key::O) {
        ed.open_dialog(Dialog::Open);
    } else if k(Modifiers::COMMAND, Key::N) {
        ed.open_dialog(Dialog::New);
    } else if k(Modifiers::COMMAND, Key::A) {
        if let Some(d) = ed.doc_mut() {
            tools::select_all(d);
        }
    } else if k(Modifiers::COMMAND, Key::D) {
        if let Some(d) = ed.doc_mut() {
            tools::deselect(d);
        }
    } else if k(Modifiers::COMMAND | Modifiers::SHIFT, Key::I) {
        if let Some(d) = ed.doc_mut() {
            tools::invert_selection(d);
        }
    } else if k(Modifiers::COMMAND, Key::Num0) {
        if let Some(d) = ed.doc_mut() {
            d.fit_pending = true;
        }
    } else if k(Modifiers::NONE, Key::Delete) {
        if let Some(d) = ed.doc_mut() {
            tools::clear_selection_content(d);
        }
    } else if k(Modifiers::NONE, Key::F1) {
        ed.open_dialog(Dialog::Help);
    } else if k(Modifiers::NONE, Key::X) {
        ed.swap_colors();
    }
    for (key, tool) in [
        (Key::B, Tool::Brush),
        (Key::E, Tool::Eraser),
        (Key::G, Tool::Fill),
        (Key::I, Tool::Eyedropper),
        (Key::D, Tool::Gradient),
        (Key::U, Tool::Line),
        (Key::R, Tool::Rect),
        (Key::O, Tool::Ellipse),
        (Key::M, Tool::SelectRect),
        (Key::N, Tool::SelectEllipse),
        (Key::L, Tool::Lasso),
        (Key::V, Tool::Move),
        (Key::T, Tool::Text),
    ] {
        if k(Modifiers::NONE, key) {
            ed.tool = tool;
        }
    }
}

// =====================================================================
//  Top panel: menu bar + tool options
// =====================================================================

fn blend_combo(ui: &mut egui::Ui, mode: &mut BlendMode) {
    egui::ComboBox::from_id_source("img_tool_blend")
        .selected_text(mode.name())
        .width(90.0)
        .show_ui(ui, |ui| {
            for m in BlendMode::ALL {
                ui.selectable_value(mode, m, m.name());
            }
        });
}

/// Menu entry: returns true when clicked (and closes the menu).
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

fn request_close(ed: &mut ImageEditorState, i: usize) {
    if i >= ed.docs.len() {
        return;
    }
    if ed.docs[i].modified {
        ed.dlg = Dialog::CloseConfirm(i);
    } else {
        ed.close_doc(i);
    }
}

fn zoom_by(ed: &mut ImageEditorState, f: f32) {
    if let Some(d) = ed.doc_mut() {
        d.view.zoom = (d.view.zoom * f).clamp(0.02, 32.0);
    }
}

fn top_panel(
    ctx: &egui::Context,
    ed: &mut ImageEditorState,
    gs: &mut GameState,
    model_target: Option<EntityId>,
    modal: bool,
) {
    let mut send: Option<Option<EntityId>> = None;
    let selected_obj = gs.selected;

    egui::TopBottomPanel::top("img_top").show(ctx, |ui| {
        ui.add_enabled_ui(!modal, |ui| {
            egui::menu::bar(ui, |ui| {
                file_menu(ui, ed);
                edit_menu(ui, ed);
                image_menu(ui, ed);
                layer_menu(ui, ed);
                filter_menu(ui, ed);
                engine_menu(ui, ed, selected_obj, model_target, &mut send);
                view_menu(ui, ed);
                ui.menu_button("Help", |ui| {
                    if item(ui, "Shortcuts & tips", "F1", true) {
                        ed.open_dialog(Dialog::Help);
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let (cu, cr) = ed.doc().map_or((false, false), |d| (d.can_undo(), d.can_redo()));
                    if ui.add_enabled(cr, egui::Button::new("↷")).on_hover_text("Redo (Ctrl+Y)").clicked() {
                        if let Some(d) = ed.doc_mut() {
                            d.redo();
                        }
                    }
                    if ui.add_enabled(cu, egui::Button::new("↶")).on_hover_text("Undo (Ctrl+Z)").clicked() {
                        if let Some(d) = ed.doc_mut() {
                            d.undo();
                        }
                    }
                });
            });
            ui.separator();
            options_row(ui, ed);
        });
    });

    if let Some(t) = send {
        if let Err(e) = ed.send_to_engine(gs, t) {
            ed.status = e;
        }
    }
}

fn file_menu(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    ui.menu_button("File", |ui| {
        let has = !ed.docs.is_empty();
        if item(ui, "New…", "Ctrl+N", true) {
            ed.open_dialog(Dialog::New);
        }
        if item(ui, "Open…", "Ctrl+O", true) {
            ed.open_dialog(Dialog::Open);
        }
        ui.separator();
        if item(ui, "Save", "Ctrl+S", has) {
            ed.quick_save();
        }
        if item(ui, "Save as…", "", has) {
            ed.open_dialog(Dialog::SaveAs);
        }
        ui.separator();
        if item(ui, "Close this image", "", has) {
            let i = ed.active;
            request_close(ed, i);
        }
    });
}

fn edit_menu(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    let style = PaintStyle { color: ed.fg, opacity: ed.opacity, mode: ed.mode };
    ui.menu_button("Edit", |ui| {
        let has = !ed.docs.is_empty();
        let (cu, cr) = ed.doc().map_or((false, false), |d| (d.can_undo(), d.can_redo()));
        if item(ui, "Undo", "Ctrl+Z", cu) {
            if let Some(d) = ed.doc_mut() {
                d.undo();
            }
        }
        if item(ui, "Redo", "Ctrl+Y", cr) {
            if let Some(d) = ed.doc_mut() {
                d.redo();
            }
        }
        let can_canvas = ed.can_undo_canvas();
        if item(ui, "Undo canvas change (crop / resize / rotate)", "", can_canvas) {
            ed.undo_canvas();
        }
        ui.separator();
        if item(ui, "Cut", "Ctrl+X", has) {
            ed.copy_selection(true);
        }
        if item(ui, "Copy", "Ctrl+C", has) {
            ed.copy_selection(false);
        }
        if item(ui, "Paste (new layer)", "Ctrl+V", ed.clip.is_some()) {
            ed.paste();
        }
        ui.separator();
        if item(ui, "Select all", "Ctrl+A", has) {
            if let Some(d) = ed.doc_mut() {
                tools::select_all(d);
            }
        }
        if item(ui, "Deselect", "Ctrl+D", has) {
            if let Some(d) = ed.doc_mut() {
                tools::deselect(d);
            }
        }
        if item(ui, "Invert selection", "Ctrl+Shift+I", has) {
            if let Some(d) = ed.doc_mut() {
                tools::invert_selection(d);
            }
        }
        ui.separator();
        if item(ui, "Fill selection with foreground color", "", has) {
            if let Some(d) = ed.doc_mut() {
                tools::fill_selection(d, &style);
            }
        }
        if item(ui, "Erase selection", "Delete", has) {
            if let Some(d) = ed.doc_mut() {
                tools::clear_selection_content(d);
            }
        }
    });
}

fn image_menu(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    ui.menu_button("Image", |ui| {
        let has = !ed.docs.is_empty();
        let has_sel = ed.doc().map_or(false, |d| d.selection.is_some());
        if item(ui, "Crop to selection", "", has_sel) {
            ed.canvas_op(CanvasOp::CropSelection);
        }
        if item(ui, "Resize image…", "", has) {
            ed.open_dialog(Dialog::Resize);
        }
        ui.separator();
        if item(ui, "Rotate 90° clockwise", "", has) {
            ed.canvas_op(CanvasOp::Rotate(1));
        }
        if item(ui, "Rotate 90° counter-clockwise", "", has) {
            ed.canvas_op(CanvasOp::Rotate(3));
        }
        if item(ui, "Rotate 180°", "", has) {
            ed.canvas_op(CanvasOp::Rotate(2));
        }
        ui.separator();
        if item(ui, "Flip whole image horizontally", "", has) {
            ed.canvas_op(CanvasOp::Flip(true));
        }
        if item(ui, "Flip whole image vertically", "", has) {
            ed.canvas_op(CanvasOp::Flip(false));
        }
    });
}

enum LayerAct {
    Select(usize),
    Vis(usize),
    Add,
    Dup,
    Del,
    Up,
    Down,
    Merge,
    FlipH,
    FlipV,
}

fn run_layer_act(doc: &mut ImageDocument, status: &mut String, a: LayerAct) {
    let cur = doc.active;
    let res: Result<(), String> = match a {
        LayerAct::Select(i) => {
            doc.props_end();
            doc.active = i;
            Ok(())
        }
        LayerAct::Vis(i) => {
            doc.toggle_visible(i);
            Ok(())
        }
        LayerAct::Add => doc.add_layer(),
        LayerAct::Dup => doc.duplicate_layer(cur),
        LayerAct::Del => doc.delete_layer(cur),
        LayerAct::Up => {
            doc.move_layer(cur, true);
            Ok(())
        }
        LayerAct::Down => {
            doc.move_layer(cur, false);
            Ok(())
        }
        LayerAct::Merge => doc.merge_down(cur),
        LayerAct::FlipH => {
            doc.flip_layer(true);
            Ok(())
        }
        LayerAct::FlipV => {
            doc.flip_layer(false);
            Ok(())
        }
    };
    if let Err(e) = res {
        *status = e;
    }
}

fn layer_cmd(ed: &mut ImageEditorState, a: LayerAct) {
    let ImageEditorState { docs, active, status, .. } = ed;
    if let Some(doc) = docs.get_mut(*active) {
        run_layer_act(doc, status, a);
    }
}

fn layer_menu(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    ui.menu_button("Layer", |ui| {
        let has = !ed.docs.is_empty();
        if item(ui, "New layer", "", has) {
            layer_cmd(ed, LayerAct::Add);
        }
        if item(ui, "Duplicate layer", "", has) {
            layer_cmd(ed, LayerAct::Dup);
        }
        if item(ui, "Delete layer", "", has) {
            layer_cmd(ed, LayerAct::Del);
        }
        ui.separator();
        if item(ui, "Move layer up", "", has) {
            layer_cmd(ed, LayerAct::Up);
        }
        if item(ui, "Move layer down", "", has) {
            layer_cmd(ed, LayerAct::Down);
        }
        if item(ui, "Merge down", "", has) {
            layer_cmd(ed, LayerAct::Merge);
        }
        ui.separator();
        if item(ui, "Flip layer horizontally", "", has) {
            layer_cmd(ed, LayerAct::FlipH);
        }
        if item(ui, "Flip layer vertically", "", has) {
            layer_cmd(ed, LayerAct::FlipV);
        }
    });
}

fn filter_menu(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    ui.menu_button("Filters", |ui| {
        let has = !ed.docs.is_empty();
        let groups: [(&str, &[FilterKind]); 3] = [
            (
                "Adjust colors",
                &[
                    FilterKind::BrightnessContrast,
                    FilterKind::HueSaturation,
                    FilterKind::AutoLevels,
                    FilterKind::Invert,
                    FilterKind::Grayscale,
                    FilterKind::Sepia,
                    FilterKind::Threshold,
                    FilterKind::Posterize,
                ],
            ),
            ("Blur & sharpen", &[FilterKind::GaussianBlur, FilterKind::BoxBlur, FilterKind::Sharpen]),
            (
                "Stylize",
                &[FilterKind::Pixelate, FilterKind::EdgeDetect, FilterKind::Noise, FilterKind::Vignette],
            ),
        ];
        for (title, kinds) in groups {
            ui.menu_button(title, |ui| {
                for k in kinds {
                    if item(ui, k.label(), "", has) {
                        ed.open_filter(*k);
                    }
                }
            });
        }
        ui.separator();
        ui.weak("Works on the selection, or the whole layer.");
        ui.weak("Settings open with a live preview.");
    });
}

fn engine_menu(
    ui: &mut egui::Ui,
    ed: &mut ImageEditorState,
    selected_obj: Option<EntityId>,
    model_target: Option<EntityId>,
    send: &mut Option<Option<EntityId>>,
) {
    ui.menu_button("🚀 Use in game", |ui| {
        ui.label("Send this image to the game engine as a texture.");
        ui.add(egui::DragValue::new(&mut ed.tiling).speed(0.05).clamp_range(0.05..=32.0).prefix("Tiling ×"));
        if let Some(d) = ed.doc_mut() {
            ui.checkbox(&mut d.live_link, "Live link (update after every finished edit)");
        }
        ui.separator();
        if ui.add_enabled(selected_obj.is_some(), egui::Button::new("→ Selected game object")).clicked() {
            *send = Some(selected_obj);
            ui.close_menu();
        }
        if ui.add_enabled(model_target.is_some(), egui::Button::new("→ Object being modeled")).clicked() {
            *send = Some(model_target);
            ui.close_menu();
        }
        if ui.button("→ Texture library only").clicked() {
            *send = Some(None);
            ui.close_menu();
        }
        ui.weak("No file is written. Mapped triplanar in the Game viewport.");
    });
}

fn view_menu(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    ui.menu_button("View", |ui| {
        let has = !ed.docs.is_empty();
        if item(ui, "Zoom in", "", has) {
            zoom_by(ed, 1.25);
        }
        if item(ui, "Zoom out", "", has) {
            zoom_by(ed, 0.8);
        }
        if item(ui, "Fit to window", "Ctrl+0", has) {
            if let Some(d) = ed.doc_mut() {
                d.fit_pending = true;
            }
        }
        if item(ui, "Actual size (100%)", "", has) {
            if let Some(d) = ed.doc_mut() {
                d.view.zoom = 1.0;
                d.view.pan = [0.0, 0.0];
            }
        }
    });
}

fn options_row(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("{} {}", ed.tool.icon(), ed.tool.label())).strong());
        ui.separator();
        match ed.tool {
            Tool::Brush | Tool::Eraser => {
                ui.add(egui::Slider::new(&mut ed.brush.size, 1.0..=512.0).logarithmic(true).text("Size"));
                for s in [2.0_f32, 8.0, 24.0, 64.0, 160.0] {
                    if ui.small_button(format!("{}", s as i32)).on_hover_text("Brush size preset").clicked() {
                        ed.brush.size = s;
                    }
                }
                ui.add(egui::Slider::new(&mut ed.brush.hardness, 0.0..=1.0).text("Hardness"));
                ui.add(egui::Slider::new(&mut ed.opacity, 0.0..=1.0).text("Opacity"));
                ui.add(egui::Slider::new(&mut ed.brush.flow, 0.01..=1.0).text("Flow"));
                ui.add(egui::Slider::new(&mut ed.brush.spacing, 0.02..=1.0).text("Spacing"));
                if ed.tool == Tool::Brush {
                    blend_combo(ui, &mut ed.mode);
                }
            }
            Tool::Fill => {
                ui.add(egui::Slider::new(&mut ed.fill_tolerance, 0..=255).text("Tolerance"));
                ui.checkbox(&mut ed.fill_contiguous, "Only touching area");
                ui.add(egui::Slider::new(&mut ed.opacity, 0.0..=1.0).text("Opacity"));
                blend_combo(ui, &mut ed.mode);
            }
            Tool::Line | Tool::Rect | Tool::Ellipse => {
                ui.add(egui::Slider::new(&mut ed.shape_width, 1.0..=128.0).text("Width"));
                if ed.tool != Tool::Line {
                    ui.checkbox(&mut ed.shape_filled, "Filled");
                }
                ui.add(egui::Slider::new(&mut ed.opacity, 0.0..=1.0).text("Opacity"));
                blend_combo(ui, &mut ed.mode);
            }
            Tool::Gradient => {
                egui::ComboBox::from_id_source("img_grad")
                    .selected_text(if ed.gradient == GradMode::FgToBg {
                        "Foreground → Background"
                    } else {
                        "Foreground → Transparent"
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut ed.gradient, GradMode::FgToBg, "Foreground → Background");
                        ui.selectable_value(&mut ed.gradient, GradMode::FgToTransparent, "Foreground → Transparent");
                    });
                ui.add(egui::Slider::new(&mut ed.opacity, 0.0..=1.0).text("Opacity"));
                blend_combo(ui, &mut ed.mode);
            }
            Tool::Text => {
                ui.add(egui::TextEdit::singleline(&mut ed.text).desired_width(160.0));
                ui.add(egui::Slider::new(&mut ed.text_scale, 1..=16).text("Scale"));
                ui.add(egui::Slider::new(&mut ed.opacity, 0.0..=1.0).text("Opacity"));
                ui.weak("English letters & numbers only (built-in bitmap font)");
            }
            Tool::SelectRect | Tool::SelectEllipse | Tool::Lasso => {
                ui.weak("Drag to select · Shift = add · Alt = subtract · click empty = deselect");
            }
            Tool::Move => {
                ui.weak("Drag to move the selection content (or the whole layer).");
            }
            Tool::Eyedropper => {
                ui.weak("Click = foreground color · Alt+click = background color");
            }
        }
    });
}

// =====================================================================
//  Status bar
// =====================================================================

fn status_bar(ctx: &egui::Context, ed: &mut ImageEditorState) {
    egui::TopBottomPanel::bottom("img_status").exact_height(26.0).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new(&ed.status).color(Color32::from_rgb(120, 190, 255)));
            if let Some(d) = ed.doc() {
                ui.separator();
                if let Some((x, y)) = ed.cursor {
                    ui.label(format!("X {}  Y {}", x.floor() as i32, y.floor() as i32));
                    ui.separator();
                }
                ui.label(format!("{}×{} px", d.width, d.height));
                if let Some(s) = &d.selection {
                    ui.separator();
                    ui.label(format!("Selection {}×{}", s.bounds.width(), s.bounds.height()));
                }
                if d.sent_texture.is_some() {
                    ui.separator();
                    ui.label(if d.live_link { "🔗 live" } else { "🔗 sent" });
                }
            }
            ui.separator();
            ui.weak(format!("{:.1} MB", ed.memory_bytes() as f64 / 1_048_576.0));

            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ed.docs.is_empty() {
                    return;
                }
                if ui.small_button("＋").on_hover_text("Zoom in").clicked() {
                    zoom_by(ed, 1.25);
                }
                let z = ed.doc().map_or(1.0, |d| d.view.zoom);
                ui.label(format!("{:.0}%", z * 100.0));
                if ui.small_button("－").on_hover_text("Zoom out").clicked() {
                    zoom_by(ed, 0.8);
                }
                if ui.small_button("100%").on_hover_text("Actual size").clicked() {
                    if let Some(d) = ed.doc_mut() {
                        d.view.zoom = 1.0;
                        d.view.pan = [0.0, 0.0];
                    }
                }
                if ui.small_button("Fit").on_hover_text("Fit to window (Ctrl+0)").clicked() {
                    if let Some(d) = ed.doc_mut() {
                        d.fit_pending = true;
                    }
                }
            });
        });
    });
}

// =====================================================================
//  Tools panel (left)
// =====================================================================

fn swatch(ui: &mut egui::Ui, c: [u8; 4], size: f32, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
    ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0_f32, Color32::from_gray(100)));
    resp.on_hover_text(tip)
}

fn tools_panel(ctx: &egui::Context, ed: &mut ImageEditorState, modal: bool) {
    egui::SidePanel::left("img_tools").resizable(false).exact_width(100.0).show(ctx, |ui| {
        ui.add_enabled_ui(!modal, |ui| {
            ui.add_space(4.0);
            egui::Grid::new("img_tool_grid").spacing([4.0, 4.0]).show(ui, |ui| {
                for (i, t) in Tool::ALL.iter().enumerate() {
                    let sel = ed.tool == *t;
                    let r = ui
                        .add_sized([38.0, 38.0], egui::SelectableLabel::new(sel, RichText::new(t.icon()).size(19.0)))
                        .on_hover_text(t.hint());
                    if r.clicked() {
                        ed.tool = *t;
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.separator();
            ui.label(RichText::new("Colors").small());
            ui.horizontal(|ui| {
                ui.color_edit_button_srgba_unmultiplied(&mut ed.fg).on_hover_text("Foreground color");
                ui.color_edit_button_srgba_unmultiplied(&mut ed.bg).on_hover_text("Background color");
            });
            ui.horizontal(|ui| {
                if ui.small_button("⇄").on_hover_text("Swap colors (X)").clicked() {
                    ed.swap_colors();
                }
                if ui.small_button("⬛⬜").on_hover_text("Black & white").clicked() {
                    ed.reset_colors();
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Palette").small());
            ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
            ui.horizontal_wrapped(|ui| {
                for c in PALETTE {
                    let rgba = [c[0], c[1], c[2], 255];
                    let r = swatch(ui, rgba, 18.0, "Click = foreground · Right-click = background");
                    if r.clicked() {
                        ed.fg = rgba;
                    }
                    if r.secondary_clicked() {
                        ed.bg = rgba;
                    }
                }
            });
            if !ed.recent.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new("Recent").small());
                let recent = ed.recent.clone();
                ui.horizontal_wrapped(|ui| {
                    for rgba in recent {
                        let r = swatch(ui, rgba, 18.0, "Click = foreground · Right-click = background");
                        if r.clicked() {
                            ed.fg = rgba;
                        }
                        if r.secondary_clicked() {
                            ed.bg = rgba;
                        }
                    }
                });
            }
        });
    });
}

// =====================================================================
//  Right side: color, layers, history
// =====================================================================

fn side_panel(ctx: &egui::Context, ed: &mut ImageEditorState, modal: bool) {
    egui::SidePanel::right("img_side").default_width(260.0).min_width(220.0).show(ctx, |ui| {
        ui.add_enabled_ui(!modal, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::CollapsingHeader::new("🗂 Layers").default_open(true).show(ui, |ui| layers_panel(ui, ed));
                egui::CollapsingHeader::new("🎨 Color").default_open(true).show(ui, |ui| color_panel(ui, ed));
                egui::CollapsingHeader::new("🕘 History").default_open(false).show(ui, |ui| history_panel(ui, ed));
            });
        });
    });
}

fn color_panel(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut ed.edit_bg_color, false, "Foreground");
        ui.selectable_value(&mut ed.edit_bg_color, true, "Background");
    });
    let mut c = if ed.edit_bg_color { ed.bg } else { ed.fg };
    let mut c32 = Color32::from_rgb(c[0], c[1], c[2]);
    if egui::color_picker::color_picker_color32(ui, &mut c32, egui::color_picker::Alpha::Opaque) {
        c[0] = c32.r();
        c[1] = c32.g();
        c[2] = c32.b();
    }
    ui.horizontal(|ui| {
        for (i, l) in ["R", "G", "B", "A"].iter().enumerate() {
            ui.label(*l);
            ui.add(egui::DragValue::new(&mut c[i]).clamp_range(0..=255));
        }
    });
    ui.horizontal(|ui| {
        ui.label("Hex");
        let r = ui.add(egui::TextEdit::singleline(&mut ed.hex).desired_width(90.0));
        if r.changed() {
            if let Some(v) = hex_to_rgba(&ed.hex) {
                c = v;
            }
        }
        if !r.has_focus() {
            ed.hex = rgba_to_hex(c);
        }
    });
    if ed.edit_bg_color {
        ed.bg = c;
    } else {
        ed.fg = c;
    }
}

fn layers_panel(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    let ImageEditorState { docs, active, status, .. } = ed;
    let Some(doc) = docs.get_mut(*active) else {
        ui.weak("No image open");
        return;
    };

    let mut acts: Vec<LayerAct> = Vec::new();
    ui.horizontal(|ui| {
        if ui.button("➕").on_hover_text("New layer").clicked() {
            acts.push(LayerAct::Add);
        }
        if ui.button("⧉").on_hover_text("Duplicate layer").clicked() {
            acts.push(LayerAct::Dup);
        }
        if ui.button("🗑").on_hover_text("Delete layer").clicked() {
            acts.push(LayerAct::Del);
        }
        if ui.button("⬆").on_hover_text("Move layer up").clicked() {
            acts.push(LayerAct::Up);
        }
        if ui.button("⬇").on_hover_text("Move layer down").clicked() {
            acts.push(LayerAct::Down);
        }
        if ui.button("⤵").on_hover_text("Merge into the layer below").clicked() {
            acts.push(LayerAct::Merge);
        }
    });
    egui::ScrollArea::vertical().id_source("img_layer_list").max_height(220.0).show(ui, |ui| {
        for i in (0..doc.layers.len()).rev() {
            let l = &doc.layers[i];
            ui.horizontal(|ui| {
                if ui.small_button(if l.visible { "👁" } else { "—" }).on_hover_text("Show / hide").clicked() {
                    acts.push(LayerAct::Vis(i));
                }
                let name = if l.visible { RichText::new(&l.name) } else { RichText::new(&l.name).weak() };
                if ui.selectable_label(i == doc.active, name).clicked() {
                    acts.push(LayerAct::Select(i));
                }
                if l.opacity < 0.999 || l.blend != BlendMode::Normal {
                    ui.weak(format!("{:.0}% {}", l.opacity * 100.0, l.blend.name()));
                }
            });
        }
    });
    for a in acts {
        run_layer_act(doc, status, a);
    }

    ui.separator();
    let i = doc.active.min(doc.layers.len() - 1);
    doc.props_begin(i);
    ui.horizontal(|ui| {
        ui.label("Name");
        let r = ui.text_edit_singleline(&mut doc.layers[i].name);
        if r.lost_focus() {
            doc.props_end();
        }
    });
    let r = ui.add(egui::Slider::new(&mut doc.layers[i].opacity, 0.0..=1.0).text("Opacity"));
    if r.changed() {
        doc.mark_all();
        doc.live_dirty = true;
    }
    if r.drag_released() || (r.changed() && !r.dragged()) {
        doc.props_end();
    }
    let cur_mode = doc.layers[i].blend;
    let mut chosen: Option<BlendMode> = None;
    ui.horizontal(|ui| {
        ui.label("Blend");
        egui::ComboBox::from_id_source("img_layer_blend").selected_text(cur_mode.name()).show_ui(ui, |ui| {
            for m in BlendMode::ALL {
                if ui.selectable_label(cur_mode == m, m.name()).clicked() {
                    chosen = Some(m);
                }
            }
        });
    });
    if let Some(m) = chosen {
        doc.set_blend(i, m);
    }
}

fn history_panel(ui: &mut egui::Ui, ed: &mut ImageEditorState) {
    let Some(doc) = ed.doc_mut() else { return };
    ui.horizontal(|ui| {
        if ui.add_enabled(doc.can_undo(), egui::Button::new("↶ Undo")).clicked() {
            doc.undo();
        }
        if ui.add_enabled(doc.can_redo(), egui::Button::new("↷ Redo")).clicked() {
            doc.redo();
        }
    });
    let (labels, cur) = doc.history_list();
    let mut jump: Option<usize> = None;
    egui::ScrollArea::vertical().id_source("img_history").max_height(200.0).stick_to_bottom(true).show(ui, |ui| {
        if ui.selectable_label(cur == 0, "Original").clicked() {
            jump = Some(0);
        }
        for (k, l) in labels.iter().enumerate() {
            let idx = k + 1;
            let text = if idx > cur { RichText::new(l).weak() } else { RichText::new(l) };
            if ui.selectable_label(idx == cur, text).clicked() {
                jump = Some(idx);
            }
        }
    });
    if let Some(t) = jump {
        doc.history_jump(t);
    }
    ui.weak(format!("{:.1} MB history", doc.history_bytes() as f64 / 1_048_576.0));
}

// =====================================================================
//  Canvas
// =====================================================================

fn ensure_texture(ctx: &egui::Context, doc: &mut ImageDocument) -> TextureHandle {
    let id = Id::new(("img_tex", doc.id));
    let opts = TextureOptions {
        magnification: egui::TextureFilter::Nearest,
        minification: egui::TextureFilter::Linear,
        ..TextureOptions::NEAREST
    };
    let (w, h) = (doc.width as usize, doc.height as usize);
    let existing: Option<TextureHandle> = ctx.data_mut(|d| d.get_temp(id));
    match existing {
        // Same size: update only the dirty rectangle.
        Some(mut t) if t.size() == [w, h] => {
            if let Some(r) = doc.take_upload() {
                let (rw, rh) = (r.width() as usize, r.height() as usize);
                let mut bytes = Vec::with_capacity(rw * rh * 4);
                let comp = doc.composite();
                for y in r.y0..r.y1 {
                    let o = (y as usize * w + r.x0 as usize) * 4;
                    bytes.extend_from_slice(&comp[o..o + rw * 4]);
                }
                t.set_partial([r.x0 as usize, r.y0 as usize], ColorImage::from_rgba_unmultiplied([rw, rh], &bytes), opts);
            }
            t
        }
        // New document, or the size changed (crop / resize / rotate): upload everything.
        _ => {
            doc.take_upload();
            let img = ColorImage::from_rgba_unmultiplied([w, h], doc.composite());
            let t = ctx.load_texture(format!("img_doc_{}", doc.id), img, opts);
            ctx.data_mut(|d| d.insert_temp(id, t.clone()));
            t
        }
    }
}

fn central(ui: &mut egui::Ui, ed: &mut ImageEditorState, modal: bool) {
    let ctx = ui.ctx().clone();

    // Document tabs
    let mut select: Option<usize> = None;
    let mut close: Option<usize> = None;
    let mut new = false;
    ui.horizontal(|ui| {
        for (i, d) in ed.docs.iter().enumerate() {
            let label = format!("{}{}", d.name, if d.modified { " ●" } else { "" });
            if ui.selectable_label(i == ed.active, label).clicked() {
                select = Some(i);
            }
            if ui.small_button("✕").on_hover_text("Close").clicked() {
                close = Some(i);
            }
            ui.add_space(6.0);
        }
        if ui.button("＋").on_hover_text("New image").clicked() {
            new = true;
        }
    });
    if !modal {
        if let Some(i) = select {
            ed.drag = Drag::None;
            ed.active = i;
        }
        if let Some(i) = close {
            ed.drag = Drag::None;
            request_close(ed, i);
        }
        if new {
            ed.open_dialog(Dialog::New);
        }
    }

    if ed.docs.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.28);
            ui.heading("Image editor");
            ui.label("Create a new image or open an existing one to start.");
            ui.add_space(12.0);
            if ui.add_sized([220.0, 40.0], egui::Button::new("＋  New image")).clicked() {
                ed.open_dialog(Dialog::New);
            }
            ui.add_space(6.0);
            if ui.add_sized([220.0, 40.0], egui::Button::new("📂  Open image")).clicked() {
                ed.open_dialog(Dialog::Open);
            }
            ui.add_space(14.0);
            ui.weak("Tip: you can also drag & drop image files into this window.");
            ui.weak("Press F1 any time for shortcuts and tips.");
        });
        return;
    }
    ed.active = ed.active.min(ed.docs.len() - 1);

    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_gray(34));
    let center = [rect.center().x, rect.center().y];
    let size = {
        let d = &ed.docs[ed.active];
        [d.width as f32, d.height as f32]
    };
    if ed.docs[ed.active].fit_pending && rect.width() > 40.0 {
        let d = &mut ed.docs[ed.active];
        d.view.fit([rect.width(), rect.height()], size);
        d.fit_pending = false;
    }

    // Pan & zoom
    let space = ctx.input(|i| i.key_down(Key::Space));
    if !modal {
        let view = &mut ed.docs[ed.active].view;
        if resp.dragged_by(PointerButton::Middle) || (space && resp.dragged_by(PointerButton::Primary)) {
            let dl = resp.drag_delta();
            view.pan[0] += dl.x;
            view.pan[1] += dl.y;
        }
        if resp.hovered() {
            let sc = ctx.input(|i| i.raw_scroll_delta.y);
            if sc != 0.0 {
                let a = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(rect.center());
                view.zoom_at([a.x, a.y], center, size, (sc * 0.0015).exp());
            }
        }
    }
    let view = ed.docs[ed.active].view;
    let to_canvas = |p: Pos2| view.screen_to_canvas([p.x, p.y], center, size);

    // Pointer events (every event of the frame, so fast strokes stay smooth)
    let events = if modal { Vec::new() } else { ctx.input(|i| i.events.clone()) };
    let layer = ui.layer_id();
    for ev in &events {
        match ev {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers, .. } => {
                if !space && rect.contains(*pos) && ctx.layer_id_at(*pos) == Some(layer) {
                    let c = to_canvas(*pos);
                    ed.pointer_down(c[0], c[1], Mods { shift: modifiers.shift, alt: modifiers.alt, ctrl: modifiers.command });
                    if matches!(
                        ed.tool,
                        Tool::Brush | Tool::Fill | Tool::Line | Tool::Rect | Tool::Ellipse | Tool::Gradient | Tool::Text
                    ) {
                        ed.push_recent();
                    }
                }
            }
            // Right click = quick color picker
            Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, .. } => {
                if rect.contains(*pos) && ctx.layer_id_at(*pos) == Some(layer) {
                    let c = to_canvas(*pos);
                    let (ix, iy) = (c[0].floor() as i32, c[1].floor() as i32);
                    let picked = ed.doc_mut().and_then(|d| tools::eyedrop(d, ix, iy, true));
                    if let Some(col) = picked {
                        ed.fg = col;
                        ed.status = "Picked color (right-click)".into();
                    }
                }
            }
            Event::PointerMoved(pos) => {
                if !matches!(ed.drag, Drag::None) {
                    let c = to_canvas(*pos);
                    ed.pointer_move(c[0], c[1]);
                }
            }
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. } => {
                if !matches!(ed.drag, Drag::None) {
                    let c = to_canvas(*pos);
                    ed.pointer_up(c[0], c[1]);
                }
            }
            _ => {}
        }
    }
    if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) {
        let c = to_canvas(p);
        ed.cursor = if rect.contains(p) { Some((c[0], c[1])) } else { None };
    }
    if !matches!(ed.drag, Drag::None) && !ctx.input(|i| i.pointer.primary_down()) {
        let (cx, cy) = ed.cursor.unwrap_or((0.0, 0.0));
        ed.pointer_up(cx, cy);
    }
    if resp.hovered() && !modal {
        ctx.set_cursor_icon(if space {
            CursorIcon::Grab
        } else {
            match ed.tool {
                Tool::Text => CursorIcon::Text,
                Tool::Move => CursorIcon::Move,
                _ => CursorIcon::Crosshair,
            }
        });
    }

    // Composite (dirty rect only) + texture upload (dirty rect only)
    let tex = {
        let d = &mut ed.docs[ed.active];
        d.refresh();
        ensure_texture(&ctx, d)
    };
    let doc = &ed.docs[ed.active];
    draw_canvas(&painter, rect, &tex, &view, center, size);
    draw_selection(&painter, doc, &view, center, size);
    draw_previews(&painter, ed, &view, center, size);
    if matches!(ed.tool, Tool::Brush | Tool::Eraser) && !space && !modal && resp.hovered() {
        if let Some((x, y)) = ed.cursor {
            let s = view.canvas_to_screen([x, y], center, size);
            let r = (ed.brush.size * 0.5 * view.zoom).max(2.0);
            painter.circle_stroke(pos2(s[0], s[1]), r, Stroke::new(1.0_f32, Color32::WHITE));
            painter.circle_stroke(pos2(s[0], s[1]), r + 1.0, Stroke::new(1.0_f32, Color32::from_black_alpha(160)));
        }
    }
}

fn sp(view: &View, p: (f32, f32), center: [f32; 2], size: [f32; 2]) -> Pos2 {
    let s = view.canvas_to_screen([p.0, p.1], center, size);
    pos2(s[0], s[1])
}

fn draw_canvas(p: &egui::Painter, rect: Rect, tex: &TextureHandle, view: &View, center: [f32; 2], size: [f32; 2]) {
    let tl = view.canvas_to_screen([0.0, 0.0], center, size);
    let br = view.canvas_to_screen(size, center, size);
    let cr = Rect::from_min_max(pos2(tl[0], tl[1]), pos2(br[0], br[1]));
    let vis = cr.intersect(rect);
    if vis.width() <= 0.0 || vis.height() <= 0.0 {
        return;
    }
    // Transparency checkerboard: one rect + one mesh of the dark squares (fixed screen size)
    p.rect_filled(vis, 0.0, Color32::from_gray(205));
    let sq = 12.0_f32;
    let mut m = egui::Mesh::default();
    let ix0 = ((vis.min.x - cr.min.x) / sq).floor() as i32;
    let iy0 = ((vis.min.y - cr.min.y) / sq).floor() as i32;
    let ix1 = ((vis.max.x - cr.min.x) / sq).ceil() as i32;
    let iy1 = ((vis.max.y - cr.min.y) / sq).ceil() as i32;
    for iy in iy0..iy1 {
        for ix in ix0..ix1 {
            if (ix + iy).rem_euclid(2) == 1 {
                let r = Rect::from_min_size(pos2(cr.min.x + ix as f32 * sq, cr.min.y + iy as f32 * sq), vec2(sq, sq))
                    .intersect(vis);
                if r.width() > 0.0 && r.height() > 0.0 {
                    m.add_colored_rect(r, Color32::from_gray(150));
                }
            }
        }
    }
    p.add(Shape::mesh(m));

    let uv = Rect::from_min_max(
        pos2((vis.min.x - cr.min.x) / cr.width(), (vis.min.y - cr.min.y) / cr.height()),
        pos2((vis.max.x - cr.min.x) / cr.width(), (vis.max.y - cr.min.y) / cr.height()),
    );
    p.image(tex.id(), vis, uv, Color32::WHITE);
    p.rect_stroke(cr, 0.0, Stroke::new(1.0_f32, Color32::from_gray(90)));

    // Pixel grid at high zoom
    if view.zoom >= 8.0 {
        let a = view.screen_to_canvas([vis.min.x, vis.min.y], center, size);
        let b = view.screen_to_canvas([vis.max.x, vis.max.y], center, size);
        let st = Stroke::new(1.0_f32, Color32::from_black_alpha(45));
        for x in (a[0].floor().max(0.0) as i32)..=(b[0].ceil().min(size[0]) as i32) {
            let sx = view.canvas_to_screen([x as f32, 0.0], center, size)[0];
            p.line_segment([pos2(sx, vis.min.y), pos2(sx, vis.max.y)], st);
        }
        for y in (a[1].floor().max(0.0) as i32)..=(b[1].ceil().min(size[1]) as i32) {
            let sy = view.canvas_to_screen([0.0, y as f32], center, size)[1];
            p.line_segment([pos2(vis.min.x, sy), pos2(vis.max.x, sy)], st);
        }
    }
}

fn ellipse_pts(r: Rect) -> Vec<Pos2> {
    let (c, rx, ry) = (r.center(), r.width() * 0.5, r.height() * 0.5);
    (0..=64)
        .map(|i| {
            let t = i as f32 / 64.0 * std::f32::consts::TAU;
            pos2(c.x + rx * t.cos(), c.y + ry * t.sin())
        })
        .collect()
}

fn rect_pts(r: Rect) -> Vec<Pos2> {
    vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()]
}

fn draw_dashed(p: &egui::Painter, pts: Vec<Pos2>) {
    p.add(Shape::line(pts.clone(), Stroke::new(1.0_f32, Color32::WHITE)));
    p.extend(Shape::dashed_line(&pts, Stroke::new(1.0_f32, Color32::BLACK), 5.0, 5.0));
}

fn draw_selection(p: &egui::Painter, doc: &ImageDocument, view: &View, center: [f32; 2], size: [f32; 2]) {
    let Some(sel) = &doc.selection else { return };
    let b = sel.bounds;
    let a = sp(view, (b.x0 as f32, b.y0 as f32), center, size);
    let c = sp(view, (b.x1 as f32, b.y1 as f32), center, size);
    let r = Rect::from_min_max(a, c);
    draw_dashed(p, if sel.shape == SelShape::Ellipse { ellipse_pts(r) } else { rect_pts(r) });
}

fn draw_previews(p: &egui::Painter, ed: &ImageEditorState, view: &View, center: [f32; 2], size: [f32; 2]) {
    let fg = Color32::from_rgb(ed.fg[0], ed.fg[1], ed.fg[2]);
    match &ed.drag {
        Drag::Shape { start, cur, mods } => {
            let (a, b) = match ed.tool {
                Tool::Line => (*start, constrain(*start, *cur, mods.shift, true)),
                Tool::Rect | Tool::Ellipse => (*start, constrain(*start, *cur, mods.shift, false)),
                _ => (*start, *cur),
            };
            let (pa, pb) = (sp(view, a, center, size), sp(view, b, center, size));
            match ed.tool {
                Tool::Line | Tool::Gradient => {
                    p.line_segment([pa, pb], Stroke::new(2.0_f32, Color32::BLACK));
                    p.line_segment([pa, pb], Stroke::new(1.0_f32, fg));
                    p.circle_filled(pa, 3.0, Color32::WHITE);
                    p.circle_filled(pb, 3.0, fg);
                }
                Tool::Ellipse | Tool::SelectEllipse => draw_dashed(p, ellipse_pts(Rect::from_two_pos(pa, pb))),
                Tool::Move => {
                    if let Some(d) = ed.doc() {
                        let off = (cur.0 - start.0, cur.1 - start.1);
                        let r = d.selection.as_ref().map_or(d.full_rect(), |s| s.bounds);
                        let a = sp(view, (r.x0 as f32 + off.0, r.y0 as f32 + off.1), center, size);
                        let c = sp(view, (r.x1 as f32 + off.0, r.y1 as f32 + off.1), center, size);
                        draw_dashed(p, rect_pts(Rect::from_min_max(a, c)));
                    }
                }
                _ => draw_dashed(p, rect_pts(Rect::from_two_pos(pa, pb))),
            }
        }
        Drag::Lasso(pts, _) => {
            let mut v: Vec<Pos2> = pts.iter().map(|q| sp(view, *q, center, size)).collect();
            if let Some(f) = v.first().copied() {
                v.push(f);
            }
            if v.len() >= 2 {
                draw_dashed(p, v);
            }
        }
        _ => {}
    }
}

// =====================================================================
//  Dialogs
// =====================================================================

fn dialogs(ctx: &egui::Context, ed: &mut ImageEditorState) {
    match ed.dlg {
        Dialog::None => {}
        Dialog::New => dlg_new(ctx, ed),
        Dialog::Open => dlg_files(ctx, ed, false),
        Dialog::SaveAs => dlg_files(ctx, ed, true),
        Dialog::Resize => dlg_resize(ctx, ed),
        Dialog::Filter { kind, live, .. } => dlg_filter(ctx, ed, kind, live),
        Dialog::CloseConfirm(i) => dlg_close(ctx, ed, i),
        Dialog::Help => dlg_help(ctx, ed),
    }
}

fn centered(title: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string())
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
}

fn dlg_new(ctx: &egui::Context, ed: &mut ImageEditorState) {
    let mut create = false;
    let mut cancel = false;
    centered("New image").show(ctx, |ui| {
        ui.label("Quick sizes");
        ui.horizontal_wrapped(|ui| {
            for (label, w, h) in [
                ("512 × 512", 512u32, 512u32),
                ("1024 × 1024", 1024, 1024),
                ("2048 × 2048", 2048, 2048),
                ("4096 × 4096", 4096, 4096),
                ("1920 × 1080", 1920, 1080),
                ("1280 × 720", 1280, 720),
            ] {
                if ui.button(label).clicked() {
                    ed.new_w = w;
                    ed.new_h = h;
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Width");
            ui.add(egui::DragValue::new(&mut ed.new_w).clamp_range(1..=4096));
            ui.label("Height");
            ui.add(egui::DragValue::new(&mut ed.new_h).clamp_range(1..=4096));
            ui.label("px");
        });
        ui.horizontal(|ui| {
            ui.label("Background");
            for (i, n) in ["White", "Black", "Transparent"].iter().enumerate() {
                ui.selectable_value(&mut ed.new_bg, i, *n);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Create").strong()).clicked() {
                create = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if create {
        let bg = [[255, 255, 255, 255], [0, 0, 0, 255], [0, 0, 0, 0]][ed.new_bg.min(2)];
        let (w, h) = (ed.new_w, ed.new_h);
        if let Err(e) = ed.new_doc(w, h, bg) {
            ed.status = e;
        }
        ed.dlg = Dialog::None;
    } else if cancel {
        ed.dlg = Dialog::None;
    }
}

fn places() -> Vec<(&'static str, PathBuf)> {
    let mut v: Vec<(&'static str, PathBuf)> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        v.push(("Project", cwd));
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let home = PathBuf::from(home);
        for (label, sub) in [("Desktop", "Desktop"), ("Pictures", "Pictures"), ("Documents", "Documents"), ("Downloads", "Downloads")] {
            let p = home.join(sub);
            if p.is_dir() {
                v.push((label, p));
            }
        }
        v.insert(0, ("Home", home));
    }
    v
}

fn dlg_files(ctx: &egui::Context, ed: &mut ImageEditorState, save: bool) {
    let mut action: Option<PathBuf> = None;
    let mut cancel = false;
    let mut nav: Option<PathBuf> = None;
    let mut up = false;
    let mut sel_file: Option<String> = None;

    egui::Window::new(if save { "Save image" } else { "Open image" })
        .collapsible(false)
        .resizable(true)
        .default_width(540.0)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Go to:");
                for (label, p) in places() {
                    if ui.small_button(label).clicked() {
                        nav = Some(p);
                    }
                }
                for d in ed.browser.drives.iter() {
                    if ui.small_button(d.as_str()).clicked() {
                        nav = Some(PathBuf::from(d));
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("⬆ Up").on_hover_text("Parent folder").clicked() {
                    up = true;
                }
                let r = ui.add(egui::TextEdit::singleline(&mut ed.browser.dir_text).desired_width(ui.available_width()));
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let p = PathBuf::from(ed.browser.dir_text.trim());
                    if p.is_dir() {
                        nav = Some(p);
                    } else {
                        ed.browser.error = Some("That folder does not exist".into());
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                if let Some(e) = &ed.browser.error {
                    ui.colored_label(Color32::LIGHT_RED, e.as_str());
                }
                if ed.browser.entries.is_empty() && ed.browser.error.is_none() {
                    ui.weak("No folders or images (png, jpg, bmp, tga) here");
                }
                for (name, is_dir) in ed.browser.entries.iter() {
                    let selected = !*is_dir && *name == ed.browser.file_name;
                    let label = if *is_dir { format!("📁 {name}") } else { format!("🖼 {name}") };
                    let r = ui.selectable_label(selected, label);
                    if r.clicked() {
                        if *is_dir {
                            nav = Some(ed.browser.dir.join(name));
                        } else {
                            sel_file = Some(name.clone());
                        }
                    }
                    if r.double_clicked() && !*is_dir && !save {
                        action = Some(ed.browser.dir.join(name));
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("File name");
                ui.add(egui::TextEdit::singleline(&mut ed.browser.file_name).desired_width(260.0));
                let ok = !ed.browser.file_name.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new(if save { "💾 Save" } else { "📂 Open" })).clicked() {
                    action = Some(ed.browser.dir.join(ed.browser.file_name.trim()));
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
            if save {
                let p = ed.browser.dir.join(ed.browser.file_name.trim());
                if !ed.browser.file_name.trim().is_empty() && p.exists() {
                    ui.colored_label(Color32::YELLOW, "A file with this name already exists and will be replaced.");
                }
                ui.weak("The format follows the extension: .png  .jpg  .bmp  .tga (layers are flattened)");
            }
        });

    if let Some(f) = sel_file {
        ed.browser.file_name = f;
    }
    if up {
        ed.browser.up();
    }
    if let Some(p) = nav {
        ed.browser.go(p);
    }
    if cancel {
        ed.dlg = Dialog::None;
    } else if let Some(p) = action {
        let s = p.to_string_lossy().into_owned();
        let res = if save { ed.save_active(&s) } else { ed.open_path(&s) };
        match res {
            Ok(()) => {
                ed.dlg = Dialog::None;
                if save {
                    ed.browser.refresh();
                }
            }
            Err(e) => {
                ed.browser.error = Some(e.clone());
                ed.status = e;
            }
        }
    }
}

fn dlg_resize(ctx: &egui::Context, ed: &mut ImageEditorState) {
    let (ow, oh) = ed.doc().map_or((1, 1), |d| (d.width, d.height));
    let mut apply = false;
    let mut cancel = false;
    centered("Resize image").show(ctx, |ui| {
        ui.label(format!("Current size: {ow} × {oh} px"));
        ui.horizontal(|ui| {
            ui.label("Width");
            let a = ui.add(egui::DragValue::new(&mut ed.resize_w).clamp_range(1..=4096));
            ui.label("Height");
            let b = ui.add(egui::DragValue::new(&mut ed.resize_h).clamp_range(1..=4096));
            if ed.resize_lock {
                if a.changed() {
                    ed.resize_h = ((ed.resize_w as f32) * oh as f32 / ow as f32).round().clamp(1.0, 4096.0) as u32;
                } else if b.changed() {
                    ed.resize_w = ((ed.resize_h as f32) * ow as f32 / oh as f32).round().clamp(1.0, 4096.0) as u32;
                }
            }
            ui.label("px");
        });
        ui.checkbox(&mut ed.resize_lock, "Keep proportions");
        ui.horizontal(|ui| {
            for pct in [25u32, 50, 75, 150, 200] {
                if ui.small_button(format!("{pct}%")).clicked() {
                    ed.resize_w = (ow * pct / 100).clamp(1, 4096);
                    ed.resize_h = (oh * pct / 100).clamp(1, 4096);
                }
            }
        });
        ui.weak("All layers are resized. The undo steps of this image are cleared,");
        ui.weak("but Edit → Undo canvas change can bring the old size back once.");
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Resize").strong()).clicked() {
                apply = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if apply {
        let (w, h) = (ed.resize_w, ed.resize_h);
        ed.dlg = Dialog::None;
        ed.canvas_op(CanvasOp::Resize(w, h));
    } else if cancel {
        ed.dlg = Dialog::None;
    }
}

fn dlg_filter(ctx: &egui::Context, ed: &mut ImageEditorState, kind: FilterKind, live: bool) {
    let mut changed = false;
    let mut live_v = live;
    let mut ok = false;
    let mut cancel = false;
    let mut preview_btn = false;

    egui::Window::new(kind.label())
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::RIGHT_TOP, [-280.0, 90.0])
        .show(ctx, |ui| {
            {
                let f = &mut ed.filter;
                match kind {
                    FilterKind::BrightnessContrast => {
                        changed |= ui.add(egui::Slider::new(&mut f.brightness, -1.0..=1.0).text("Brightness")).changed();
                        changed |= ui.add(egui::Slider::new(&mut f.contrast, -1.0..=1.0).text("Contrast")).changed();
                    }
                    FilterKind::HueSaturation => {
                        changed |= ui.add(egui::Slider::new(&mut f.hue, -180.0..=180.0).text("Hue °")).changed();
                        changed |= ui.add(egui::Slider::new(&mut f.saturation, -1.0..=1.0).text("Saturation")).changed();
                        changed |= ui.add(egui::Slider::new(&mut f.lightness, -1.0..=1.0).text("Lightness")).changed();
                    }
                    FilterKind::GaussianBlur => {
                        changed |= ui.add(egui::Slider::new(&mut f.blur, 0.5..=64.0).text("Radius")).changed();
                    }
                    FilterKind::BoxBlur => {
                        changed |= ui.add(egui::Slider::new(&mut f.box_radius, 1..=64).text("Radius")).changed();
                    }
                    FilterKind::Sharpen => {
                        changed |= ui.add(egui::Slider::new(&mut f.sharpen, 0.0..=5.0).text("Amount")).changed();
                        changed |= ui.add(egui::Slider::new(&mut f.sharpen_radius, 0.5..=8.0).text("Radius")).changed();
                    }
                    FilterKind::Threshold => {
                        changed |= ui.add(egui::Slider::new(&mut f.threshold, 0..=255).text("Level")).changed();
                    }
                    FilterKind::Posterize => {
                        changed |= ui.add(egui::Slider::new(&mut f.posterize, 2..=16).text("Levels")).changed();
                    }
                    FilterKind::Pixelate => {
                        changed |= ui.add(egui::Slider::new(&mut f.pixel, 2..=128).text("Block size")).changed();
                    }
                    FilterKind::Noise => {
                        changed |= ui.add(egui::Slider::new(&mut f.noise, 0.0..=1.0).text("Amount")).changed();
                    }
                    FilterKind::Vignette => {
                        changed |= ui.add(egui::Slider::new(&mut f.vignette, 0.0..=1.0).text("Strength")).changed();
                    }
                    _ => {}
                }
            }
            ui.separator();
            ui.checkbox(&mut live_v, "Live preview");
            if !live_v {
                ui.weak("Large image: press Preview to see the result.");
                if ui.button("Preview").clicked() {
                    preview_btn = true;
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(RichText::new("OK").strong()).clicked() {
                    ok = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });

    if live_v != live {
        if let Dialog::Filter { live: l, .. } = &mut ed.dlg {
            *l = live_v;
        }
    }
    if cancel {
        ed.filter_cancel();
    } else if ok {
        ed.filter_commit();
    } else if (changed && live_v) || preview_btn || (live_v && !live) {
        ed.filter_preview();
    }
}

fn dlg_close(ctx: &egui::Context, ed: &mut ImageEditorState, i: usize) {
    if i >= ed.docs.len() {
        ed.dlg = Dialog::None;
        return;
    }
    let name = ed.docs[i].name.clone();
    let has_path = ed.docs[i].path.is_some();
    let mut save = false;
    let mut discard = false;
    let mut cancel = false;
    centered("Unsaved changes").show(ctx, |ui| {
        ui.label(format!("“{name}” has changes that are not saved."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if has_path && ui.button(RichText::new("Save & close").strong()).clicked() {
                save = true;
            }
            if ui.button("Close without saving").clicked() {
                discard = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
        if !has_path {
            ui.weak("To save first, press Cancel and use File → Save as…");
        }
    });
    if save {
        ed.active = i;
        ed.quick_save();
        if !ed.docs[i].modified {
            ed.close_doc(i);
        }
        ed.dlg = Dialog::None;
    } else if discard {
        ed.close_doc(i);
        ed.dlg = Dialog::None;
    } else if cancel {
        ed.dlg = Dialog::None;
    }
}

fn dlg_help(ctx: &egui::Context, ed: &mut ImageEditorState) {
    let mut close = false;
    centered("Shortcuts & tips").show(ctx, |ui| {
        egui::Grid::new("img_help_grid").num_columns(2).spacing([20.0, 4.0]).show(ui, |ui| {
            for (k, d) in [
                ("B / E", "Brush / Eraser"),
                ("G / D", "Paint bucket / Gradient"),
                ("I", "Eyedropper (Alt = background color)"),
                ("Right-click", "Pick a color from the image (any tool)"),
                ("U / R / O", "Line / Rectangle / Ellipse"),
                ("M / N / L", "Rectangle / Ellipse / Lasso selection"),
                ("V", "Move selection or layer"),
                ("T", "Text"),
                ("X", "Swap foreground and background colors"),
                ("Space + drag", "Pan the view (or middle mouse button)"),
                ("Mouse wheel", "Zoom"),
                ("Ctrl+0", "Fit image to window"),
                ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
                ("Ctrl+C / X / V", "Copy / Cut / Paste (as a new layer)"),
                ("Ctrl+A / D", "Select all / Deselect"),
                ("Ctrl+Shift+I", "Invert selection"),
                ("Delete", "Erase the selection"),
                ("Ctrl+S / O / N", "Save / Open / New"),
            ] {
                ui.label(RichText::new(k).strong());
                ui.label(d);
                ui.end_row();
            }
        });
        ui.separator();
        ui.label("• Draw on a selection to paint only inside it. Filters also respect the selection.");
        ui.label("• Use layers to keep parts separate. Drag the opacity slider for see-through layers.");
        ui.label("• Image menu: crop to selection, resize, rotate, flip.");
        ui.label("• 🚀 Use in game sends the image to the engine as a texture (Live link keeps it updated).");
        ui.label("• You can drag image files from your folder straight into this window.");
        ui.separator();
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if close {
        ed.dlg = Dialog::None;
    }
}