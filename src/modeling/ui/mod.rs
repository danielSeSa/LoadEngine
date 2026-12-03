//! Modeling viewport: drawing, picking, hotkeys, context menu and gizmo. `draw` is the workspace entry point.

use std::collections::HashSet;

use egui::{
    pos2, vec2, Align2, Color32, Event, FontId, Key, Modifiers, Painter, PointerButton,
    Pos2, Rect, RichText, Sense, Shape, Stroke,
};
use glam::{Mat4, Vec2, Vec3};

use crate::shared::geometry::ear_clip;
use crate::game_engine::logic::GameState;
use crate::modeling::logic::mesh::{EditMesh, NONE};
use crate::modeling::logic::{dist_seg, Cam, Cmd, Constraint, ModalKind, ModelState, PrimKind, SelMode};
use crate::app::state::{AppState, Workspace};

mod actions;
mod help;
mod icons;
mod menu;
mod panels;

use actions::{Act, MPrefs};

const AXIS_COL: [Color32; 3] = [
    Color32::from_rgb(235, 75, 75),
    Color32::from_rgb(110, 205, 85),
    Color32::from_rgb(75, 125, 245),
];
const ORANGE: Color32 = Color32::from_rgb(255, 150, 40);
const CYAN: Color32 = Color32::from_rgb(90, 200, 255);

fn v2(p: Pos2) -> Vec2 {
    Vec2::new(p.x, p.y)
}
fn p2(v: Vec2) -> Pos2 {
    pos2(v.x, v.y)
}

// =====================================================================
//  Entry
// =====================================================================

pub fn draw(ctx: &egui::Context, app: &mut AppState) {
    let Some(ms) = app.modeling.as_mut() else { return };
    let gs = &mut app.game;
    let mut prefs = MPrefs::load(ctx);
    let mut todo: Vec<Act> = Vec::new();
    let mut leave = false;

    // Keys that work everywhere in this workspace.
    if !ctx.wants_keyboard_input() {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            prefs.help = !prefs.help;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F3)) {
            todo.push(Act::ShowPalette);
        }
    }

    // Layout (same idea as Blender): menu bar on top, status bar at the bottom, tool shelf on the
    // left, properties on the right, and a header that sits right above the viewport.
    if let Some(a) = menu::bar(ctx, ms, &mut prefs) {
        todo.push(a);
    }
    if prefs.status {
        panels::status_bar(ctx, ms, &prefs);
    }
    if prefs.tools {
        panels::shelf(ctx, ms, &mut prefs, &mut todo);
    }
    if prefs.props {
        panels::props(ctx, ms, gs, &mut prefs, &mut todo);
    }
    if panels::header(ctx, ms, &mut prefs) {
        leave = true;
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::none())
        .show(ctx, |ui| {
            if viewport(ui, ms, &*gs, &mut prefs, &mut todo) {
                leave = true;
            }
        });
    help::windows(ctx, ms, &mut prefs, &mut todo);
    add_popup(ctx, &mut prefs, &mut todo);

    if !todo.is_empty() {
        ctx.request_repaint();
    }
    for a in todo {
        if actions::run(a, ms, gs, &mut prefs) {
            leave = true;
        }
    }
    ms.sync(gs);
    prefs.save(ctx);
    if leave {
        // Turns the Game Engine on first if it is off.
        app.enable(Workspace::GameEngine);
    }
}

// =====================================================================
//  Viewport
// =====================================================================

fn run_cmd(ms: &mut ModelState, c: Cmd, mouse: Vec2) {
    match c {
        Cmd::Grab => {
            ms.begin_transform(ModalKind::Grab, mouse);
        }
        Cmd::Rotate => {
            ms.begin_transform(ModalKind::Rotate, mouse);
        }
        Cmd::Scale => {
            ms.begin_transform(ModalKind::Scale, mouse);
        }
        Cmd::Extrude => ms.op_extrude(mouse),
        Cmd::Inset => ms.op_inset(mouse),
        Cmd::Duplicate => ms.op_duplicate(mouse),
    }
}

fn set_view(ms: &mut ModelState, axis: usize, sign: f32) {
    use std::f32::consts::{FRAC_PI_2, PI};
    match (axis, sign > 0.0) {
        (0, true) => {
            ms.cam.yaw = FRAC_PI_2;
            ms.cam.pitch = 0.0;
        }
        (0, false) => {
            ms.cam.yaw = -FRAC_PI_2;
            ms.cam.pitch = 0.0;
        }
        (1, true) => ms.cam.pitch = 1.5,
        (1, false) => ms.cam.pitch = -1.5,
        (2, true) => {
            ms.cam.yaw = 0.0;
            ms.cam.pitch = 0.0;
        }
        _ => {
            ms.cam.yaw = PI;
            ms.cam.pitch = 0.0;
        }
    }
}

struct NavTip {
    pos: Pos2,
    r: f32,
    axis: usize,
    sign: f32,
    depth: f32,
}

fn nav_center(rect: Rect) -> Pos2 {
    pos2(rect.right() - 62.0, rect.top() + 62.0)
}

fn nav_tips(cam: &Cam, rect: Rect) -> Vec<NavTip> {
    let c = nav_center(rect);
    let mut v = Vec::with_capacity(6);
    for axis in 0..3 {
        for sign in [1.0_f32, -1.0] {
            let mut d = Vec3::ZERO;
            d[axis] = sign;
            let t = cam.view.transform_vector3(d);
            v.push(NavTip {
                pos: c + vec2(t.x, -t.y) * 32.0,
                r: if sign > 0.0 { 9.0 } else { 6.0 },
                axis,
                sign,
                depth: t.z,
            });
        }
    }
    v
}

/// خروجی true یعنی کاربر Tab زده و باید به Game Engine برگردیم
fn viewport(ui: &mut egui::Ui, ms: &mut ModelState, gs: &GameState, prefs: &mut MPrefs, todo: &mut Vec<Act>) -> bool {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let ctx = ui.ctx().clone();
    let (alt, shift, ctrl) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift, i.modifiers.command));
    let mut leave = false;

    // ناوبری دوربین
    if ms.modal.is_none() {
        let d = resp.drag_delta();
        if resp.dragged_by(PointerButton::Secondary) || (alt && resp.dragged_by(PointerButton::Primary)) {
            ms.cam.orbit(d.x, d.y);
        }
        if resp.dragged_by(PointerButton::Middle) {
            ms.cam.pan(d.x, d.y);
        }
    }
    if resp.hovered() {
        let sc = ui.input(|i| i.raw_scroll_delta.y);
        if sc != 0.0 {
            if ms.modal.is_some() {
                ms.modal_scroll(sc);
            } else {
                ms.cam.zoom(sc);
            }
        }
    }

    let aspect = (rect.width() / rect.height().max(1.0)).max(0.1);
    let view = ms.cam.view();
    let fov = ms.cam.fov;
    let (proj, ortho_h) = if ms.ortho {
        let h = ms.cam.dist * (fov.to_radians() * 0.5).tan();
        (Mat4::orthographic_rh(-h * aspect, h * aspect, -h, h, 0.01, 4000.0), h)
    } else {
        (Mat4::perspective_rh(fov.to_radians(), aspect, 0.05, 1000.0), 0.0)
    };
    let cam = Cam::new(
        view,
        proj,
        ms.cam.eye(),
        v2(rect.min),
        Vec2::new(rect.width(), rect.height()),
        fov,
        ortho_h,
    );
    let mouse = ui
        .input(|i| i.pointer.latest_pos())
        .map(v2)
        .unwrap_or_else(|| v2(rect.center()));

    if let Some(c) = ms.cmd.take() {
        run_cmd(ms, c, mouse);
    }
    ms.prepare(&cam);

    let typing = ctx.wants_keyboard_input();
    if ms.modal.is_some() {
        modal_input(ui, ms, &cam, mouse, ctrl, &resp, prefs.gizmo_drag);
    } else {
        let mut nav_hit = false;
        if resp.clicked_by(PointerButton::Primary) {
            if let Some(p) = resp.interact_pointer_pos() {
                for t in nav_tips(&cam, rect) {
                    if (t.pos - p).length() <= t.r + 2.0 {
                        set_view(ms, t.axis, t.sign);
                        nav_hit = true;
                        break;
                    }
                }
            }
        }
        let mut gizmo_hit = false;
        if let Some(kind) = prefs.tool {
            if resp.hovered()
                && !alt
                && !ms.mesh.sel_v.is_empty()
                && ui.input(|i| i.pointer.primary_pressed())
            {
                if let Some(c) = gizmo_pick(ms, &cam, kind, mouse) {
                    if ms.begin_transform(kind, mouse) {
                        if let Some(m) = ms.modal.as_mut() {
                            m.constraint = c;
                        }
                        prefs.gizmo_drag = true;
                        gizmo_hit = true;
                    }
                }
            }
        }
        if !typing {
            if resp.hovered() && hotkeys(ui, ms, mouse, prefs) {
                leave = true;
            }
            if resp.drag_started_by(PointerButton::Primary) && !alt && !nav_hit && !gizmo_hit {
                ms.box_start = resp.interact_pointer_pos().map(v2);
            }
            if resp.clicked_by(PointerButton::Primary) && !nav_hit && !gizmo_hit {
                if let Some(p) = resp.interact_pointer_pos() {
                    if alt {
                        ms.pick_loop(v2(p), shift);
                    } else {
                        ms.pick(&cam, v2(p), shift);
                    }
                }
            }
            if resp.drag_released_by(PointerButton::Primary) {
                if let Some(s) = ms.box_start.take() {
                    if (mouse - s).length() > 4.0 {
                        ms.box_select(s.min(mouse), s.max(mouse), shift);
                    }
                }
            }
            if !resp.dragged_by(PointerButton::Primary) {
                ms.box_start = None;
            }
        }
    }
    if ms.modal.is_none() {
        prefs.gizmo_drag = false;
    }

    // اگر مش در همین فریم تغییر کرد، کش را دوباره بساز
    if ms.needs_sync || !ms.cache_ok() {
        ms.prepare(&cam);
    }

    if ms.modal.is_none() {
        resp.context_menu(|ui| context_menu(ui, ms, prefs, todo));
    }

    draw_scene(&painter, ms, gs, &cam);
    draw_overlay(&painter, ms, &cam, rect, mouse);
    if ms.modal.is_none() && !ms.mesh.sel_v.is_empty() {
        if let Some(k) = prefs.tool {
            draw_gizmo(&painter, ms, &cam, k, mouse);
        }
    }
    draw_corner_info(&painter, ms, rect, prefs);
    draw_nav(&painter, &cam, rect);
    leave
}

/// Right-click menu: shows the operators that make sense for the current select mode.
fn context_menu(ui: &mut egui::Ui, ms: &ModelState, prefs: &MPrefs, todo: &mut Vec<Act>) {
    let mut out: Option<Act> = None;
    let title = match ms.mode {
        SelMode::Vertex => "Vertex",
        SelMode::Edge => "Edge",
        SelMode::Face => "Face",
    };
    ui.label(RichText::new(format!("{title} menu")).weak().small());
    ui.separator();
    let mut it = |ui: &mut egui::Ui, act: Act, name: &str, key: &str| {
        menu::item(ui, ms, prefs, act, name, key, &mut out);
    };
    match ms.mode {
        SelMode::Vertex => {
            it(ui, Act::Extrude, "Extrude", "E");
            it(ui, Act::MergeCenter, "Merge at center", "M");
            it(ui, Act::Fill, "Fill", "F");
            it(ui, Act::SmoothVerts, "Smooth vertices", "");
            it(ui, Act::SnapGrid, "Snap to grid", "");
            ui.separator();
            it(ui, Act::Delete, "Delete vertices", "X");
        }
        SelMode::Edge => {
            it(ui, Act::Extrude, "Extrude", "E");
            it(ui, Act::LoopCut, "Loop cut", "Ctrl+R");
            it(ui, Act::Dissolve, "Dissolve edges", "Ctrl+X");
            it(ui, Act::Bridge, "Bridge edge loops", "");
            it(ui, Act::SelectRing, "Select edge ring", "");
            it(ui, Act::SubdivideFlat, "Subdivide", "");
            it(ui, Act::Fill, "Fill", "F");
            ui.separator();
            it(ui, Act::Delete, "Delete edges", "X");
        }
        SelMode::Face => {
            it(ui, Act::Extrude, "Extrude", "E");
            it(ui, Act::Inset, "Inset", "I");
            it(ui, Act::Duplicate, "Duplicate", "Shift+D");
            it(ui, Act::SubdivideFlat, "Subdivide", "");
            it(ui, Act::Poke, "Poke faces", "");
            it(ui, Act::Triangulate, "Triangulate", "");
            it(ui, Act::FlipNormals, "Flip normals", "");
            it(ui, Act::Solidify, "Solidify", "");
            ui.separator();
            it(ui, Act::Delete, "Delete faces", "X");
        }
    }
    ui.separator();
    ui.menu_button("Select", |ui| {
        it(ui, Act::SelectAll, "All", "A");
        it(ui, Act::SelectNone, "None", "Alt+A");
        it(ui, Act::SelectInvert, "Invert", "Ctrl+I");
        it(ui, Act::SelectLinked, "Linked", "L");
    });
    if let Some(a) = out {
        todo.push(a);
    }
}

/// Shift+A / shelf "Add" button: small popup at the mouse position.
fn add_popup(ctx: &egui::Context, prefs: &mut MPrefs, todo: &mut Vec<Act>) {
    let Some(pos) = prefs.add_menu else { return };
    let mut close = false;
    let area = egui::Area::new(egui::Id::new("mdl_add_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(130.0);
                ui.label(RichText::new("Add").weak().small());
                for (k, n) in [
                    (PrimKind::Cube, "Cube"),
                    (PrimKind::Grid, "Grid"),
                    (PrimKind::Sphere, "UV Sphere"),
                    (PrimKind::Cylinder, "Cylinder"),
                    (PrimKind::Cone, "Cone"),
                    (PrimKind::Torus, "Torus"),
                ] {
                    if ui.button(n).clicked() {
                        todo.push(Act::Add(k));
                        close = true;
                    }
                }
            });
        });
    let outside = ctx.input(|i| i.pointer.any_pressed())
        && ctx.input(|i| i.pointer.interact_pos()).map_or(false, |p| !area.response.rect.contains(p));
    if close || outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
        prefs.add_menu = None;
    }
}

fn modal_input(
    ui: &egui::Ui,
    ms: &mut ModelState,
    cam: &Cam,
    mouse: Vec2,
    ctrl: bool,
    resp: &egui::Response,
    drag_mode: bool,
) {
    ms.update_modal(cam, mouse, ctrl);

    let typed: Vec<String> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| if let Event::Text(t) = e { Some(t.clone()) } else { None })
            .collect()
    });
    for t in &typed {
        ms.modal_text(t);
    }
    let (enter, esc, back, x, y, z, n) = ui.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::Backspace),
            i.consume_key(Modifiers::NONE, Key::X),
            i.consume_key(Modifiers::NONE, Key::Y),
            i.consume_key(Modifiers::NONE, Key::Z),
            i.consume_key(Modifiers::NONE, Key::N),
        )
    });
    if back {
        ms.modal_backspace();
    }
    if x {
        ms.toggle_constraint(Constraint::X);
    }
    if y {
        ms.toggle_constraint(Constraint::Y);
    }
    if z {
        ms.toggle_constraint(Constraint::Z);
    }
    if n {
        ms.toggle_constraint(Constraint::Normal);
    }
    let released = drag_mode && ui.input(|i| i.pointer.primary_released());
    if enter || released || (!drag_mode && resp.clicked_by(PointerButton::Primary)) {
        ms.confirm_modal();
    } else if esc || resp.clicked_by(PointerButton::Secondary) {
        ms.cancel_modal();
    }
}

/// خروجی true یعنی Tab (بازگشت به Game Engine)
fn hotkeys(ui: &egui::Ui, ms: &mut ModelState, mouse: Vec2, prefs: &mut MPrefs) -> bool {
    let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));

    if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || hit(Modifiers::COMMAND, Key::Y) {
        ms.redo();
    } else if hit(Modifiers::COMMAND, Key::Z) {
        ms.undo();
    } else if hit(Modifiers::COMMAND, Key::R) {
        ms.op_loop_cut_at(mouse);
    } else if hit(Modifiers::COMMAND, Key::I) {
        ms.select_invert();
    } else if hit(Modifiers::COMMAND, Key::X) {
        ms.op_dissolve();
    } else if hit(Modifiers::ALT, Key::A) {
        ms.select_none();
    } else if hit(Modifiers::ALT, Key::Z) {
        ms.xray = !ms.xray;
    } else if hit(Modifiers::SHIFT, Key::N) {
        ms.op_recalc();
    } else if hit(Modifiers::SHIFT, Key::A) {
        prefs.add_menu = Some(p2(mouse));
    } else if hit(Modifiers::SHIFT, Key::D) {
        run_cmd(ms, Cmd::Duplicate, mouse);
    } else if hit(Modifiers::NONE, Key::Tab) {
        return true;
    } else if hit(Modifiers::NONE, Key::A) {
        ms.select_all();
    } else if hit(Modifiers::NONE, Key::L) {
        ms.select_linked();
    } else if hit(Modifiers::NONE, Key::Num1) {
        ms.set_mode(SelMode::Vertex);
    } else if hit(Modifiers::NONE, Key::Num2) {
        ms.set_mode(SelMode::Edge);
    } else if hit(Modifiers::NONE, Key::Num3) {
        ms.set_mode(SelMode::Face);
    } else if hit(Modifiers::NONE, Key::Num5) {
        ms.ortho = !ms.ortho;
    } else if hit(Modifiers::NONE, Key::Home) {
        ms.frame_selected();
    } else if hit(Modifiers::NONE, Key::O) {
        ms.proportional = !ms.proportional;
    } else if hit(Modifiers::NONE, Key::F) {
        ms.op_fill();
    } else if hit(Modifiers::NONE, Key::X) || hit(Modifiers::NONE, Key::Delete) {
        ms.op_delete();
    } else if hit(Modifiers::NONE, Key::M) {
        ms.op_merge_center();
    } else if hit(Modifiers::NONE, Key::G) {
        prefs.tool = None;
        run_cmd(ms, Cmd::Grab, mouse);
    } else if hit(Modifiers::NONE, Key::R) {
        prefs.tool = None;
        run_cmd(ms, Cmd::Rotate, mouse);
    } else if hit(Modifiers::NONE, Key::S) {
        prefs.tool = None;
        run_cmd(ms, Cmd::Scale, mouse);
    } else if hit(Modifiers::NONE, Key::E) {
        run_cmd(ms, Cmd::Extrude, mouse);
    } else if hit(Modifiers::NONE, Key::I) {
        run_cmd(ms, Cmd::Inset, mouse);
    }
    false
}

// =====================================================================
//  Viewport text
// =====================================================================

/// Key hints shown in the status bar (they change with what the user is doing).
fn hint_text(ms: &ModelState) -> String {
    if let Some(m) = &ms.modal {
        let what = match m.kind {
            ModalKind::Grab => "Move",
            ModalKind::Rotate => "Rotate",
            ModalKind::Scale => "Scale",
            ModalKind::Inset => "Inset",
        };
        format!("{what}: move mouse · X Y Z axis · type a value · hold Ctrl to snap · Enter confirm · Esc cancel")
    } else if ms.mesh.sel_v.is_empty() {
        "Click select · drag box · Shift add · Alt+Click loop · A all · Shift+A add · F3 search".to_string()
    } else {
        "G move · R rotate · S scale · E extrude · I inset · Ctrl+R loop cut · X delete · F3 search".to_string()
    }
}

/// Small text in the corner of the viewport (like Blender's "User Perspective").
fn draw_corner_info(p: &Painter, ms: &ModelState, rect: Rect, prefs: &MPrefs) {
    if !prefs.stats {
        return;
    }
    let txt = Color32::from_rgba_unmultiplied(235, 235, 235, 215);
    let dim = Color32::from_rgba_unmultiplied(205, 205, 205, 150);
    let proj = if ms.ortho { "User Orthographic" } else { "User Perspective" };
    p.text(rect.left_top() + vec2(12.0, 10.0), Align2::LEFT_TOP, proj, FontId::proportional(13.0), txt);
    let mode = match ms.mode {
        SelMode::Vertex => "Vertex",
        SelMode::Edge => "Edge",
        SelMode::Face => "Face",
    };
    let name = if ms.target.is_some() { ms.target_name.clone() } else { "Scratch mesh".to_string() };
    p.text(
        rect.left_top() + vec2(12.0, 28.0),
        Align2::LEFT_TOP,
        format!("({mode}) {name}"),
        FontId::proportional(12.0),
        dim,
    );
}

// =====================================================================
//  Drawing
// =====================================================================

fn draw_background(p: &Painter, rect: Rect) {
    let top = Color32::from_rgb(62, 68, 82);
    let bot = Color32::from_rgb(30, 33, 40);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bot);
    mesh.colored_vertex(rect.left_bottom(), bot);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

fn shade(base: Vec3, n: Vec3, v: Vec3, key: Vec3) -> Vec3 {
    let n = if n.dot(v) < 0.0 { -n } else { n };
    let head = n.dot(v).max(0.0);
    let k = n.dot(key).max(0.0);
    let hemi = n.y * 0.5 + 0.5;
    let h = (v + key).normalize_or_zero();
    let spec = n.dot(h).max(0.0).powf(28.0) * 0.16;
    base * (0.16 + 0.26 * hemi + 0.36 * head + 0.30 * k) + Vec3::splat(spec)
}

fn col3(c: Vec3, a: u8) -> Color32 {
    let c = c.clamp(Vec3::ZERO, Vec3::ONE);
    Color32::from_rgba_unmultiplied((c.x * 255.0) as u8, (c.y * 255.0) as u8, (c.z * 255.0) as u8, a)
}

struct SolidOpts {
    base: Vec3,
    key: Vec3,
    smooth: bool,
    cull: bool,
    alpha: u8,
}

/// رسم سطح سایه‌دار (همه‌ی وجه‌ها در یک egui::Mesh)
fn draw_solid(p: &Painter, m: &EditMesh, cam: &Cam, o: &SolidOpts, sel: Option<&HashSet<u32>>) {
    let nf = m.faces.len();
    if nf == 0 || nf > 150_000 {
        return;
    }
    let proj: Vec<Option<Vec2>> = m.verts.iter().map(|&v| cam.project(v)).collect();
    let mut fnrm: Vec<Vec3> = Vec::with_capacity(nf);
    let mut vn: Vec<Vec3> = if o.smooth { vec![Vec3::ZERO; m.verts.len()] } else { Vec::new() };
    let mut order: Vec<(f32, u32)> = Vec::with_capacity(nf);
    for fi in 0..nf {
        let n = m.face_normal(fi);
        let c = m.face_center(fi);
        fnrm.push(n);
        if o.smooth {
            for &v in &m.faces[fi] {
                vn[v as usize] += n;
            }
        }
        if !o.cull || n.dot(cam.to_eye(c)) > 0.0 {
            order.push((cam.depth(c), fi as u32));
        }
    }
    if o.smooth {
        for n in vn.iter_mut() {
            *n = n.normalize_or_zero();
        }
    }
    order.sort_unstable_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut mesh = egui::Mesh::default();
    let mut selm = egui::Mesh::default();
    let sel_col = Color32::from_rgba_unmultiplied(255, 150, 40, 100);
    let mut pbuf: Vec<Vec3> = Vec::new();
    let mut tbuf: Vec<u32> = Vec::new();
    for (_, fi) in order {
        let f = &m.faces[fi as usize];
        if f.len() < 3 || f.iter().any(|&v| proj[v as usize].is_none()) {
            continue;
        }
        let flat = if o.smooth {
            Color32::BLACK
        } else {
            let c = m.face_center(fi as usize);
            col3(shade(o.base, fnrm[fi as usize], cam.to_eye(c).normalize_or_zero(), o.key), o.alpha)
        };
        let b0 = mesh.vertices.len() as u32;
        for &v in f {
            let c = if o.smooth {
                let ve = cam.to_eye(m.verts[v as usize]).normalize_or_zero();
                col3(shade(o.base, vn[v as usize], ve, o.key), o.alpha)
            } else {
                flat
            };
            mesh.colored_vertex(p2(proj[v as usize].unwrap()), c);
        }
        tri_face(&mut mesh, b0, m, f, &mut pbuf, &mut tbuf);
        if let Some(s) = sel {
            if s.contains(&fi) {
                let b1 = selm.vertices.len() as u32;
                for &v in f {
                    selm.colored_vertex(p2(proj[v as usize].unwrap()), sel_col);
                }
                tri_face(&mut selm, b1, m, f, &mut pbuf, &mut tbuf);
            }
        }
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::mesh(selm));
}

/// Adds the triangles of face `f` to `mesh` (its corner vertices start at `base`).
/// Ear clipping, so concave polygons are filled correctly.
fn tri_face(
    mesh: &mut egui::Mesh,
    base: u32,
    m: &crate::modeling::logic::mesh::EditMesh,
    f: &[u32],
    pbuf: &mut Vec<Vec3>,
    tbuf: &mut Vec<u32>,
) {
    pbuf.clear();
    pbuf.extend(f.iter().map(|&v| m.verts[v as usize]));
    tbuf.clear();
    ear_clip(pbuf, tbuf);
    for t in tbuf.chunks_exact(3) {
        mesh.add_triangle(base + t[0], base + t[1], base + t[2]);
    }
}

fn draw_sel_faces(p: &Painter, ms: &ModelState) {
    let mut selm = egui::Mesh::default();
    let c = Color32::from_rgba_unmultiplied(255, 150, 40, 90);
    let mut pbuf: Vec<Vec3> = Vec::new();
    let mut tbuf: Vec<u32> = Vec::new();
    for &fi in &ms.mesh.sel_f {
        let f = &ms.mesh.faces[fi as usize];
        if !ms.front[fi as usize] || f.iter().any(|&v| ms.proj[v as usize].is_none()) {
            continue;
        }
        let b = selm.vertices.len() as u32;
        for &v in f {
            selm.colored_vertex(p2(ms.proj[v as usize].unwrap()), c);
        }
        tri_face(&mut selm, b, &ms.mesh, f, &mut pbuf, &mut tbuf);
    }
    p.add(Shape::mesh(selm));
}

fn draw_grid(p: &Painter, cam: &Cam) {
    let n = 10;
    let mut shapes = Vec::new();
    for i in -n..=n {
        let f = i as f32;
        let nf = n as f32;
        let base = Color32::from_rgba_unmultiplied(255, 255, 255, if i % 5 == 0 { 34 } else { 16 });
        let cz = if i == 0 { Color32::from_rgba_unmultiplied(75, 125, 245, 160) } else { base };
        let cx = if i == 0 { Color32::from_rgba_unmultiplied(235, 75, 75, 160) } else { base };
        if let Some([a, b]) = cam.segment(Vec3::new(f, 0.0, -nf), Vec3::new(f, 0.0, nf)) {
            shapes.push(Shape::line_segment([p2(a), p2(b)], Stroke::new(1.0_f32, cz)));
        }
        if let Some([a, b]) = cam.segment(Vec3::new(-nf, 0.0, f), Vec3::new(nf, 0.0, f)) {
            shapes.push(Shape::line_segment([p2(a), p2(b)], Stroke::new(1.0_f32, cx)));
        }
    }
    p.extend(shapes);
}

/// آبجکت‌های دیگر صحنه به‌صورت Wire کم‌رنگ (در فضای محلی آبجکت هدف)
fn draw_context(p: &Painter, gs: &GameState, ms: &ModelState, cam: &Cam) {
    let Some(t) = ms.target else { return };
    if gs.scene.get(t).is_none() {
        return;
    }
    let inv = gs.scene.world_matrix(t).inverse();
    let col = Color32::from_rgba_unmultiplied(150, 165, 190, 70);
    let mut shapes = Vec::new();
    let mut budget = 8000usize;
    for e in &gs.scene.entities {
        if e.id == t || !gs.scene.is_visible(e.id) {
            continue;
        }
        let Some((prim, _)) = e.mesh() else { continue };
        let mesh = gs.meshes.get(prim);
        let m = inv * gs.scene.world_matrix(e.id);
        for &(a, b) in &mesh.edges {
            if budget == 0 {
                break;
            }
            budget -= 1;
            let pa = m.transform_point3(mesh.verts[a]);
            let pb = m.transform_point3(mesh.verts[b]);
            if let Some([s0, s1]) = cam.segment(pa, pb) {
                shapes.push(Shape::line_segment([p2(s0), p2(s1)], Stroke::new(1.0_f32, col)));
            }
        }
    }
    p.extend(shapes);
}

fn draw_scene(p: &Painter, ms: &ModelState, gs: &GameState, cam: &Cam) {
    let rect = Rect::from_min_size(p2(cam.min), vec2(cam.size.x, cam.size.y));
    draw_background(p, rect);
    if ms.grid {
        draw_grid(p, cam);
    }
    if ms.show_context {
        draw_context(p, gs, ms, cam);
    }

    let m = &ms.mesh;
    let key = (-cam.right() * 0.45 + cam.up() * 0.65 - cam.forward() * 0.75).normalize_or_zero();
    let base = if ms.material { Vec3::from(ms.color) } else { Vec3::splat(0.78) };
    let opts = SolidOpts {
        base,
        key,
        smooth: ms.smooth_shade,
        cull: ms.cull && !ms.open && !ms.xray,
        alpha: if ms.xray { 110 } else { 255 },
    };

    let has_eval = ms.eval.is_some();
    if ms.solid {
        match &ms.eval {
            Some(ev) => {
                draw_solid(p, ev, cam, &opts, None);
                draw_sel_faces(p, ms);
            }
            None => draw_solid(p, m, cam, &opts, Some(&m.sel_f)),
        }
    }

    // یال‌ها
    let mut shapes: Vec<Shape> = Vec::with_capacity(m.edges.len());
    let edge_col = if ms.solid {
        Color32::from_rgba_unmultiplied(0, 0, 0, if has_eval { 200 } else { 150 })
    } else {
        Color32::from_rgb(170, 195, 230)
    };
    for e in &m.edges {
        let vis = ms.xray || ms.front[e.f0 as usize] || (e.f1 != NONE && ms.front[e.f1 as usize]);
        if !vis {
            continue;
        }
        let selected = m.sel_v.contains(&e.a) && m.sel_v.contains(&e.b);
        if !ms.show_edges && !selected {
            continue;
        }
        let Some([a, b]) = cam.segment(m.verts[e.a as usize], m.verts[e.b as usize]) else {
            continue;
        };
        let stroke = if selected { Stroke::new(2.5_f32, ORANGE) } else { Stroke::new(1.0_f32, edge_col) };
        shapes.push(Shape::line_segment([p2(a), p2(b)], stroke));
    }
    p.extend(shapes);

    // رأس‌ها و مرکز وجه‌ها
    let mut dots: Vec<Shape> = Vec::new();
    match ms.mode {
        SelMode::Vertex => {
            for (i, pt) in ms.proj.iter().enumerate() {
                let Some(pt) = pt else { continue };
                if !(ms.xray || ms.vis_v[i]) {
                    continue;
                }
                let sel = m.sel_v.contains(&(i as u32));
                let (r, c) = if sel { (3.5_f32, ORANGE) } else { (2.5_f32, Color32::from_rgb(20, 20, 24)) };
                dots.push(Shape::rect_filled(Rect::from_center_size(p2(*pt), vec2(r * 2.0, r * 2.0)), 0.0, c));
            }
        }
        SelMode::Face => {
            for fi in 0..m.faces.len() {
                if !ms.front[fi] {
                    continue;
                }
                let f = &m.faces[fi];
                let mut s = Vec2::ZERO;
                let mut ok = true;
                for &v in f {
                    match ms.proj[v as usize] {
                        Some(q) => s += q,
                        None => {
                            ok = false;
                            break;
                        }
                    }
                }
                if !ok {
                    continue;
                }
                let sel = m.sel_f.contains(&(fi as u32));
                dots.push(Shape::circle_filled(
                    p2(s / f.len() as f32),
                    if sel { 3.5_f32 } else { 2.0_f32 },
                    if sel { ORANGE } else { Color32::from_rgb(20, 20, 24) },
                ));
            }
        }
        SelMode::Edge => {}
    }
    p.extend(dots);

    if ms.normals {
        let mut ns = Vec::new();
        for &fi in &m.sel_f {
            let fi = fi as usize;
            let c = ms.fcen[fi];
            if let Some([a, b]) = cam.segment(c, c + ms.fnorm[fi] * 0.4) {
                ns.push(Shape::line_segment([p2(a), p2(b)], Stroke::new(2.0_f32, CYAN)));
            }
        }
        p.extend(ns);
    }
}

fn draw_overlay(p: &Painter, ms: &ModelState, cam: &Cam, _rect: Rect, mouse: Vec2) {
    // مبدأ آبجکت و Cursor سه‌بعدی
    if let Some(o) = cam.project(Vec3::ZERO) {
        p.circle_filled(p2(o), 3.0, ORANGE);
    }
    if let Some(c) = cam.project(ms.cursor) {
        let c = p2(c);
        p.circle_stroke(c, 8.0, Stroke::new(2.0_f32, Color32::from_rgb(235, 75, 75)));
        p.circle_stroke(c, 8.0, Stroke::new(1.0_f32, Color32::WHITE));
        p.line_segment([c - vec2(12.0, 0.0), c + vec2(12.0, 0.0)], Stroke::new(1.0_f32, Color32::WHITE));
        p.line_segment([c - vec2(0.0, 12.0), c + vec2(0.0, 12.0)], Stroke::new(1.0_f32, Color32::WHITE));
    }

    if let Some(m) = &ms.modal {
        let (axis, col) = match m.constraint {
            Constraint::X => (Some(Vec3::X), AXIS_COL[0]),
            Constraint::Y => (Some(Vec3::Y), AXIS_COL[1]),
            Constraint::Z => (Some(Vec3::Z), AXIS_COL[2]),
            Constraint::Normal => (Some(m.normal), CYAN),
            Constraint::Free => (None, Color32::WHITE),
        };
        if let Some(a) = axis {
            if let Some([s, e]) = cam.segment(m.pivot - a * 100.0, m.pivot + a * 100.0) {
                p.line_segment([p2(s), p2(e)], Stroke::new(1.5_f32, col));
            }
        }
        if let Some(pp) = cam.project(m.pivot) {
            p.circle_filled(p2(pp), 4.0, Color32::WHITE);
            if m.kind != ModalKind::Grab {
                p.line_segment([p2(pp), p2(mouse)], Stroke::new(1.0_f32, Color32::from_white_alpha(120)));
            }
            if ms.proportional && m.kind != ModalKind::Inset {
                let r = ms.prop_radius / cam.units_per_px(m.pivot).max(1e-6);
                p.circle_stroke(p2(pp), r, Stroke::new(1.0_f32, Color32::from_white_alpha(90)));
            }
        }
    }

    if let Some(s) = ms.box_start {
        let r = Rect::from_two_pos(p2(s), p2(mouse));
        p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18));
        p.rect_stroke(r, 0.0, Stroke::new(1.0_f32, Color32::from_white_alpha(200)));
    }
}

const GIZMO_AXES: [(Vec3, Constraint); 3] =
    [(Vec3::X, Constraint::X), (Vec3::Y, Constraint::Y), (Vec3::Z, Constraint::Z)];

fn gizmo_len(ms: &ModelState) -> f32 {
    ms.cam.dist * 0.18
}

fn ring_points(c: Vec3, axis: Vec3, r: f32) -> Vec<Vec3> {
    let h = if axis.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let u = axis.cross(h).normalize();
    let v = axis.cross(u);
    (0..=48)
        .map(|i| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            c + (u * a.cos() + v * a.sin()) * r
        })
        .collect()
}

/// کدام دسته‌ی گیزمو زیر موس است؟
fn gizmo_pick(ms: &ModelState, cam: &Cam, kind: ModalKind, mouse: Vec2) -> Option<Constraint> {
    let c = ms.mesh.median();
    let l = gizmo_len(ms);
    let o = cam.project(c)?;
    let mut best: (f32, Option<Constraint>) = (9.0, None);
    for (axis, con) in GIZMO_AXES {
        let d = if kind == ModalKind::Rotate {
            let pts: Vec<Vec2> = ring_points(c, axis, l * 0.9)
                .iter()
                .filter_map(|&q| cam.project(q))
                .collect();
            pts.windows(2)
                .map(|w| dist_seg(mouse, w[0], w[1]))
                .fold(f32::MAX, f32::min)
        } else {
            match cam.project(c + axis * l) {
                Some(t) => dist_seg(mouse, o, t),
                None => continue,
            }
        };
        if d < best.0 {
            best = (d, Some(con));
        }
    }
    best.1
}

fn draw_gizmo(p: &Painter, ms: &ModelState, cam: &Cam, kind: ModalKind, mouse: Vec2) {
    let c = ms.mesh.median();
    let l = gizmo_len(ms);
    let Some(o) = cam.project(c) else { return };
    let hot = gizmo_pick(ms, cam, kind, mouse);
    for (i, (axis, con)) in GIZMO_AXES.into_iter().enumerate() {
        let on = hot == Some(con);
        let col = if on { Color32::WHITE } else { AXIS_COL[i] };
        let st = Stroke::new(if on { 3.5 } else { 2.5 }, col);
        if kind == ModalKind::Rotate {
            let pts: Vec<Pos2> = ring_points(c, axis, l * 0.9)
                .iter()
                .filter_map(|&q| cam.project(q))
                .map(p2)
                .collect();
            p.add(Shape::line(pts, st));
        } else if let Some(t) = cam.project(c + axis * l) {
            p.line_segment([p2(o), p2(t)], st);
            if kind == ModalKind::Grab {
                let d = (t - o).normalize_or_zero();
                let n = Vec2::new(-d.y, d.x);
                p.add(Shape::convex_polygon(
                    vec![p2(t + d * 12.0), p2(t + n * 5.0), p2(t - n * 5.0)],
                    col,
                    Stroke::NONE,
                ));
            } else {
                p.rect_filled(Rect::from_center_size(p2(t), egui::vec2(10.0, 10.0)), 1.0, col);
            }
        }
    }
    p.circle_filled(p2(o), 4.0, Color32::WHITE);
}

fn draw_nav(p: &Painter, cam: &Cam, rect: Rect) {
    let c = nav_center(rect);
    p.circle_filled(c, 46.0, Color32::from_black_alpha(45));
    let mut tips = nav_tips(cam, rect);
    tips.sort_by(|a, b| a.depth.partial_cmp(&b.depth).unwrap_or(std::cmp::Ordering::Equal));
    let names = ["X", "Y", "Z"];
    for t in tips {
        let base = AXIS_COL[t.axis];
        if t.sign > 0.0 {
            p.line_segment([c, t.pos], Stroke::new(2.0_f32, base));
            p.circle_filled(t.pos, t.r, base);
            p.text(t.pos, Align2::CENTER_CENTER, names[t.axis], FontId::proportional(11.0), Color32::BLACK);
        } else {
            p.circle_filled(t.pos, t.r, Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 110));
        }
    }
}