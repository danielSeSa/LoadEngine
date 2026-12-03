//! Start screen: the user chooses which workspaces to turn on.
//! Workspaces that are not chosen are never created, so they cost no memory, CPU or GPU.
//!
//! Layout: clean obsidian background, navigation tabs, user profile, GitHub changelog ticker,
//! glowing L logo badge, responsive workspace cards, and fixed footer.
//! Keys: 1-4 toggle a workspace, Enter starts.

use egui::{
    pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Id, Key, Layout, Margin, Painter, Rect,
    RichText, Sense, Shape, Stroke, Ui,
};

use crate::app::state::{AppState, Workspace};

// ---- Ultimate UI/UX Obsidian & Crimson Palette --------------------------
const BRAND: Color32 = Color32::from_rgb(155, 28, 49);
const BRAND_BRIGHT: Color32 = Color32::from_rgb(218, 42, 72);
const BRAND_GLOW: Color32 = Color32::from_rgb(245, 55, 88);

// پس‌زمینه‌های لایه‌ای فوق‌العاده تاریک با کنتراست عمیق
const BG_TOP: Color32 = Color32::from_rgb(16, 12, 14);
const BG_BOT: Color32 = Color32::from_rgb(7, 6, 7);
const FOOTER: Color32 = Color32::from_rgb(11, 9, 10);
const CARD: Color32 = Color32::from_rgb(20, 16, 18);
const CARD_HOVER: Color32 = Color32::from_rgb(28, 22, 25);
const BORDER: Color32 = Color32::from_rgb(45, 33, 38);
const BORDER_HOVER: Color32 = Color32::from_rgb(85, 45, 55);

// متن‌ها با بالاترین خوانایی (Legibility)
const TEXT: Color32 = Color32::from_rgb(248, 243, 245);
const DESC: Color32 = Color32::from_rgb(175, 162, 167);
const MUTED: Color32 = Color32::from_rgb(125, 110, 116);

const GAP: f32 = 16.0;
const CARD_H: f32 = 180.0;
const PAD: f32 = 20.0;

// ---- Launcher Navigation Tabs Enum -------------------------------------
#[derive(PartialEq, Clone, Copy)]
enum LauncherTab {
    Workspaces,
    Projects,
    EngineVersions,
    Settings,
}

static mut ACTIVE_TAB: LauncherTab = LauncherTab::Workspaces;

// ---- per-workspace look ------------------------------------------------
fn accent(ws: Workspace) -> Color32 {
    match ws {
        Workspace::GameEngine => BRAND_BRIGHT,                   // قرمز سلطنتی برای موتور اصلی
        Workspace::Modeling => Color32::from_rgb(240, 140, 60),  // کهربایی گرم (Warm Amber)
        Workspace::CodeEditor => Color32::from_rgb(65, 205, 135),// سبز نئونی مدرن (Emerald Mint)
        Workspace::ImageEditor => Color32::from_rgb(210, 95, 175), // سرخابی نئونی (Neon Orchid)
        Workspace::Audio => Color32::from_rgb(100, 180, 255),
    }
}

fn icon(ws: Workspace) -> &'static str {
    match ws {
        Workspace::GameEngine => "🎮",
        Workspace::Modeling => "🧊",
        Workspace::CodeEditor => "💻",
        Workspace::ImageEditor => "🖼",
        Workspace::Audio => "🎵",
    }
}

fn tags(ws: Workspace) -> &'static [&'static str] {
    match ws {
        Workspace::GameEngine => &["Scenes", "Scripts", "Play mode"],
        Workspace::Modeling => &["Mesh editing", "Vertices & faces"],
        Workspace::CodeEditor => &["Highlighting", "Auto-complete", "Find"],
        Workspace::ImageEditor => &["Layers", "Filters", "Brushes"],
        Workspace::Audio => &["Mixer", "Playlist", "Sequencer"],
    }
}

/// Rough cost levels 0..=3: (GPU, CPU, memory).
fn cost(ws: Workspace) -> (u8, u8, u8) {
    match ws {
        Workspace::GameEngine => (3, 2, 2),
        Workspace::Modeling => (0, 2, 1),
        Workspace::CodeEditor => (0, 1, 1),
        Workspace::ImageEditor => (0, 2, 2),
        Workspace::Audio => (1, 1, 1),
    }
}

fn load_score(pick: &[bool; 5]) -> u32 {
    Workspace::ALL
        .into_iter()
        .filter(|w| pick[w.idx()])
        .map(|w| {
            let (g, c, r) = cost(w);
            g as u32 * 2 + c as u32 + r as u32
        })
        .sum()
}

// ---- helpers -----------------------------------------------------------
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn small_caps(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(11.0).color(MUTED).strong());
}

// =====================================================================
//  Entry
// =====================================================================

pub fn draw(ctx: &egui::Context, app: &mut AppState) {
    let mut start = false;
    handle_keys(ctx, app, &mut start);

    egui::TopBottomPanel::bottom("launcher_footer")
        .exact_height(92.0)
        .frame(egui::Frame::none().fill(FOOTER).inner_margin(Margin::symmetric(32.0, 0.0)))
        .show(ctx, |ui| footer(ui, app, &mut start));

    egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
        background(ui);
        render_github_ticker(ui, ctx);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| body(ui, app));
    });

    if start && app.launcher_pick.iter().any(|&b| b) {
        let pick = app.launcher_pick;
        app.start(pick);
        ctx.request_repaint();
    }
}

fn handle_keys(ctx: &egui::Context, app: &mut AppState, start: &mut bool) {
    if ctx.wants_keyboard_input() {
        return;
    }
    let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4];
    for (i, k) in keys.iter().enumerate() {
        if ctx.input(|inp| inp.key_pressed(*k)) {
            app.launcher_pick[i] = !app.launcher_pick[i];
        }
    }
    if ctx.input(|i| i.key_pressed(Key::Enter)) {
        *start = true;
    }
}

fn background(ui: &mut Ui) {
    let r = ui.max_rect();
    let p = ui.painter();

    let mut m = egui::Mesh::default();
    m.colored_vertex(r.left_top(), BG_TOP);
    m.colored_vertex(r.right_top(), BG_TOP);
    m.colored_vertex(r.right_bottom(), BG_BOT);
    m.colored_vertex(r.left_bottom(), BG_BOT);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

// =====================================================================
//  LoadEngine Info & GitHub Ticker (گوشه بالا راست)
// =====================================================================
fn render_github_ticker(ui: &mut Ui, _ctx: &egui::Context) {
    let screen = ui.max_rect();
    let panel_rect = Rect::from_min_size(pos2(screen.right() - 250.0, screen.top() + 20.0), vec2(230.0, 95.0));

    let resp = ui.allocate_rect(panel_rect, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        let _ = ui.ctx().open_url(egui::OpenUrl {
            url: "https://github.com/danielSeSa/LoadEngine".to_string(),
            new_tab: true,
        });
    }

    let p = ui.painter();
    p.rect(panel_rect, 10.0, alpha(CARD, 220), Stroke::new(1.0, BORDER));
    p.text(pos2(panel_rect.left() + 12.0, panel_rect.top() + 10.0), Align2::LEFT_TOP, "🦀 LoadEngine (Rust 2024)", FontId::proportional(10.5), BRAND_BRIGHT);
    p.text(pos2(panel_rect.left() + 12.0, panel_rect.top() + 28.0), Align2::LEFT_TOP, "One window · Three workspaces", FontId::proportional(11.0), TEXT);
    p.text(pos2(panel_rect.left() + 12.0, panel_rect.top() + 45.0), Align2::LEFT_TOP, "wgpu 0.19 · egui 0.26 · Early Alpha", FontId::proportional(10.0), DESC);
    p.text(pos2(panel_rect.left() + 12.0, panel_rect.top() + 68.0), Align2::LEFT_TOP, "🔗 github.com/danielSeSa/LoadEngine", FontId::proportional(9.5), Color32::from_rgb(65, 205, 135));
}

// =====================================================================
//  Body
// =====================================================================

fn body(ui: &mut Ui, app: &mut AppState) {
    let avail = ui.available_width();
    let cw = (avail - 60.0).clamp(320.0, 1000.0);
    let left = ((avail - cw) * 0.5).max(0.0);
    ui.add_space(30.0);
    ui.horizontal_top(|ui| {
        ui.add_space(left);
        ui.vertical(|ui| {
            ui.set_width(cw);
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            
            header_and_profile(ui);
            
            unsafe {
                match ACTIVE_TAB {
                    LauncherTab::Workspaces => {
                        ui.add_space(10.0);
                        small_caps(ui, "QUICK PRESETS");
                        presets(ui, app); // تابع پریست‌ها فراخوانی می‌شود
                        ui.add_space(2.0);
                        small_caps(ui, "WORKSPACES");
                        grid(ui, app, cw);
                    }
                    LauncherTab::Projects => {
                        ui.add_space(20.0);
                        render_projects_tab(ui);
                    }
                    LauncherTab::EngineVersions => {
                        ui.add_space(20.0);
                        render_versions_tab(ui);
                    }
                    LauncherTab::Settings => {
                        ui.add_space(20.0);
                        render_settings_tab(ui);
                    }
                }
            }

            ui.add_space(28.0);
        });
    });
}

// =====================================================================
//  User Profile & Navigation Tabs Header
// =====================================================================
fn header_and_profile(ui: &mut Ui) {
    ui.horizontal(|ui| {
        let (avatar_rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
        let p = ui.painter();
        p.circle_filled(avatar_rect.center(), 18.0, BRAND);
        p.text(avatar_rect.center(), Align2::CENTER_CENTER, "DS", FontId::proportional(13.0), Color32::WHITE);
        
        ui.add_space(10.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new("Daniel Seyedsaadat").size(13.0).strong().color(TEXT));
            ui.label(RichText::new("● Connected to Cloud / GitHub").size(10.5).color(Color32::from_rgb(65, 205, 135)));
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let tabs = [
                (LauncherTab::Settings, "Settings"),
                (LauncherTab::EngineVersions, "Versions"),
                (LauncherTab::Projects, "Projects"),
                (LauncherTab::Workspaces, "Workspaces"),
            ];

            unsafe {
                for (tab, label) in tabs {
                    let active = ACTIVE_TAB == tab;
                    let btn_color = if active { alpha(BRAND, 100) } else { CARD };
                    let text_color = if active { Color32::WHITE } else { DESC };
                    
                    if ui.add(egui::Button::new(RichText::new(label).size(12.0).color(text_color))
                        .fill(btn_color)
                        .rounding(8.0)
                        .stroke(Stroke::new(1.0, if active { BRAND_BRIGHT } else { BORDER }))).clicked() 
                    {
                        ACTIVE_TAB = tab;
                    }
                    ui.add_space(4.0);
                }
            }
        });
    });

    ui.add_space(20.0);

    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(58.0, 58.0), Sense::hover());
        let p = ui.painter();

        for i in 1..=3 {
            p.rect_stroke(
                r.expand(i as f32 * 3.5),
                16.0 + i as f32 * 2.0,
                Stroke::new(1.5, alpha(BRAND_GLOW, 50 / i)),
            );
        }
        p.rect(r, 16.0, BRAND, Stroke::new(1.5, alpha(BRAND_GLOW, 180)));
        p.text(r.center(), Align2::CENTER_CENTER, "L", FontId::proportional(32.0), Color32::WHITE);

        ui.add_space(10.0);
        ui.label(RichText::new("LoadEngine").size(32.0).strong().color(TEXT));
        ui.label(RichText::new("Modular Game Studio Architecture · Zero Idle Overhead").size(14.0).color(DESC));
    });
}

fn render_projects_tab(ui: &mut Ui) {
    ui.label(RichText::new("Recent Projects").size(18.0).strong().color(TEXT));
    ui.add_space(10.0);
    let projects = ["Profit City (Unity)", "ShareUtopia (P2P)", "LoadEngine Sandbox"];
    for proj in projects {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("📁").size(16.0));
                ui.vertical(|ui| {
                    ui.label(RichText::new(proj).strong().color(TEXT));
                    ui.label(RichText::new("Last modified: 2 hours ago").size(11.0).color(MUTED));
                });
            });
        });
        ui.add_space(6.0);
    }
}

fn render_versions_tab(ui: &mut Ui) {
    ui.label(RichText::new("Engine Versions & Runtimes").size(18.0).strong().color(TEXT));
    ui.add_space(10.0);
    ui.label(RichText::new("✓ v0.9.4-alpha (Active)").color(Color32::from_rgb(65, 205, 135)));
    ui.label(RichText::new("○ v0.9.3-stable (Installed)").color(DESC));
}

fn render_settings_tab(ui: &mut Ui) {
    ui.label(RichText::new("Launcher Settings").size(18.0).strong().color(TEXT));
    ui.add_space(10.0);
    ui.label(RichText::new("Graphics API: Vulkan / wgpu (Hardware Accelerated)").color(DESC));
    ui.label(RichText::new("Theme Accent: Crimson Ruby (#9B1C31)").color(DESC));
}

// =====================================================================
//  Quick Presets (تعریف صحیح تابع presets داخل محدوده ماژول)
// =====================================================================
fn presets(ui: &mut Ui, app: &mut AppState) {
    let sets: [(&str, [bool; 5]); 5] = [
        ("🎮 Game dev", [true, true, true, false, false]),
        ("🎨 Art & textures", [false, true, false, true, false]),
        ("💻 Code only", [false, false, true, false, false]),
        ("🎵 Audio Studio", [false, false, false, false, true]),
        ("Everything", [true; 5]),
    ];

    ui.horizontal_wrapped(|ui| {
        for (name, set) in &sets {
            if chip(ui, name, app.launcher_pick == *set) {
                app.launcher_pick = *set;
            }
        }
        if ui.button("Clear").clicked() {
            app.launcher_pick = [false; 5];
        }
    });
}

fn chip(ui: &mut Ui, text: &str, active: bool) -> bool {
    let p = ui.painter().clone();
    let g = p.layout_no_wrap(text.to_string(), FontId::proportional(13.0), TEXT);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 28.0, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    let fill = if active {
        alpha(BRAND, 130)
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        CARD
    };
    let stroke = Stroke::new(
        if active { 1.5 } else { 1.0 },
        if active {
            BRAND_GLOW
        } else if resp.hovered() {
            BORDER_HOVER
        } else {
            BORDER
        },
    );
    p.rect(rect, 16.0, fill, stroke);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        if active { Color32::WHITE } else { TEXT },
    );
    resp.clicked()
}

fn grid(ui: &mut Ui, app: &mut AppState, cw: f32) {
    let cols = if cw >= 720.0 { 2 } else { 1 };
    let card_w = (cw - GAP * (cols as f32 - 1.0)) / cols as f32;
    for row in Workspace::ALL.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            for ws in row {
                card(ui, *ws, &mut app.launcher_pick[ws.idx()], card_w);
            }
        });
    }
}

fn card(ui: &mut Ui, ws: Workspace, on: &mut bool, w: f32) {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, CARD_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    let acc = accent(ws);
    let t_on = ui.ctx().animate_bool_with_time(Id::new(("launcher_on", ws.idx())), *on, 0.16);
    let t_hv = ui.ctx().animate_bool_with_time(Id::new(("launcher_hv", ws.idx())), resp.hovered(), 0.12);
    let p = ui.painter().clone();

    let base = mix(CARD, CARD_HOVER, t_hv);
    let tint = mix(BRAND, acc, 0.4);
    let fill = mix(base, tint, 0.18 * t_on);

    for i in 1..=3 {
        let a = (55.0 * t_on / i as f32) as u8;
        if a > 0 {
            p.rect_stroke(
                rect.expand(i as f32 * 2.0),
                14.0 + i as f32 * 2.0,
                Stroke::new(1.8, alpha(acc, a)),
            );
        }
    }

    let border_col = mix(mix(BORDER, BORDER_HOVER, t_hv), acc, t_on);
    p.rect(rect, 14.0, fill, Stroke::new(1.0 + 0.8 * t_on, border_col));

    if t_on > 0.05 {
        let bar = Rect::from_min_size(
            pos2(rect.left() + 1.5, rect.top() + 18.0),
            vec2(3.5, (rect.height() - 36.0) * t_on),
        );
        p.rect_filled(bar, 2.0, acc);
    }

    let tile = Rect::from_min_size(rect.min + vec2(PAD, PAD), vec2(54.0, 54.0));
    p.rect(
        tile,
        14.0,
        alpha(acc, (50.0 + 75.0 * t_on) as u8),
        Stroke::new(1.0, alpha(acc, (90.0 + 110.0 * t_on) as u8)),
    );
    p.text(tile.center(), Align2::CENTER_CENTER, icon(ws), FontId::proportional(27.0), Color32::WHITE);
    p.text(pos2(tile.right() + 14.0, tile.top() + 3.0), Align2::LEFT_TOP, ws.title(), FontId::proportional(20.0), TEXT);
    p.text(pos2(tile.right() + 14.0, tile.top() + 30.0), Align2::LEFT_TOP, ws.cost_hint(), FontId::proportional(12.0), MUTED);

    let c = pos2(rect.right() - PAD - 12.0, rect.top() + PAD + 12.0);
    p.circle(c, 13.0, alpha(acc, (255.0 * t_on) as u8), Stroke::new(2.0, mix(BORDER, acc, t_on)));
    if t_on > 0.5 {
        p.text(c, Align2::CENTER_CENTER, "✔", FontId::proportional(13.0), Color32::from_rgb(10, 8, 9));
    }
    let key = Rect::from_center_size(pos2(c.x - 32.0, c.y), vec2(20.0, 20.0));
    p.rect_stroke(key, 5.0, Stroke::new(1.0, BORDER));
    p.text(key.center(), Align2::CENTER_CENTER, format!("{}", ws.idx() + 1), FontId::monospace(11.5), MUTED);

    let dr = Rect::from_min_max(
        pos2(rect.left() + PAD, tile.bottom() + 14.0),
        pos2(rect.right() - PAD, rect.bottom() - PAD - 26.0),
    );
    let font = FontId::proportional(13.5);
    let mut y = dr.top();
    for line in wrap_lines(&p, ws.description(), &font, dr.width()) {
        if y + 15.0 > dr.bottom() {
            break;
        }
        p.text(pos2(dr.left(), y), Align2::LEFT_TOP, line, font.clone(), DESC);
        y += 17.0;
    }

    let cy = rect.bottom() - PAD - 11.0;
    let meters_w = 3.0 * 62.0 + 2.0 * 6.0;
    let meters_left = rect.right() - PAD - meters_w;
    let mut x = rect.left() + PAD;
    for tag in tags(ws) {
        let g = p.layout_no_wrap(tag.to_string(), FontId::proportional(11.5), TEXT);
        let tw = g.size().x + 16.0;
        if x + tw > meters_left - 8.0 {
            break;
        }
        let r = Rect::from_min_size(pos2(x, cy - 11.0), vec2(tw, 22.0));
        p.rect(r, 11.0, alpha(acc, 26), Stroke::new(1.0, alpha(acc, 70)));
        p.text(r.center(), Align2::CENTER_CENTER, *tag, FontId::proportional(11.5), mix(TEXT, acc, 0.35));
        x += tw + 6.0;
    }
    let (g, cpu, ram) = cost(ws);
    let mut mx = meters_left;
    for (label, lvl) in [("GPU", g), ("CPU", cpu), ("RAM", ram)] {
        p.text(pos2(mx, cy), Align2::LEFT_CENTER, label, FontId::proportional(10.5), MUTED);
        for j in 0..3 {
            let col = if (j as u8) < lvl { acc } else { BORDER };
            p.circle_filled(pos2(mx + 32.0 + j as f32 * 10.0, cy), 3.4, col);
        }
        mx += 62.0 + 6.0;
    }
}

fn wrap_lines(p: &Painter, text: &str, font: &FontId, width: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        let w = p.layout_no_wrap(candidate.clone(), font.clone(), TEXT).size().x;
        if w <= width || cur.is_empty() {
            cur = candidate;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn footer(ui: &mut Ui, app: &mut AppState, start: &mut bool) {
    let top = ui.max_rect().top();
    ui.painter().hline(ui.ctx().screen_rect().x_range(), top, Stroke::new(1.0, BORDER));

    let count = app.launcher_pick.iter().filter(|&&b| b).count();
    let score = load_score(&app.launcher_pick);
    let max_score: u32 = Workspace::ALL
        .into_iter()
        .map(|w| {
            let (g, c, r) = cost(w);
            g as u32 * 2 + c as u32 + r as u32
        })
        .sum();
    let segs = if score == 0 { 0 } else { ((score as f32 / max_score as f32) * 5.0).ceil() as usize };
    let (word, col) = match score {
        0 => ("—", MUTED),
        1..=4 => ("Light", Color32::from_rgb(65, 205, 135)),
        5..=9 => ("Moderate", Color32::from_rgb(240, 185, 70)),
        _ => ("Heavy", BRAND_BRIGHT),
    };

    ui.horizontal_centered(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new("ESTIMATED LOAD").size(11.0).color(MUTED).strong());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for i in 0..5 {
                    let (r, _) = ui.allocate_exact_size(vec2(28.0, 8.0), Sense::hover());
                    ui.painter().rect_filled(r, 4.0, if i < segs { col } else { BORDER });
                }
                ui.add_space(8.0);
                ui.label(RichText::new(word).strong().color(col));
            });
            ui.label(RichText::new("Dynamic resource allocation active.").size(11.0).color(MUTED));
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = if count == 0 {
                "Select a workspace".to_string()
            } else {
                format!("Start Engine  ▶   ({count})")
            };

            let fill_col = if count > 0 { BRAND } else { CARD };
            let stroke_col = if count > 0 { BRAND_GLOW } else { BORDER };

            let btn = egui::Button::new(
                RichText::new(label)
                    .size(16.0)
                    .strong()
                    .color(if count > 0 { Color32::WHITE } else { MUTED }),
            )
            .fill(fill_col)
            .stroke(Stroke::new(1.4, stroke_col))
            .rounding(12.0)
            .min_size(vec2(240.0, 48.0));

            if ui.add_enabled(count > 0, btn).clicked() {
                *start = true;
            }
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.checkbox(&mut app.skip_launcher, "Skip this screen next time");
                ui.label(RichText::new("Keys: 1–4 toggle · Enter starts").size(11.0).color(MUTED));
            });
        });
    });
}