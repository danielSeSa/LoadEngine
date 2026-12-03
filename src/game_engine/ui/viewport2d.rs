//! 2D scene view: sprites, tilemaps, grid, selection and mouse editing.
//! Everything is drawn with egui (no GPU renderer needed), only what is visible.

use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, FontId, Key, Mesh, Painter, PointerButton, Pos2, Rect, Sense, Shape,
    Stroke, TextureId,
};
use glam::{Mat4, Vec3};

use crate::game_engine::logic::gui::Drag2D;
use crate::game_engine::logic::{Component, EntityId, GameState, PlayMode, Tool};

const SELECT: Color32 = Color32::from_rgb(255, 150, 40);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sprite,
    Tilemap,
    Shape2D,
    UIPanel,
    UIButton,
    Other,
}

struct Item {
    id: EntityId,
    layer: i32,
    z: f32,
    order: usize,
    world: Mat4,
    kind: Kind,
    /// Sprite half size (local units).
    half: [f32; 2],
    /// Tilemap (width, height, cell size).
    tm: (u32, u32, f32),
}

/// World <-> screen mapping of the 2D camera.
struct V {
    rect: Rect,
    cam: [f32; 2],
    zoom: f32,
}

impl V {
    fn s(&self, x: f32, y: f32) -> Pos2 {
        let c = self.rect.center();
        pos2(c.x + (x - self.cam[0]) * self.zoom, c.y - (y - self.cam[1]) * self.zoom)
    }
    fn w(&self, p: Pos2) -> [f32; 2] {
        let c = self.rect.center();
        [self.cam[0] + (p.x - c.x) / self.zoom, self.cam[1] - (p.y - c.y) / self.zoom]
    }
    /// Screen position of a point given in an object's local space.
    fn sl(&self, m: &Mat4, lx: f32, ly: f32) -> Pos2 {
        let p = m.transform_point3(Vec3::new(lx, ly, 0.0));
        self.s(p.x, p.y)
    }
}

fn tint(c: [f32; 4]) -> Color32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(q(c[0]), q(c[1]), q(c[2]), q(c[3]))
}

fn tile_color(t: u16) -> Color32 {
    let h = (t as u32).wrapping_mul(2654435761);
    Color32::from_rgb(70 + (h & 0x7F) as u8, 70 + ((h >> 8) & 0x7F) as u8, 70 + ((h >> 16) & 0x7F) as u8)
}

fn local_of(world: &Mat4, w: [f32; 2]) -> Option<Vec3> {
    let inv = world.inverse();
    if !inv.is_finite() {
        return None;
    }
    Some(inv.transform_point3(Vec3::new(w[0], w[1], world.w_axis.z)))
}

// =====================================================================
//  Entry point
// =====================================================================

pub fn show(ui: &mut egui::Ui, gs: &mut GameState) {
    let ctx = ui.ctx().clone();
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let (shift, alt, space, dt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt, i.key_down(Key::Space), i.stable_dt));
    gs.fps = 0.92 * gs.fps + 0.08 * (1.0 / dt.max(0.0001));
    let playing = gs.mode != PlayMode::Edit;

    // which tilemap is being painted (if any)
    let paint_target: Option<EntityId> = if !playing && gs.gui.painting {
        gs.selected.filter(|id| {
            gs.scene.get(*id).map_or(false, |e| e.components.iter().any(|c| matches!(c, Component::Tilemap { .. })))
        })
    } else {
        None
    };

    // ---- pan & zoom ----
    {
        let d = resp.drag_delta();
        let pan = resp.dragged_by(PointerButton::Middle)
            || (paint_target.is_none() && resp.dragged_by(PointerButton::Secondary))
            || (space && resp.dragged_by(PointerButton::Primary))
            || (alt && resp.dragged_by(PointerButton::Primary));
        let cam = &mut gs.gui.cam2d;
        if pan {
            cam.pos[0] -= d.x / cam.zoom;
            cam.pos[1] += d.y / cam.zoom;
        }
        if resp.hovered() {
            let sc = ui.input(|i| i.raw_scroll_delta.y);
            if sc != 0.0 {
                if let Some(m) = ui.input(|i| i.pointer.hover_pos()) {
                    let c = rect.center();
                    let before = [cam.pos[0] + (m.x - c.x) / cam.zoom, cam.pos[1] - (m.y - c.y) / cam.zoom];
                    cam.zoom = (cam.zoom * (sc * 0.0015).exp()).clamp(2.0, 1024.0);
                    cam.pos = [before[0] - (m.x - c.x) / cam.zoom, before[1] + (m.y - c.y) / cam.zoom];
                }
            }
        }
    }
    let v = V { rect, cam: gs.gui.cam2d.pos, zoom: gs.gui.cam2d.zoom };

    // ---- drawables ----
    let order = gs.scene.dfs_order();
    let mut items: Vec<Item> = Vec::with_capacity(order.len());
    for (n, (id, _)) in order.iter().enumerate() {
        let Some(e) = gs.scene.get(*id) else { continue };
        if !gs.scene.is_visible(*id) {
            continue;
        }
        let world = gs.scene.world_matrix(*id);
        let mut kind = Kind::Other;
        let mut layer = 0;
        let mut half = [0.5, 0.5];
        let mut tm = (0, 0, 1.0);
        for c in &e.components {
            match c {
                Component::Sprite { size, layer: l, .. } => {
                    kind = Kind::Sprite;
                    layer = *l;
                    half = [size[0] * 0.5, size[1] * 0.5];
                }
                Component::Tilemap { width, height, cell, layer: l, .. } => {
                    kind = Kind::Tilemap;
                    layer = *l;
                    tm = (*width, *height, cell.max(0.001));
                }
                Component::Shape2D { size, .. } => {
                    kind = Kind::Shape2D;
                    half = [size[0] * 0.5, size[1] * 0.5];
                }
                Component::UIPanel { size, .. } => {
                    kind = Kind::UIPanel;
                    half = [size[0] * 0.5, size[1] * 0.5];
                }
                Component::UIButton { size, .. } => {
                    kind = Kind::UIButton;
                    half = [size[0] * 0.5, size[1] * 0.5];
                }
                _ => {}
            }
        }
        items.push(Item { id: *id, layer, z: world.w_axis.z, order: n, world, kind, half, tm });
    }
    items.sort_by(|a, b| {
        a.layer
            .cmp(&b.layer)
            .then(a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.order.cmp(&b.order))
    });

    // ---- background + grid ----
    painter.rect_filled(rect, 0.0, Color32::from_gray(38));
    if gs.show_grid {
        draw_grid(&painter, &v);
    }

    // ---- sprites, tilemaps, markers ----
    for it in &items {
        let Some(e) = gs.scene.get(it.id) else { continue };
        match it.kind {
            Kind::Sprite => {
                for c in &e.components {
                    if let Component::Sprite { tex, color, size, cols, rows, frame, fps, flip_x, flip_y, .. } = c {
                        let n = (*cols).max(1) * (*rows).max(1);
                        let idx = if n > 1 {
                            if *fps > 0.0 && gs.mode == PlayMode::Playing {
                                (*frame + (gs.time * *fps) as u32) % n
                            } else {
                                *frame % n
                            }
                        } else {
                            0
                        };
                        let tid = gs.gui.tex(&ctx, &gs.textures, *tex);
                        let (cc, rr) = ((*cols).max(1), (*rows).max(1));
                        let (col, row) = (idx % cc, idx / cc);
                        let mut uv = [
                            col as f32 / cc as f32,
                            row as f32 / rr as f32,
                            (col + 1) as f32 / cc as f32,
                            (row + 1) as f32 / rr as f32,
                        ];
                        if *flip_x {
                            uv.swap(0, 2);
                        }
                        if *flip_y {
                            uv.swap(1, 3);
                        }
                        draw_quad(&painter, &v, &it.world, size[0] * 0.5, size[1] * 0.5, tid, uv, tint(*color));
                    }
                }
            }
            Kind::Tilemap => {
                for c in &e.components {
                    if let Component::Tilemap { tex, cols, rows, width, height, cell, tiles, .. } = c {
                        let tid = gs.gui.tex(&ctx, &gs.textures, *tex);
                        draw_tilemap(
                            &painter,
                            &v,
                            &it.world,
                            tid,
                            (*cols, *rows, *width, *height, cell.max(0.001)),
                            tiles,
                            paint_target == Some(it.id),
                        );
                    }
                }
            }
            Kind::Shape2D => {
                for c in &e.components {
                    if let Component::Shape2D { kind: shape_kind, color, size } = c {
                        let col = tint(*color);
                        match shape_kind {
                            crate::game_engine::logic::ShapeKind2D::Rectangle => {
                                draw_quad(&painter, &v, &it.world, size[0] * 0.5, size[1] * 0.5, None, [0.0; 4], col);
                            }
                            crate::game_engine::logic::ShapeKind2D::Circle => {
                                let center = v.sl(&it.world, 0.0, 0.0);
                                let radius = (size[0].min(size[1]) * 0.5) * v.zoom;
                                painter.circle_filled(center, radius, col);
                            }
                        }
                    }
                }
            }
            Kind::UIPanel => {
                for c in &e.components {
                    if let Component::UIPanel { color, size, border_radius: _ } = c {
                        let col = tint(*color);
                        let hx = size[0] * 0.5;
                        let hy = size[1] * 0.5;
                        let pts = vec![
                            v.sl(&it.world, -hx, -hy),
                            v.sl(&it.world, hx, -hy),
                            v.sl(&it.world, hx, hy),
                            v.sl(&it.world, -hx, hy),
                        ];
                        painter.add(Shape::convex_polygon(pts, col, Stroke::new(1.0, Color32::from_white_alpha(60))));
                    }
                }
            }
            Kind::UIButton => {
                for c in &e.components {
                    if let Component::UIButton { text, bg_color, text_color, size } = c {
                        let bg = tint(*bg_color);
                        let fg = tint(*text_color);
                        let hx = size[0] * 0.5;
                        let hy = size[1] * 0.5;
                        let center = v.sl(&it.world, 0.0, 0.0);

                        draw_quad(&painter, &v, &it.world, hx, hy, None, [0.0; 4], bg);
                        painter.text(center, Align2::CENTER_CENTER, text, FontId::proportional(14.0), fg);
                    }
                }
            }
            Kind::Other => {
                let p = v.s(it.world.w_axis.x, it.world.w_axis.y);
                if rect.contains(p) {
                    painter.circle_filled(p, 3.5, Color32::from_gray(150));
                    painter.text(p + vec2(0.0, -4.0), Align2::CENTER_BOTTOM, e.icon(), FontId::proportional(16.0), Color32::WHITE);
                }
            }
        }
        if gs.gui.show_names {
            let p = v.s(it.world.w_axis.x, it.world.w_axis.y);
            painter.text(p + vec2(0.0, 10.0), Align2::CENTER_TOP, &e.name, FontId::proportional(11.0), Color32::from_gray(210));
        }
    }

    // ---- input ----
    let mouse_pos = resp.hover_pos();
    let mut hover_cell: Option<(usize, i32, i32)> = None;

    if let Some(target) = paint_target {
        // tile painting: left = paint, right = erase
        if let Some(m) = mouse_pos {
            let (l, r) = ui.input(|i| (i.pointer.primary_down(), i.pointer.secondary_down()));
            if let Some(it) = items.iter().find(|it| it.id == target) {
                let (w, h, cell) = it.tm;
                if let Some(lp) = local_of(&it.world, v.w(m)) {
                    let (cx, cy) = ((lp.x / cell).floor() as i32, (lp.y / cell).floor() as i32);
                    if cx >= 0 && cy >= 0 && (cx as u32) < w && (cy as u32) < h {
                        hover_cell = Some((0, cx, cy));
                        if (l || r) && !space && !alt {
                            let value = if l { gs.gui.brush } else { 0 };
                            if let Some(e) = gs.scene.get_mut(target) {
                                for c in e.components.iter_mut() {
                                    if let Component::Tilemap { tiles, width, .. } = c {
                                        let i = cy as usize * *width as usize + cx as usize;
                                        if i < tiles.len() {
                                            tiles[i] = value;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    } else if !playing {
        // pick / drag objects
        let mouse_world = ui.input(|i| i.pointer.interact_pos()).map(|p| v.w(p));
        if resp.clicked_by(PointerButton::Primary) && !space && !alt {
            if let Some(m) = resp.interact_pointer_pos() {
                gs.selected = pick(gs, &items, &v, m);
            }
        }
        if resp.drag_started_by(PointerButton::Primary) && !space && !alt {
            if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                let hit = pick(gs, &items, &v, origin);
                gs.selected = hit;
                if let (Some(id), Some(mw)) = (hit, mouse_world) {
                    gs.gui.drag2d = begin_drag(gs, id, v.w(origin), mw, gs.tool);
                }
            }
        }
        if let Some(d) = gs.gui.drag2d.clone() {
            if resp.dragged_by(PointerButton::Primary) {
                if let Some(mw) = mouse_world {
                    apply_drag(gs, &d, mw, shift);
                }
            }
            if resp.drag_released() || !resp.dragged() {
                gs.gui.drag2d = None;
            }
        }
        if resp.hovered() {
            ctx.set_cursor_icon(if space || alt { CursorIcon::Grab } else { CursorIcon::Default });
        }
    }

    // ---- selection overlay ----
    if !playing {
        if let Some(sel) = gs.selected {
            if let Some(it) = items.iter().find(|it| it.id == sel) {
                draw_selection(&painter, &v, it, gs.tool);
            }
        }
    }
    if let Some((_, cx, cy)) = hover_cell {
        if let Some(target) = paint_target {
            if let Some(it) = items.iter().find(|it| it.id == target) {
                let cell = it.tm.2;
                let q = |x: f32, y: f32| v.sl(&it.world, x * cell, y * cell);
                let pts = vec![
                    q(cx as f32, cy as f32),
                    q(cx as f32 + 1.0, cy as f32),
                    q(cx as f32 + 1.0, cy as f32 + 1.0),
                    q(cx as f32, cy as f32 + 1.0),
                ];
                painter.add(Shape::closed_line(pts, Stroke::new(2.0_f32, Color32::from_rgb(120, 220, 255))));
            }
        }
    }

    // ---- overlay text ----
    let tag = FontId::proportional(12.0);
    let col = Color32::from_rgba_unmultiplied(230, 230, 230, 200);
    painter.text(
        rect.left_top() + vec2(10.0, 8.0),
        Align2::LEFT_TOP,
        format!("2D  •  {:.0} px/unit", v.zoom),
        tag.clone(),
        col,
    );
    let mut hint = String::from("Wheel: zoom · MMB / RMB / Space+drag: pan · F: focus");
    if paint_target.is_some() {
        hint = "Tile painting: LMB paint · RMB erase · MMB pan · pick a tile in the Inspector".to_string();
    }
    painter.text(rect.left_bottom() + vec2(10.0, -8.0), Align2::LEFT_BOTTOM, hint, tag.clone(), col);
    if let Some(m) = mouse_pos {
        let w = v.w(m);
        painter.text(
            rect.right_bottom() + vec2(-10.0, -8.0),
            Align2::RIGHT_BOTTOM,
            format!("x {:.2}   y {:.2}", w[0], w[1]),
            tag.clone(),
            col,
        );
    }
    if playing {
        painter.rect_stroke(rect.shrink(1.5), 0.0, Stroke::new(3.0_f32, Color32::from_rgb(70, 160, 255)));
        let t = if gs.mode == PlayMode::Playing { format!("▶ PLAYING  {:.1}s", gs.time) } else { "⏸ PAUSED".to_string() };
        painter.text(
            pos2(rect.center().x, rect.top() + 12.0),
            Align2::CENTER_TOP,
            t,
            FontId::proportional(15.0),
            Color32::from_rgb(120, 190, 255),
        );
    }
}

// =====================================================================
//  Drawing helpers
// =====================================================================

fn draw_grid(p: &Painter, v: &V) {
    let steps = [0.1_f32, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1000.0];
    let step = steps.iter().copied().find(|s| s * v.zoom >= 24.0).unwrap_or(1000.0);
    let tl = v.w(v.rect.left_top());
    let br = v.w(v.rect.right_bottom());
    let (x0, x1) = (tl[0].min(br[0]), tl[0].max(br[0]));
    let (y0, y1) = (tl[1].min(br[1]), tl[1].max(br[1]));
    let minor = Stroke::new(1.0_f32, Color32::from_white_alpha(10));
    let major = Stroke::new(1.0_f32, Color32::from_white_alpha(22));

    let mut i = (x0 / step).floor() as i64;
    while (i as f32) * step <= x1 {
        let x = i as f32 * step;
        let s = v.s(x, 0.0).x;
        let st = if i % 5 == 0 { major } else { minor };
        p.line_segment([pos2(s, v.rect.top()), pos2(s, v.rect.bottom())], st);
        i += 1;
    }
    let mut j = (y0 / step).floor() as i64;
    while (j as f32) * step <= y1 {
        let y = j as f32 * step;
        let s = v.s(0.0, y).y;
        let st = if j % 5 == 0 { major } else { minor };
        p.line_segment([pos2(v.rect.left(), s), pos2(v.rect.right(), s)], st);
        j += 1;
    }
    // axes
    let o = v.s(0.0, 0.0);
    if o.y >= v.rect.top() && o.y <= v.rect.bottom() {
        p.line_segment(
            [pos2(v.rect.left(), o.y), pos2(v.rect.right(), o.y)],
            Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(235, 75, 75, 150)),
        );
    }
    if o.x >= v.rect.left() && o.x <= v.rect.right() {
        p.line_segment(
            [pos2(o.x, v.rect.top()), pos2(o.x, v.rect.bottom())],
            Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(110, 205, 85, 150)),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_quad(p: &Painter, v: &V, world: &Mat4, hx: f32, hy: f32, tex: Option<TextureId>, uv: [f32; 4], color: Color32) {
    let corners = [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)];
    let pts: Vec<Pos2> = corners.iter().map(|(x, y)| v.sl(world, *x, *y)).collect();
    match tex {
        Some(t) => {
            let mut m = Mesh::with_texture(t);
            // bottom-left, bottom-right, top-right, top-left
            let uvs = [pos2(uv[0], uv[3]), pos2(uv[2], uv[3]), pos2(uv[2], uv[1]), pos2(uv[0], uv[1])];
            for k in 0..4 {
                m.vertices.push(egui::epaint::Vertex { pos: pts[k], uv: uvs[k], color });
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(Shape::mesh(m));
        }
        None => {
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
    }
}

fn draw_tilemap(
    p: &Painter,
    v: &V,
    world: &Mat4,
    tex: Option<TextureId>,
    // (sheet columns, sheet rows, map width, map height, cell size)
    dims: (u32, u32, u32, u32, f32),
    tiles: &[u16],
    show_grid: bool,
) {
    let (cols, rows, w, h, cell) = dims;
    if w == 0 || h == 0 || tiles.len() < (w as usize * h as usize) {
        return;
    }
    let inv = world.inverse();
    if !inv.is_finite() {
        return;
    }
    // visible cell range: transform the four screen corners into the map's local space
    let (mut minx, mut miny, mut maxx, mut maxy) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for sp in [v.rect.left_top(), v.rect.right_top(), v.rect.right_bottom(), v.rect.left_bottom()] {
        let wp = v.w(sp);
        let l = inv.transform_point3(Vec3::new(wp[0], wp[1], world.w_axis.z));
        minx = minx.min(l.x);
        maxx = maxx.max(l.x);
        miny = miny.min(l.y);
        maxy = maxy.max(l.y);
    }
    let cx0 = ((minx / cell).floor() as i32).clamp(0, w as i32);
    let cx1 = ((maxx / cell).ceil() as i32).clamp(0, w as i32);
    let cy0 = ((miny / cell).floor() as i32).clamp(0, h as i32);
    let cy1 = ((maxy / cell).ceil() as i32).clamp(0, h as i32);

    let mut mesh = match tex {
        Some(t) => Mesh::with_texture(t),
        None => Mesh::default(),
    };
    for cy in cy0..cy1 {
        for cx in cx0..cx1 {
            let t = tiles[cy as usize * w as usize + cx as usize];
            if t == 0 {
                continue;
            }
            let (x0, y0, x1, y1) = (cx as f32 * cell, cy as f32 * cell, (cx + 1) as f32 * cell, (cy + 1) as f32 * cell);
            let q = [v.sl(world, x0, y0), v.sl(world, x1, y0), v.sl(world, x1, y1), v.sl(world, x0, y1)];
            let i = (t - 1) as u32;
            let (col, row) = (i % cols.max(1), i / cols.max(1));
            let (uvs, color) = if tex.is_some() && row < rows.max(1) {
                let (u0, u1) = (col as f32 / cols as f32, (col + 1) as f32 / cols as f32);
                let (v0, v1) = (row as f32 / rows as f32, (row + 1) as f32 / rows as f32);
                ([pos2(u0, v1), pos2(u1, v1), pos2(u1, v0), pos2(u0, v0)], Color32::WHITE)
            } else {
                ([pos2(0.0, 0.0); 4], tile_color(t))
            };
            let base = mesh.vertices.len() as u32;
            for k in 0..4 {
                mesh.vertices.push(egui::epaint::Vertex { pos: q[k], uv: if tex.is_some() { uvs[k] } else { pos2(0.0, 0.0) }, color });
            }
            mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    if !mesh.is_empty() {
        p.add(Shape::mesh(mesh));
    }

    // map border (+ cell grid while painting)
    let border = vec![
        v.sl(world, 0.0, 0.0),
        v.sl(world, w as f32 * cell, 0.0),
        v.sl(world, w as f32 * cell, h as f32 * cell),
        v.sl(world, 0.0, h as f32 * cell),
    ];
    p.add(Shape::closed_line(border, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(120, 220, 255, 90))));
    if show_grid && cell * v.zoom >= 8.0 {
        let st = Stroke::new(1.0_f32, Color32::from_white_alpha(18));
        for cx in cx0..=cx1 {
            let x = cx as f32 * cell;
            p.line_segment([v.sl(world, x, cy0 as f32 * cell), v.sl(world, x, cy1 as f32 * cell)], st);
        }
        for cy in cy0..=cy1 {
            let y = cy as f32 * cell;
            p.line_segment([v.sl(world, cx0 as f32 * cell, y), v.sl(world, cx1 as f32 * cell, y)], st);
        }
    }
}

fn draw_selection(p: &Painter, v: &V, it: &Item, tool: Tool) {
    let center = v.s(it.world.w_axis.x, it.world.w_axis.y);
    let outline: Vec<Pos2> = match it.kind {
        Kind::Sprite | Kind::Shape2D | Kind::UIPanel | Kind::UIButton => {
            let (hx, hy) = (it.half[0], it.half[1]);
            vec![
                v.sl(&it.world, -hx, -hy),
                v.sl(&it.world, hx, -hy),
                v.sl(&it.world, hx, hy),
                v.sl(&it.world, -hx, hy),
            ]
        }
        Kind::Tilemap => {
            let (w, h, c) = it.tm;
            vec![
                v.sl(&it.world, 0.0, 0.0),
                v.sl(&it.world, w as f32 * c, 0.0),
                v.sl(&it.world, w as f32 * c, h as f32 * c),
                v.sl(&it.world, 0.0, h as f32 * c),
            ]
        }
        Kind::Other => Vec::new(),
    };
    if outline.is_empty() {
        p.circle_stroke(center, 14.0, Stroke::new(2.0_f32, SELECT));
    } else {
        p.add(Shape::closed_line(outline.clone(), Stroke::new(2.0_f32, SELECT)));
        for c in &outline {
            p.rect_filled(Rect::from_center_size(*c, vec2(7.0, 7.0)), 1.0, SELECT);
        }
    }
    match tool {
        Tool::Move | Tool::Select => {
            p.line_segment([center, center + vec2(46.0, 0.0)], Stroke::new(2.5_f32, Color32::from_rgb(235, 75, 75)));
            p.line_segment([center, center + vec2(0.0, -46.0)], Stroke::new(2.5_f32, Color32::from_rgb(110, 205, 85)));
        }
        Tool::Rotate => {
            p.circle_stroke(center, 44.0, Stroke::new(2.0_f32, Color32::from_rgb(75, 125, 245)));
        }
        Tool::Scale => {
            p.rect_stroke(Rect::from_center_size(center, vec2(60.0, 60.0)), 0.0, Stroke::new(1.5_f32, Color32::from_rgb(240, 200, 70)));
        }
    }
    p.circle_filled(center, 4.0, Color32::WHITE);
}

// =====================================================================
//  Picking and dragging
// =====================================================================

fn pick(gs: &GameState, items: &[Item], v: &V, mouse: Pos2) -> Option<EntityId> {
    let w = v.w(mouse);
    for it in items.iter().rev() {
        match it.kind {
            Kind::Sprite => {
                if let Some(l) = local_of(&it.world, w) {
                    if l.x.abs() <= it.half[0] && l.y.abs() <= it.half[1] {
                        return Some(it.id);
                    }
                }
            }
            Kind::Tilemap => {
                let (tw, th, cell) = it.tm;
                if let Some(l) = local_of(&it.world, w) {
                    let (cx, cy) = ((l.x / cell).floor() as i32, (l.y / cell).floor() as i32);
                    if cx >= 0 && cy >= 0 && (cx as u32) < tw && (cy as u32) < th {
                        let filled = gs.scene.get(it.id).map_or(false, |e| {
                            e.components.iter().any(|c| match c {
                                Component::Tilemap { tiles, width, .. } => {
                                    tiles.get(cy as usize * *width as usize + cx as usize).copied().unwrap_or(0) != 0
                                }
                                _ => false,
                            })
                        });
                        if filled {
                            return Some(it.id);
                        }
                    }
                }
            }
            Kind::Other => {
                let p = v.s(it.world.w_axis.x, it.world.w_axis.y);
                if (p - mouse).length() <= 14.0 {
                    return Some(it.id);
                }
            }
            Kind::Shape2D | Kind::UIPanel | Kind::UIButton => {
                if let Some(l) = local_of(&it.world, w) {
                    if l.x.abs() <= it.half[0] && l.y.abs() <= it.half[1] {
                        return Some(it.id);
                    }
                }
            }
        }
    }
    None
}

fn begin_drag(gs: &GameState, id: EntityId, start_mouse: [f32; 2], _now: [f32; 2], tool: Tool) -> Option<Drag2D> {
    let e = gs.scene.get(id)?;
    let w = gs.scene.world_matrix(id);
    let pos = w.transform_point3(Vec3::ZERO);
    let kind = match tool {
        Tool::Rotate => 1,
        Tool::Scale => 2,
        _ => 0,
    };
    let (dx, dy) = (start_mouse[0] - pos.x, start_mouse[1] - pos.y);
    Some(Drag2D {
        id,
        kind,
        start_mouse,
        start_world: [pos.x, pos.y, pos.z],
        start_rot: e.rot.z,
        start_scale: [e.scale.x, e.scale.y],
        start_angle: dy.atan2(dx),
        start_dist: (dx * dx + dy * dy).sqrt().max(0.001),
    })
}

fn apply_drag(gs: &mut GameState, d: &Drag2D, mouse: [f32; 2], shift: bool) {
    let snap = gs.snap;
    let parent_inv = gs
        .scene
        .get(d.id)
        .and_then(|e| e.parent)
        .map(|p| gs.scene.world_matrix(p).inverse());
    let Some(e) = gs.scene.get_mut(d.id) else { return };
    match d.kind {
        0 => {
            let mut dx = mouse[0] - d.start_mouse[0];
            let mut dy = mouse[1] - d.start_mouse[1];
            if shift {
                if dx.abs() > dy.abs() {
                    dy = 0.0;
                } else {
                    dx = 0.0;
                }
            }
            let mut nx = d.start_world[0] + dx;
            let mut ny = d.start_world[1] + dy;
            if snap {
                nx = (nx / 0.25).round() * 0.25;
                ny = (ny / 0.25).round() * 0.25;
            }
            let local = match parent_inv {
                Some(m) if m.is_finite() => m.transform_point3(Vec3::new(nx, ny, d.start_world[2])),
                _ => Vec3::new(nx, ny, e.pos.z),
            };
            e.pos.x = local.x;
            e.pos.y = local.y;
        }
        1 => {
            let (dx, dy) = (mouse[0] - d.start_world[0], mouse[1] - d.start_world[1]);
            let ang = dy.atan2(dx);
            let mut rz = d.start_rot + (ang - d.start_angle).to_degrees();
            if shift || snap {
                rz = (rz / 15.0).round() * 15.0;
            }
            e.rot.z = rz;
        }
        _ => {
            let (dx, dy) = (mouse[0] - d.start_world[0], mouse[1] - d.start_world[1]);
            let ratio = ((dx * dx + dy * dy).sqrt() / d.start_dist).clamp(0.05, 50.0);
            e.scale.x = d.start_scale[0] * ratio;
            e.scale.y = d.start_scale[1] * ratio;
        }
    }
}