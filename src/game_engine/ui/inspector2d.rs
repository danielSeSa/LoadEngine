//! Inspector panels for the 2D components (Sprite, Tilemap).

use egui::{pos2, vec2, Color32, Rect, Sense, Stroke};

use crate::game_engine::logic::gui::{resize_tiles, GameUi};
use crate::shared::texture::TextureLib;
use crate::game_engine::logic::Component;

fn image_combo(ui: &mut egui::Ui, tex: &mut u32, tex_names: &[(u32, String)], id: (u64, usize, &str)) {
    let cur = if *tex == 0 {
        "(none)".to_string()
    } else {
        tex_names.iter().find(|(i, _)| i == tex).map(|(_, n)| n.clone()).unwrap_or_else(|| "(missing)".into())
    };
    egui::ComboBox::from_id_source(id).selected_text(cur).show_ui(ui, |ui| {
        ui.selectable_value(&mut *tex, 0, "(none)");
        for (tid, name) in tex_names {
            ui.selectable_value(&mut *tex, *tid, name.as_str());
        }
    });
}

pub fn sprite_ui(
    ui: &mut egui::Ui,
    comp: &mut Component,
    tex_names: &[(u32, String)],
    gui: &mut GameUi,
    eid: u64,
    idx: usize,
) {
    let Component::Sprite { tex, color, size, cols, rows, frame, fps, flip_x, flip_y, layer } = comp else { return };
    ui.horizontal(|ui| {
        ui.label("Image");
        image_combo(ui, tex, tex_names, (eid, idx, "sprite_tex"));
    });
    if ui.small_button("📂 Import image…").on_hover_text("Load a PNG/JPG file into the project").clicked() {
        gui.request_import = true;
    }
    ui.horizontal(|ui| {
        ui.label("Tint");
        ui.color_edit_button_rgba_unmultiplied(color);
    });
    ui.horizontal(|ui| {
        ui.label("Size");
        ui.add(egui::DragValue::new(&mut size[0]).speed(0.02).clamp_range(0.01..=1000.0).prefix("W "));
        ui.add(egui::DragValue::new(&mut size[1]).speed(0.02).clamp_range(0.01..=1000.0).prefix("H "));
    });
    ui.horizontal(|ui| {
        ui.checkbox(flip_x, "Flip X");
        ui.checkbox(flip_y, "Flip Y");
    });
    ui.horizontal(|ui| {
        ui.label("Layer");
        ui.add(egui::DragValue::new(layer).speed(0.2));
        ui.weak("higher = in front");
    });
    ui.separator();
    ui.label("Sprite sheet / animation");
    ui.horizontal(|ui| {
        ui.label("Columns");
        ui.add(egui::DragValue::new(&mut *cols).clamp_range(1..=64));
        ui.label("Rows");
        ui.add(egui::DragValue::new(&mut *rows).clamp_range(1..=64));
    });
    let last = (*cols * *rows).max(1) - 1;
    ui.horizontal(|ui| {
        ui.label("Frame");
        ui.add(egui::DragValue::new(&mut *frame).clamp_range(0..=last));
    });
    ui.add(egui::Slider::new(fps, 0.0..=60.0).text("Animation FPS"));
    ui.weak("FPS above 0 plays all frames in Play mode.");
}

#[allow(clippy::too_many_arguments)]
pub fn tilemap_ui(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    comp: &mut Component,
    tex_names: &[(u32, String)],
    gui: &mut GameUi,
    textures: &TextureLib,
    eid: u64,
    idx: usize,
) {
    let Component::Tilemap { tex, cols, rows, width, height, cell, layer, tiles } = comp else { return };

    ui.horizontal(|ui| {
        ui.label("Tileset");
        image_combo(ui, tex, tex_names, (eid, idx, "tile_tex"));
    });
    if ui.small_button("📂 Import image…").clicked() {
        gui.request_import = true;
    }
    ui.horizontal(|ui| {
        ui.label("Sheet");
        ui.add(egui::DragValue::new(&mut *cols).clamp_range(1..=64).prefix("cols "));
        ui.add(egui::DragValue::new(&mut *rows).clamp_range(1..=64).prefix("rows "));
    });
    let (ow, oh) = (*width, *height);
    ui.horizontal(|ui| {
        ui.label("Map");
        ui.add(egui::DragValue::new(&mut *width).clamp_range(1..=512).prefix("w "));
        ui.add(egui::DragValue::new(&mut *height).clamp_range(1..=512).prefix("h "));
    });
    if (*width, *height) != (ow, oh) || tiles.len() != *width as usize * *height as usize {
        *tiles = resize_tiles(tiles, ow, oh, *width, *height);
    }
    ui.horizontal(|ui| {
        ui.label("Tile size");
        ui.add(egui::DragValue::new(&mut *cell).speed(0.01).clamp_range(0.05..=100.0));
        ui.label("Layer");
        ui.add(egui::DragValue::new(layer).speed(0.2));
    });
    ui.separator();

    let r = ui.toggle_value(&mut gui.painting, "🖌 Paint tiles in the viewport");
    r.on_hover_text("Left mouse paints, right mouse erases");

    // tile picker
    let n = (*cols * *rows).max(1);
    let tid = gui.tex(ctx, textures, *tex);
    let (tw, th) = textures.get(*tex).map(|t| (t.w as f32, t.h as f32)).unwrap_or((*cols as f32, *rows as f32));
    let w_px = ui.available_width().min(260.0).max(120.0);
    let h_px = (w_px * th / tw.max(1.0)).clamp(24.0, 420.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w_px, h_px), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, Color32::from_gray(25));
    let (cw, ch) = (rect.width() / *cols as f32, rect.height() / *rows as f32);
    if let Some(t) = tid {
        p.image(t, rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        for i in 0..n {
            let (c, r) = (i % *cols, i / *cols);
            let cr = Rect::from_min_size(pos2(rect.left() + c as f32 * cw, rect.top() + r as f32 * ch), vec2(cw, ch));
            let h = ((i + 1) as u32).wrapping_mul(2654435761);
            p.rect_filled(
                cr.shrink(1.0),
                0.0,
                Color32::from_rgb(70 + (h & 0x7F) as u8, 70 + ((h >> 8) & 0x7F) as u8, 70 + ((h >> 16) & 0x7F) as u8),
            );
        }
    }
    let grid = Stroke::new(1.0_f32, Color32::from_white_alpha(40));
    for c in 0..=*cols {
        let x = rect.left() + c as f32 * cw;
        p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], grid);
    }
    for r in 0..=*rows {
        let y = rect.top() + r as f32 * ch;
        p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], grid);
    }
    if gui.brush >= 1 && (gui.brush as u32) <= n {
        let i = gui.brush as u32 - 1;
        let (c, r) = (i % *cols, i / *cols);
        let cr = Rect::from_min_size(pos2(rect.left() + c as f32 * cw, rect.top() + r as f32 * ch), vec2(cw, ch));
        p.rect_stroke(cr, 0.0, Stroke::new(2.5_f32, Color32::from_rgb(255, 150, 40)));
    }
    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let c = (((pos.x - rect.left()) / cw).floor().max(0.0) as u32).min(*cols - 1);
            let r = (((pos.y - rect.top()) / ch).floor().max(0.0) as u32).min(*rows - 1);
            let i = r * *cols + c;
            if i < n {
                gui.brush = (i + 1) as u16;
                gui.painting = true;
            }
        }
    }
    ui.weak(format!("Selected tile: {}   (click a tile above)", gui.brush));
    ui.horizontal(|ui| {
        if ui.small_button("Fill map").clicked() {
            let b = gui.brush;
            tiles.iter_mut().for_each(|t| *t = b);
        }
        if ui.small_button("Clear map").clicked() {
            tiles.iter_mut().for_each(|t| *t = 0);
        }
    });
}
pub fn shape2d_ui(ui: &mut egui::Ui, comp: &mut Component) {
    let Component::Shape2D { kind, color, size } = comp else { return };
    ui.horizontal(|ui| {
        ui.label("Shape Type");
        egui::ComboBox::from_id_source("shape_kind_combo")
            .selected_text(kind.name())
            .show_ui(ui, |ui| {
                ui.selectable_value(kind, crate::game_engine::logic::ShapeKind2D::Rectangle, "Rectangle");
                ui.selectable_value(kind, crate::game_engine::logic::ShapeKind2D::Circle, "Circle");
            });
    });
    ui.horizontal(|ui| {
        ui.label("Color");
        ui.color_edit_button_rgba_unmultiplied(color);
    });
    ui.horizontal(|ui| {
        ui.label("Size");
        ui.add(egui::DragValue::new(&mut size[0]).speed(0.02).clamp_range(0.01..=1000.0).prefix("W "));
        ui.add(egui::DragValue::new(&mut size[1]).speed(0.02).clamp_range(0.01..=1000.0).prefix("H "));
    });
}

pub fn ui_panel_ui(ui: &mut egui::Ui, comp: &mut Component) {
    let Component::UIPanel { color, size, border_radius } = comp else { return };
    ui.horizontal(|ui| {
        ui.label("Panel Color");
        ui.color_edit_button_rgba_unmultiplied(color);
    });
    ui.horizontal(|ui| {
        ui.label("Size");
        ui.add(egui::DragValue::new(&mut size[0]).speed(0.02).clamp_range(0.01..=1000.0).prefix("W "));
        ui.add(egui::DragValue::new(&mut size[1]).speed(0.02).clamp_range(0.01..=1000.0).prefix("H "));
    });
    ui.horizontal(|ui| {
        ui.label("Corner Radius");
        ui.add(egui::DragValue::new(border_radius).speed(0.1).clamp_range(0.0..=100.0));
    });
}

pub fn ui_button_ui(ui: &mut egui::Ui, comp: &mut Component) {
    let Component::UIButton { text, bg_color, text_color, size } = comp else { return };
    ui.horizontal(|ui| {
        ui.label("Button Text");
        ui.text_edit_singleline(text);
    });
    ui.horizontal(|ui| {
        ui.label("Background");
        ui.color_edit_button_rgba_unmultiplied(bg_color);
    });
    ui.horizontal(|ui| {
        ui.label("Text Color");
        ui.color_edit_button_rgba_unmultiplied(text_color);
    });
    ui.horizontal(|ui| {
        ui.label("Size");
        ui.add(egui::DragValue::new(&mut size[0]).speed(0.02).clamp_range(0.01..=1000.0).prefix("W "));
        ui.add(egui::DragValue::new(&mut size[1]).speed(0.02).clamp_range(0.01..=1000.0).prefix("H "));
    });
}