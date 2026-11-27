//! Small vector icons drawn with the painter (no icon font needed) and an icon button.

use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Vertex,
    Edge,
    Face,
    Move,
    Rotate,
    Scale,
    Extrude,
    Inset,
    LoopCut,
    Proportional,
    Snap,
    Cube,
}

/// Square icon button. `active` highlights it, `enabled = false` greys it out.
pub fn button(ui: &mut Ui, icon: Icon, active: bool, enabled: bool, size: f32, tip: &str) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), sense);
    let vis = ui.visuals();
    let hovered = resp.hovered() && enabled;
    let bg = if active {
        Some(vis.selection.bg_fill)
    } else if hovered {
        Some(vis.widgets.hovered.bg_fill)
    } else {
        None
    };
    let fg = if !enabled {
        vis.weak_text_color()
    } else if active {
        Color32::WHITE
    } else {
        vis.widgets.inactive.fg_stroke.color
    };
    let p = ui.painter();
    if let Some(bg) = bg {
        p.rect_filled(rect.shrink(1.0), 5.0, bg);
    }
    draw(p, rect, icon, fg);
    resp.on_hover_text(tip)
}

fn draw(p: &Painter, r: Rect, icon: Icon, col: Color32) {
    let c = r.center();
    let s = r.width().min(r.height()) * 0.5 - 6.0;
    let th = Stroke::new(1.5, col);
    let thin = Stroke::new(1.0, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 150));
    let seg = |a: Pos2, b: Pos2, st: Stroke| {
        p.line_segment([a, b], st);
    };
    let arrow = |tip: Pos2, dir: Vec2| {
        let n = vec2(-dir.y, dir.x);
        p.line_segment([tip, tip - dir * 4.0 + n * 3.0], th);
        p.line_segment([tip, tip - dir * 4.0 - n * 3.0], th);
    };
    let q = Rect::from_center_size(c, vec2(2.0 * s, 2.0 * s));

    match icon {
        Icon::Vertex => {
            p.rect_stroke(q, 0.0, thin);
            for corner in [q.left_top(), q.right_top(), q.left_bottom(), q.right_bottom()] {
                p.circle_filled(corner, 2.2, col);
            }
        }
        Icon::Edge => {
            p.rect_stroke(q, 0.0, thin);
            seg(q.left_bottom(), q.right_bottom(), Stroke::new(2.5, col));
        }
        Icon::Face => {
            p.rect_filled(q, 0.0, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 90));
            p.rect_stroke(q, 0.0, th);
        }
        Icon::Move => {
            seg(c - vec2(s, 0.0), c + vec2(s, 0.0), th);
            seg(c - vec2(0.0, s), c + vec2(0.0, s), th);
            arrow(c + vec2(s, 0.0), vec2(1.0, 0.0));
            arrow(c - vec2(s, 0.0), vec2(-1.0, 0.0));
            arrow(c + vec2(0.0, s), vec2(0.0, 1.0));
            arrow(c - vec2(0.0, s), vec2(0.0, -1.0));
        }
        Icon::Rotate => {
            let mut pts: Vec<Pos2> = Vec::new();
            for i in 0..=14 {
                let a = 0.6f32 + i as f32 * (4.6f32 / 14.0);
                pts.push(c + vec2(a.cos(), a.sin()) * s);
            }
            p.add(Shape::line(pts, th));
            let a: f32 = 0.6 + 4.6;
            arrow(c + vec2(a.cos(), a.sin()) * s, vec2(-a.sin(), a.cos()));
        }
        Icon::Scale => {
            p.rect_stroke(Rect::from_min_size(pos2(c.x - s, c.y), vec2(s, s)), 0.0, th);
            seg(c, pos2(c.x + s, c.y - s), th);
            arrow(pos2(c.x + s, c.y - s), vec2(0.707, -0.707));
        }
        Icon::Extrude => {
            p.rect_stroke(Rect::from_min_size(pos2(c.x - s * 0.8, c.y), vec2(s * 1.6, s)), 0.0, th);
            seg(c, pos2(c.x, c.y - s), th);
            arrow(pos2(c.x, c.y - s), vec2(0.0, -1.0));
        }
        Icon::Inset => {
            p.rect_stroke(q, 0.0, th);
            p.rect_stroke(Rect::from_center_size(c, vec2(s, s)), 0.0, thin);
        }
        Icon::LoopCut => {
            p.rect_stroke(q, 0.0, thin);
            seg(pos2(c.x, q.top()), pos2(c.x, q.bottom()), Stroke::new(2.0, col));
            p.circle_filled(pos2(c.x, q.top()), 2.0, col);
            p.circle_filled(pos2(c.x, q.bottom()), 2.0, col);
        }
        Icon::Proportional => {
            p.circle_stroke(c, s, thin);
            p.circle_stroke(c, s * 0.55, th);
            p.circle_filled(c, 1.8, col);
        }
        Icon::Snap => {
            let pts = vec![
                pos2(c.x - s * 0.6, c.y - s),
                pos2(c.x - s * 0.6, c.y + s * 0.1),
                pos2(c.x - s * 0.3, c.y + s * 0.6),
                pos2(c.x + s * 0.3, c.y + s * 0.6),
                pos2(c.x + s * 0.6, c.y + s * 0.1),
                pos2(c.x + s * 0.6, c.y - s),
            ];
            p.add(Shape::line(pts, Stroke::new(2.0, col)));
        }
        Icon::Cube => {
            let k = 0.87;
            let pts = vec![
                pos2(c.x, c.y - s),
                pos2(c.x + s * k, c.y - s * 0.5),
                pos2(c.x + s * k, c.y + s * 0.5),
                pos2(c.x, c.y + s),
                pos2(c.x - s * k, c.y + s * 0.5),
                pos2(c.x - s * k, c.y - s * 0.5),
            ];
            p.add(Shape::closed_line(pts, th));
            seg(c, pos2(c.x + s * k, c.y - s * 0.5), thin);
            seg(c, pos2(c.x - s * k, c.y - s * 0.5), thin);
            seg(c, pos2(c.x, c.y + s), thin);
        }
    }
}
