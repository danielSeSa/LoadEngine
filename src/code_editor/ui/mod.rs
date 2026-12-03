//! egui UI for the code editor. All state and logic live in `crate::code_editor::logic`.
//!
//! Performance notes:
//! * the highlighted text layout is cached (key = text hash + font + theme), so idle
//!   frames (caret blinking) never re-tokenize the file;
//! * only visible rows are painted (line numbers, guides, matches, squiggles);
//! * auto-save and settings are written only when something actually changed.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use egui::{
    pos2,
    text::{CCursor, CCursorRange, LayoutJob, TextFormat},
    text_edit::TextEditState,
    vec2, Align, Align2, Color32, Event, FontId, Id, Key, Modifiers, Pos2, Rect, RichText, Sense, Shape, Stroke,
};

use crate::code_editor::logic::complete::Kind;
use crate::code_editor::logic::console::Level;
use crate::code_editor::logic::document::Document;
use crate::code_editor::logic::edit;
use crate::code_editor::logic::lexer::{Lang, Tok};
use crate::code_editor::logic::palette::{self, Cmd};
use crate::code_editor::logic::theme::{Theme, ThemeId};
use crate::code_editor::logic::{BottomTab, EDialog, EditorState, PaletteMode};
use crate::app::state::AppState;

// =====================================================================
//  Entry point
// =====================================================================

pub fn code_editor(ctx: &egui::Context, app: &mut AppState) {
    let Some(ed) = app.editor.as_mut() else { return };

    global_shortcuts(ctx, ed);
    let now = ctx.input(|i| i.time);
    if ed.autosave_tick(now) {
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    menu_bar(ctx, ed);
    status_bar(ctx, ed);
    if ed.show_console {
        bottom_panel(ctx, ed);
    }
    if ed.show_explorer {
        explorer_panel(ctx, ed);
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::none().fill(Color32::from_gray(30)))
        .show(ctx, |ui| central(ui, ed));

    palette_ui(ctx, ed);
    dialogs(ctx, ed);

    if ed.settings_dirty && !ctx.input(|i| i.pointer.any_down()) {
        ed.settings_dirty = false;
        ed.save_settings();
    }
}

// =====================================================================
//  Global shortcuts
// =====================================================================

fn global_shortcuts(ctx: &egui::Context, ed: &mut EditorState) {
    if ed.dlg != EDialog::None {
        return;
    }
    let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
    let cs = Modifiers::COMMAND | Modifiers::SHIFT;

    if k(cs, Key::P) {
        ed.open_palette(PaletteMode::Commands);
    } else if k(cs, Key::S) {
        ed.run_cmd(Cmd::SaveAll);
    } else if k(cs, Key::F) {
        ed.run_cmd(Cmd::FindInProject);
    } else if k(Modifiers::COMMAND, Key::P) {
        ed.run_cmd(Cmd::QuickOpen);
    } else if k(Modifiers::COMMAND, Key::S) {
        ed.run_cmd(Cmd::Save);
    } else if k(Modifiers::COMMAND, Key::N) {
        ed.run_cmd(Cmd::NewFile);
    } else if k(Modifiers::COMMAND, Key::W) {
        ed.run_cmd(Cmd::CloseTab);
    } else if k(Modifiers::COMMAND, Key::G) {
        ed.run_cmd(Cmd::GotoLine);
    } else if k(Modifiers::COMMAND, Key::F) {
        ed.run_cmd(Cmd::Find);
    } else if k(Modifiers::COMMAND, Key::B) {
        ed.run_cmd(Cmd::ToggleExplorer);
    } else if k(Modifiers::COMMAND, Key::J) {
        ed.run_cmd(Cmd::ToggleBottom);
    } else if k(Modifiers::COMMAND, Key::Num0) {
        ed.run_cmd(Cmd::FontReset);
    } else if k(Modifiers::COMMAND, Key::Enter) || k(Modifiers::NONE, Key::F5) {
        ed.run_cmd(Cmd::Run);
    } else if k(Modifiers::COMMAND, Key::PageDown) {
        if !ed.docs.is_empty() {
            ed.active = (ed.active + 1) % ed.docs.len();
        }
    } else if k(Modifiers::COMMAND, Key::PageUp) {
        if !ed.docs.is_empty() {
            ed.active = (ed.active + ed.docs.len() - 1) % ed.docs.len();
        }
    } else if k(Modifiers::SHIFT, Key::F3) {
        ed.find_next(false);
    } else if k(Modifiers::NONE, Key::F3) {
        ed.find_next(true);
    } else if k(Modifiers::NONE, Key::F1) {
        ed.run_cmd(Cmd::Help);
    }
}

// =====================================================================
//  Menu bar
// =====================================================================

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

fn cmd_item(ui: &mut egui::Ui, ed: &mut EditorState, label: &str, key: &str, cmd: Cmd, enabled: bool) {
    if item(ui, label, key, enabled) {
        ed.run_cmd(cmd);
    }
}

fn check(on: bool, label: &str) -> String {
    format!("{}  {label}", if on { "✔" } else { "    " })
}

fn menu_bar(ctx: &egui::Context, ed: &mut EditorState) {
    egui::TopBottomPanel::top("code_menu").show(ctx, |ui| {
        egui::menu::bar(ui, |ui| {
            let has = !ed.docs.is_empty();

            ui.menu_button("File", |ui| {
                cmd_item(ui, ed, "New file", "Ctrl+N", Cmd::NewFile, true);
                cmd_item(ui, ed, "New folder…", "", Cmd::NewFolder, true);
                cmd_item(ui, ed, "Open folder…", "", Cmd::OpenFolder, true);
                cmd_item(ui, ed, "Go to file…", "Ctrl+P", Cmd::QuickOpen, true);
                ui.separator();
                ui.menu_button("Open recent", |ui| {
                    if ed.recent.is_empty() {
                        ui.weak("Nothing yet");
                    }
                    let recent = ed.recent.clone();
                    for p in recent {
                        let label = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if ui.button(label).on_hover_text(p.display().to_string()).clicked() {
                            ed.open_file(p);
                            ui.close_menu();
                        }
                    }
                });
                ui.separator();
                cmd_item(ui, ed, "Save", "Ctrl+S", Cmd::Save, has);
                cmd_item(ui, ed, "Save all", "Ctrl+Shift+S", Cmd::SaveAll, has);
                ui.separator();
                cmd_item(ui, ed, "Close tab", "Ctrl+W", Cmd::CloseTab, has);
                cmd_item(ui, ed, "Close all tabs", "", Cmd::CloseAll, has);
            });

            ui.menu_button("Edit", |ui| {
                cmd_item(ui, ed, "Find and replace", "Ctrl+F", Cmd::Find, has);
                cmd_item(ui, ed, "Find in project…", "Ctrl+Shift+F", Cmd::FindInProject, true);
                cmd_item(ui, ed, "Go to line…", "Ctrl+G", Cmd::GotoLine, has);
                ui.separator();
                cmd_item(ui, ed, "Toggle comment", "Ctrl+/", Cmd::ToggleComment, has);
                cmd_item(ui, ed, "Duplicate line", "Ctrl+Shift+D", Cmd::DuplicateLine, has);
                cmd_item(ui, ed, "Delete line", "Ctrl+Shift+K", Cmd::DeleteLine, has);
                cmd_item(ui, ed, "Move line up", "Alt+Up", Cmd::MoveLineUp, has);
                cmd_item(ui, ed, "Move line down", "Alt+Down", Cmd::MoveLineDown, has);
                ui.separator();
                cmd_item(ui, ed, "Trim trailing whitespace", "", Cmd::TrimNow, has);
                ui.weak("Undo / Redo: Ctrl+Z / Ctrl+Y inside the editor");
            });

            ui.menu_button("View", |ui| {
                let (e, c, g) = (ed.show_explorer, ed.show_console, ed.show_guides);
                cmd_item(ui, ed, &check(e, "Explorer"), "Ctrl+B", Cmd::ToggleExplorer, true);
                cmd_item(ui, ed, &check(c, "Console panel"), "Ctrl+J", Cmd::ToggleBottom, true);
                cmd_item(ui, ed, &check(g, "Indent guides"), "", Cmd::ToggleGuides, true);
                ui.separator();
                ui.menu_button("Color theme", |ui| {
                    for t in ThemeId::ALL {
                        if item(ui, &check(ed.theme == t, t.name()), "", true) {
                            ed.run_cmd(Cmd::Theme(t));
                        }
                    }
                });
                cmd_item(ui, ed, "Bigger text", "Ctrl+Wheel", Cmd::FontBigger, true);
                cmd_item(ui, ed, "Smaller text", "Ctrl+Wheel", Cmd::FontSmaller, true);
                cmd_item(ui, ed, "Reset text size", "Ctrl+0", Cmd::FontReset, true);
                ui.separator();
                cmd_item(ui, ed, "Settings…", "", Cmd::Settings, true);
            });

            ui.menu_button("Run", |ui| {
                cmd_item(ui, ed, "Build / check script", "F5", Cmd::Run, has);
            });

            ui.menu_button("Help", |ui| {
                cmd_item(ui, ed, "Shortcuts & tips", "F1", Cmd::Help, true);
            });

            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("› Commands")
                    .on_hover_text("Command palette (Ctrl+Shift+P)")
                    .clicked()
                {
                    ed.open_palette(PaletteMode::Commands);
                }
                if ui.button("🔎 Go to file").on_hover_text("Quick open (Ctrl+P)").clicked() {
                    ed.open_palette(PaletteMode::Files);
                }
            });
        });
    });
}

// =====================================================================
//  Status bar
// =====================================================================

fn status_bar(ctx: &egui::Context, ed: &mut EditorState) {
    let mut goto_line = false;
    let mut show_problems = false;
    let errors: usize = ed.docs.iter().map(|d| d.diagnostics.len()).sum();

    egui::TopBottomPanel::bottom("code_status").exact_height(24.0).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            if let Some(doc) = ed.docs.get(ed.active) {
                let (l, c) = doc.line_col(doc.sel.1);
                if ui.small_button(format!("Ln {}, Col {}", l + 1, c + 1)).on_hover_text("Go to line (Ctrl+G)").clicked() {
                    goto_line = true;
                }
                let n = doc.sel.0.abs_diff(doc.sel.1);
                if n > 0 {
                    ui.label(format!("{n} selected"));
                }
                ui.separator();
                ui.label(format!("{} lines", doc.line_count()));
                ui.separator();
                ui.label(doc.lang.name());
                ui.separator();
                ui.label(format!("Spaces: {}", edit::TAB_WIDTH));
                ui.separator();
                ui.label("UTF-8");
                if doc.is_big() {
                    ui.separator();
                    ui.colored_label(Color32::from_rgb(230, 170, 60), "Large file: highlighting off");
                }
            } else {
                ui.weak("No file open");
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let (txt, col) = if errors == 0 {
                    ("✔ No problems".to_string(), Color32::from_rgb(120, 190, 120))
                } else {
                    (format!("✖ {errors} problem(s)"), Color32::from_rgb(224, 108, 117))
                };
                if ui.small_button(RichText::new(txt).color(col)).on_hover_text("Show problems").clicked() {
                    show_problems = true;
                }
                if ed.auto_save {
                    ui.label("Auto-save on");
                }
                ui.weak(ed.theme.name());
            });
        });
    });

    if goto_line {
        ed.open_palette(PaletteMode::Goto);
    }
    if show_problems {
        ed.show_console = true;
        ed.bottom = BottomTab::Problems;
    }
}

// =====================================================================
//  Bottom panel: console / problems / project search
// =====================================================================

fn bottom_panel(ctx: &egui::Context, ed: &mut EditorState) {
    let mut jump: Option<(PathBuf, usize, usize)> = None;
    let mut run_search = false;
    let mut goto_here: Option<(usize, usize)> = None;
    let problems: usize = ed.docs.iter().map(|d| d.diagnostics.len()).sum();

    egui::TopBottomPanel::bottom("code_bottom").resizable(true).default_height(170.0).min_height(70.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut ed.bottom, BottomTab::Console, "Console");
            let plabel = if problems > 0 { format!("Problems ({problems})") } else { "Problems".to_string() };
            ui.selectable_value(&mut ed.bottom, BottomTab::Problems, plabel);
            ui.selectable_value(&mut ed.bottom, BottomTab::Search, "Search");
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("✕").on_hover_text("Hide panel (Ctrl+J)").clicked() {
                    ed.show_console = false;
                    ed.settings_dirty = true;
                }
                if ed.bottom == BottomTab::Console {
                    if ui.small_button("🗑").on_hover_text("Clear").clicked() {
                        ed.console.clear();
                    }
                    if ui.small_button("📋").on_hover_text("Copy all").clicked() {
                        let t = ed.console.as_text();
                        ctx.output_mut(|o| o.copied_text = t);
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut ed.console.filter).hint_text("Filter…").desired_width(120.0),
                    );
                    ui.checkbox(&mut ed.console.show_error, "Errors");
                    ui.checkbox(&mut ed.console.show_warn, "Warnings");
                    ui.checkbox(&mut ed.console.show_info, "Info");
                }
            });
        });
        ui.separator();

        match ed.bottom {
            BottomTab::Console => {
                let filter = ed.console.filter.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .id_source("code_console_scroll")
                    .auto_shrink([false, false])
                    .stick_to_bottom(ed.console.auto_scroll)
                    .show(ui, |ui| {
                        for e in ed.console.entries.iter() {
                            if !ed.console.is_visible(e.level) {
                                continue;
                            }
                            if !filter.is_empty() && !e.text.to_lowercase().contains(&filter) {
                                continue;
                            }
                            let color = match e.level {
                                Level::Info => Color32::from_gray(190),
                                Level::Build => Color32::from_rgb(120, 170, 255),
                                Level::Success => Color32::from_rgb(120, 200, 120),
                                Level::Warn => Color32::from_rgb(230, 190, 80),
                                Level::Error => Color32::from_rgb(235, 110, 110),
                            };
                            let r = ui.add(
                                egui::Label::new(RichText::new(&e.text).monospace().color(color)).sense(Sense::click()),
                            );
                            if r.clicked() {
                                if let Some(g) = e.goto {
                                    goto_here = Some(g);
                                }
                            }
                        }
                    });
            }
            BottomTab::Problems => {
                egui::ScrollArea::vertical().id_source("code_problems_scroll").auto_shrink([false, false]).show(ui, |ui| {
                    let mut any = false;
                    for d in ed.docs.iter() {
                        for p in d.diagnostics.iter() {
                            any = true;
                            let text = format!("✖ {}:{}:{}   {}", d.name(), p.line + 1, p.col + 1, p.message);
                            let r = ui.add(
                                egui::Label::new(
                                    RichText::new(text).monospace().color(Color32::from_rgb(235, 110, 110)),
                                )
                                .sense(Sense::click()),
                            );
                            if r.clicked() {
                                jump = Some((d.path.clone(), p.line, p.col));
                            }
                        }
                    }
                    if !any {
                        ui.weak("No problems found in the open files ✔");
                    }
                });
            }
            BottomTab::Search => {
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut ed.search.query)
                            .hint_text("Search in all project files…")
                            .desired_width(320.0),
                    );
                    if ed.focus_search {
                        r.request_focus();
                        ed.focus_search = false;
                    }
                    ui.toggle_value(&mut ed.search.case, "Aa").on_hover_text("Match case");
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if ui.button("Search").clicked() || enter {
                        run_search = true;
                    }
                    if ed.search.searched {
                        let n = ed.search.results.len();
                        let more = if ed.search.truncated { "+ (limit reached)" } else { "" };
                        ui.weak(format!("{n}{more} result(s)"));
                    }
                });
                egui::ScrollArea::vertical().id_source("code_search_scroll").auto_shrink([false, false]).show(ui, |ui| {
                    for h in ed.search.results.iter() {
                        let text = format!("{}:{}   {}", ed.rel_path(&h.path), h.line + 1, h.text);
                        if ui.add(egui::Label::new(RichText::new(text).monospace()).sense(Sense::click())).clicked() {
                            jump = Some((h.path.clone(), h.line, h.col));
                        }
                    }
                    if ed.search.searched && ed.search.results.is_empty() {
                        ui.weak("No results");
                    }
                });
            }
        }
    });

    if let Some((p, l, c)) = jump {
        ed.open_at(p, l, c);
    }
    if let Some((l, c)) = goto_here {
        ed.goto(l, c);
    }
    if run_search {
        ed.search_project();
    }
}

// =====================================================================
//  Explorer
// =====================================================================

enum ExpAct {
    Open(PathBuf),
    Toggle(PathBuf),
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    Delete(PathBuf),
    CopyPath(PathBuf),
}

fn file_icon(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "les" => "🎮",
        "png" | "jpg" | "jpeg" | "bmp" | "tga" => "🖼",
        "json" | "toml" | "cfg" | "ini" | "yaml" | "yml" => "⚙",
        _ => "📄",
    }
}

fn explorer_panel(ctx: &egui::Context, ed: &mut EditorState) {
    let mut act: Option<ExpAct> = None;
    let mut refilter = false;
    let proj_name = ed
        .project_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_uppercase())
        .unwrap_or_else(|| ed.project_dir.display().to_string());
    let active_path = ed.docs.get(ed.active).map(|d| d.path.clone());
    let root = ed.project_dir.clone();

    egui::SidePanel::left("code_explorer").default_width(230.0).min_width(150.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(proj_name).small().strong());
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("⊟").on_hover_text("Collapse all folders").clicked() {
                    ed.collapse_all();
                }
                if ui.small_button("⟳").on_hover_text("Refresh").clicked() {
                    ed.refresh_files();
                }
                if ui.small_button("📁+").on_hover_text("New folder").clicked() {
                    act = Some(ExpAct::NewFolder(root.clone()));
                }
                if ui.small_button("📄+").on_hover_text("New file").clicked() {
                    act = Some(ExpAct::NewFile(root.clone()));
                }
            });
        });
        let r = ui.add(
            egui::TextEdit::singleline(&mut ed.explorer_filter).hint_text("Filter files…").desired_width(f32::INFINITY),
        );
        if r.changed() {
            refilter = true;
        }
        ui.separator();

        egui::ScrollArea::vertical().id_source("code_explorer_scroll").auto_shrink([false, false]).show(ui, |ui| {
            if ed.tree.is_empty() {
                ui.weak("This folder is empty. Use 📄+ to create a file.");
            }
            for row in ed.tree.iter() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(row.depth as f32 * 12.0);
                    let icon = if row.is_dir {
                        if row.open {
                            "▾ 📂"
                        } else {
                            "▸ 📁"
                        }
                    } else {
                        file_icon(&row.name)
                    };
                    let selected = !row.is_dir && active_path.as_ref() == Some(&row.path);
                    let r = ui.selectable_label(selected, format!("{icon} {}", row.name));
                    if r.clicked() {
                        act = Some(if row.is_dir {
                            ExpAct::Toggle(row.path.clone())
                        } else {
                            ExpAct::Open(row.path.clone())
                        });
                    }
                    r.context_menu(|ui| {
                        let dir = if row.is_dir {
                            row.path.clone()
                        } else {
                            row.path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| root.clone())
                        };
                        if ui.button("New file here").clicked() {
                            act = Some(ExpAct::NewFile(dir.clone()));
                            ui.close_menu();
                        }
                        if ui.button("New folder here").clicked() {
                            act = Some(ExpAct::NewFolder(dir.clone()));
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Rename…").clicked() {
                            act = Some(ExpAct::Rename(row.path.clone()));
                            ui.close_menu();
                        }
                        if ui.button("Delete…").clicked() {
                            act = Some(ExpAct::Delete(row.path.clone()));
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Copy path").clicked() {
                            act = Some(ExpAct::CopyPath(row.path.clone()));
                            ui.close_menu();
                        }
                    });
                });
            }
        });
    });

    if refilter {
        ed.rebuild_tree();
    }
    match act {
        Some(ExpAct::Open(p)) => ed.open_file(p),
        Some(ExpAct::Toggle(p)) => ed.toggle_dir(&p),
        Some(ExpAct::NewFile(dir)) => {
            ed.dlg_text = "new_script".into();
            ed.dlg_error = None;
            ed.dlg = EDialog::NewItem { dir, is_dir: false };
        }
        Some(ExpAct::NewFolder(dir)) => {
            ed.dlg_text = "new_folder".into();
            ed.dlg_error = None;
            ed.dlg = EDialog::NewItem { dir, is_dir: true };
        }
        Some(ExpAct::Rename(p)) => {
            ed.dlg_text = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            ed.dlg_error = None;
            ed.dlg = EDialog::Rename(p);
        }
        Some(ExpAct::Delete(p)) => {
            ed.dlg_error = None;
            ed.dlg = EDialog::Delete(p);
        }
        Some(ExpAct::CopyPath(p)) => {
            ctx.output_mut(|o| o.copied_text = p.display().to_string());
        }
        None => {}
    }
}

// =====================================================================
//  Central area: tabs, toolbar, find bar, editor
// =====================================================================

fn central(ui: &mut egui::Ui, ed: &mut EditorState) {
    tab_bar(ui, ed);
    if ed.docs.is_empty() {
        welcome(ui, ed);
        return;
    }
    ed.active = ed.active.min(ed.docs.len() - 1);
    toolbar(ui, ed);
    if ed.find.open {
        find_bar(ui, ed);
    }
    editor_view(ui, ed);
}

fn tab_bar(ui: &mut egui::Ui, ed: &mut EditorState) {
    let mut select: Option<usize> = None;
    let mut close: Option<usize> = None;
    let mut save_idx: Option<usize> = None;
    let mut copy: Option<String> = None;
    let mut new_file = false;

    egui::ScrollArea::horizontal().id_source("code_tabs").auto_shrink([false, true]).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (i, d) in ed.docs.iter().enumerate() {
                let dot = if d.dirty { " ●" } else { "" };
                let text = format!("{}{dot}", d.name());
                let r = ui.selectable_label(i == ed.active, text).on_hover_text(d.path.display().to_string());
                if r.clicked() {
                    select = Some(i);
                }
                if r.middle_clicked() {
                    close = Some(i);
                }
                r.context_menu(|ui| {
                    if ui.button("Save").clicked() {
                        save_idx = Some(i);
                        ui.close_menu();
                    }
                    if ui.button("Close").clicked() {
                        close = Some(i);
                        ui.close_menu();
                    }
                    if ui.button("Copy path").clicked() {
                        copy = Some(d.path.display().to_string());
                        ui.close_menu();
                    }
                });
                if ui.small_button("✕").on_hover_text("Close").clicked() {
                    close = Some(i);
                }
                ui.add_space(6.0);
            }
            if ui.button("＋").on_hover_text("New file (Ctrl+N)").clicked() {
                new_file = true;
            }
        });
    });

    if let Some(i) = select {
        ed.active = i;
    }
    if let Some(i) = save_idx {
        ed.active = i;
        ed.save_active();
    }
    if let Some(i) = close {
        ed.request_close(i);
    }
    if let Some(t) = copy {
        ui.ctx().output_mut(|o| o.copied_text = t);
    }
    if new_file {
        ed.new_file();
    }
}

fn welcome(ui: &mut egui::Ui, ed: &mut EditorState) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.18);
        ui.heading("Code editor");
        ui.label("Write and organize your game scripts.");
        ui.add_space(14.0);
        if ui.add_sized([240.0, 38.0], egui::Button::new("📄  New file")).clicked() {
            ed.new_file();
        }
        ui.add_space(4.0);
        if ui.add_sized([240.0, 38.0], egui::Button::new("🔎  Go to file…")).clicked() {
            ed.open_palette(PaletteMode::Files);
        }
        ui.add_space(4.0);
        if ui.add_sized([240.0, 38.0], egui::Button::new("📂  Open folder…")).clicked() {
            ed.run_cmd(Cmd::OpenFolder);
        }
        if !ed.recent.is_empty() {
            ui.add_space(14.0);
            ui.label(RichText::new("Recent files").strong());
            let recent = ed.recent.clone();
            for p in recent.into_iter().take(6) {
                let label = ed.rel_path(&p);
                if ui.link(label).on_hover_text(p.display().to_string()).clicked() {
                    ed.open_file(p);
                }
            }
        }
        ui.add_space(16.0);
        ui.weak("Ctrl+P  open a file      Ctrl+Shift+P  all commands      F1  help");
    });
}

fn toolbar(ui: &mut egui::Ui, ed: &mut EditorState) {
    let mut chosen: Option<Lang> = None;
    ui.horizontal(|ui| {
        if ui.button("▶ Run").on_hover_text("Build / check the script (F5)").clicked() {
            ed.run_active();
        }
        if ui.button("💾 Save").on_hover_text("Save (Ctrl+S)").clicked() {
            ed.save_active();
        }
        if ui.button("🔍 Find").on_hover_text("Find and replace (Ctrl+F)").clicked() {
            ed.run_cmd(Cmd::Find);
        }
        ui.separator();
        let (rel, cur) = {
            let d = &ed.docs[ed.active];
            (ed.rel_path(&d.path), d.lang)
        };
        ui.weak(rel);
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_source("code_lang").selected_text(cur.name()).show_ui(ui, |ui| {
                for l in Lang::ALL {
                    if ui.selectable_label(cur == l, l.name()).clicked() {
                        chosen = Some(l);
                    }
                }
            });
            ui.weak("Syntax:");
        });
    });
    if let Some(l) = chosen {
        let d = &mut ed.docs[ed.active];
        d.lang = l;
        d.refresh();
    }
    ui.add_space(2.0);
}

fn find_bar(ui: &mut egui::Ui, ed: &mut EditorState) {
    if let Some(d) = ed.docs.get(ed.active) {
        ed.find.refresh(d.id, d.rev, &d.text);
    }
    let total = ed.find.ranges.len();
    let cur = ed.docs.get(ed.active).and_then(|d| {
        let lo = d.sel.0.min(d.sel.1);
        ed.find.ranges.iter().position(|r| r.0 >= lo)
    });

    let mut next = false;
    let mut prev = false;
    let mut replace_one = false;
    let mut replace_all = false;
    let mut close = false;

    egui::Frame::none().fill(Color32::from_gray(38)).inner_margin(6.0_f32).show(ui, |ui| {
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut ed.find.query).hint_text("Find").desired_width(220.0),
            );
            if ed.find.focus_query {
                r.request_focus();
                ed.find.focus_query = false;
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                if ui.input(|i| i.modifiers.shift) {
                    prev = true;
                } else {
                    next = true;
                }
                r.request_focus();
            }
            if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Escape)) {
                close = true;
            }
            ui.toggle_value(&mut ed.find.case_sensitive, "Aa").on_hover_text("Match case");
            ui.toggle_value(&mut ed.find.whole_word, "W").on_hover_text("Whole word");
            let label = if ed.find.query.is_empty() {
                String::new()
            } else if total == 0 {
                "No results".to_string()
            } else {
                format!("{} of {total}", cur.map_or(1, |c| c + 1))
            };
            ui.label(label);
            if ui.small_button("↑").on_hover_text("Previous (Shift+F3)").clicked() {
                prev = true;
            }
            if ui.small_button("↓").on_hover_text("Next (F3)").clicked() {
                next = true;
            }
            ui.separator();
            ui.add(egui::TextEdit::singleline(&mut ed.find.replace).hint_text("Replace with").desired_width(180.0));
            if ui.button("Replace").clicked() {
                replace_one = true;
            }
            if ui.button("All").on_hover_text("Replace all").clicked() {
                replace_all = true;
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("✕").on_hover_text("Close (Esc)").clicked() {
                    close = true;
                }
            });
        });
    });

    if next {
        ed.find_next(true);
    }
    if prev {
        ed.find_next(false);
    }
    if replace_one {
        ed.replace_current();
    }
    if replace_all {
        ed.replace_all();
    }
    if close {
        ed.find.open = false;
    }
}

// =====================================================================
//  The text editor itself
// =====================================================================

fn editor_view(ui: &mut egui::Ui, ed: &mut EditorState) {
    let ctx = ui.ctx().clone();
    let th = ed.theme.theme();
    let active = ed.active;
    let id = Id::new(("code_editor", ed.docs[active].id));

    // Ctrl + mouse wheel changes the text size
    if ui.ui_contains_pointer() && ctx.input(|i| i.modifiers.command) {
        let z = ctx.input(|i| i.zoom_delta());
        if (z - 1.0).abs() > 0.001 {
            ed.change_font(ed.font_size * z);
        }
    }
    let font = FontId::monospace(ed.font_size);

    // 1) selection / jump requested by Find, goto, palette ...
    let mut scroll_to: Option<(usize, Option<Align>)> = None;
    if let Some((a, b)) = ed.pending_select.take() {
        set_selection(&ctx, id, a, b);
        ed.docs[active].sel = (a, b);
        ctx.memory_mut(|m| m.request_focus(id));
        scroll_to = Some((b, Some(Align::Center)));
    }

    // 2) Tab / Enter / auto-close / comments / line operations / completion keys
    let (key_changed, manual) = handle_keys(&ctx, id, ed);
    if key_changed {
        let d = &mut ed.docs[active];
        d.dirty = true;
        d.refresh();
        if scroll_to.is_none() {
            scroll_to = Some((d.sel.1, None));
        }
    }

    // 3) metrics
    let avail = ui.available_size();
    let row_h = ui.fonts(|f| f.row_height(&font));
    let rows = ((avail.y / row_h) as usize).max(10);
    let char_w = ui.fonts(|f| f.glyph_width(&font, '0'));
    let dpi = ctx.pixels_per_point();

    let show_guides = ed.show_guides;
    let theme_id = ed.theme as u8;
    let ranges: &[(usize, usize)] = if ed.find.open { &ed.find.ranges } else { &[] };
    let mut cache = ed.layout_cache.take();
    let mut caret_pos: Option<Pos2> = None;
    let mut text_changed = key_changed;

    let doc = &mut ed.docs[active];
    let digits = doc.line_count().to_string().len().max(3);
    let gutter_w = (char_w * digits as f32 + 28.0).ceil();
    let text_width = (avail.x - gutter_w - 8.0).max(100.0);
    let doc_id = doc.id;
    let lang = doc.lang;
    let big = doc.is_big();

    egui::Frame::none().fill(th.bg).show(ui, |ui| {
        ui.set_min_size(avail);

        egui::ScrollArea::vertical().id_source(("editor_vscroll", doc_id)).auto_shrink([false, false]).show(ui, |ui| {
            let clip = ui.clip_rect();
            let origin = ui.cursor().min;

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(gutter_w);
                ui.visuals_mut().selection.bg_fill = th.selection;

                let mut layouter = |ui: &egui::Ui, text: &str, _wrap: f32| -> Arc<egui::Galley> {
                    let mut h = DefaultHasher::new();
                    text.hash(&mut h);
                    font.size.to_bits().hash(&mut h);
                    dpi.to_bits().hash(&mut h);
                    theme_id.hash(&mut h);
                    (lang as u8).hash(&mut h);
                    big.hash(&mut h);
                    let key = h.finish();
                    if let Some((k, g)) = &cache {
                        if *k == key {
                            return g.clone();
                        }
                    }
                    let g = ui.fonts(|f| f.layout_job(highlight_job(text, &font, &th, lang, big)));
                    cache = Some((key, g.clone()));
                    g
                };

                let out = egui::ScrollArea::horizontal()
                    .id_source(("editor_hscroll", doc_id))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let out = egui::TextEdit::multiline(&mut doc.text)
                            .id(id)
                            .font(font.clone())
                            .frame(false)
                            .lock_focus(true)
                            .desired_width(text_width)
                            .desired_rows(rows)
                            .layouter(&mut layouter)
                            .show(ui);

                        if let Some((idx, align)) = scroll_to {
                            let cur = out.galley.from_ccursor(CCursor::new(idx));
                            let r = out.galley.pos_from_cursor(&cur).translate(out.galley_pos.to_vec2());
                            ui.scroll_to_rect(r.expand2(vec2(1.0, 0.0)), align);
                        }
                        out
                    })
                    .inner;

                let galley = out.galley.clone();
                let pos = out.galley_pos;
                if let Some(r) = out.cursor_range {
                    doc.sel = (r.secondary.ccursor.index, r.primary.ccursor.index);
                }
                if out.response.changed() {
                    text_changed = true;
                    doc.dirty = true;
                    doc.refresh();
                }

                let painter = ui.painter();
                let full_h = galley.size().y.max(avail.y);
                let caret_row = galley.from_ccursor(CCursor::new(doc.sel.1)).rcursor.row;

                // current line
                if let Some(row) = galley.rows.get(caret_row) {
                    let y0 = pos.y + row.rect.min.y;
                    let y1 = pos.y + row.rect.max.y;
                    painter.rect_filled(
                        Rect::from_min_max(pos2(origin.x, y0), pos2(clip.right(), y1)),
                        0.0,
                        th.fg.gamma_multiply(0.06),
                    );
                }

                // find matches, bracket pair, indent guides, error squiggles
                let bracket = doc.match_bracket(doc.sel.1);
                paint_overlays(painter, &galley, pos, clip, &th, doc, ranges, show_guides, char_w, bracket);

                // caret position for the completion popup
                let cr = galley.pos_from_cursor(&galley.from_ccursor(CCursor::new(doc.sel.1)));
                caret_pos = Some(cr.translate(pos.to_vec2()).left_bottom() + vec2(0.0, 2.0));

                // gutter (drawn last so it covers anything that spills over when scrolled sideways)
                painter.rect_filled(
                    Rect::from_min_max(pos2(origin.x, origin.y), pos2(origin.x + gutter_w, origin.y + full_h)),
                    0.0,
                    th.gutter_bg,
                );
                let err_lines: Vec<usize> = doc.diagnostics.iter().map(|d| d.line).collect();
                for (i, row) in galley.rows.iter().enumerate() {
                    let y = pos.y + row.rect.min.y;
                    if y + row.rect.height() < clip.top() || y > clip.bottom() {
                        continue;
                    }
                    let color = if err_lines.contains(&i) {
                        th.error
                    } else if i == caret_row {
                        th.gutter_active
                    } else {
                        th.gutter_fg
                    };
                    painter.text(
                        pos2(origin.x + gutter_w - 12.0, y),
                        Align2::RIGHT_TOP,
                        (i + 1).to_string(),
                        font.clone(),
                        color,
                    );
                }
            });
        });
    });

    ed.layout_cache = cache;
    ed.update_completion(text_changed, manual);
    if let Some(anchor) = caret_pos {
        completion_popup(&ctx, ed, anchor, id, &th);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_overlays(
    p: &egui::Painter,
    galley: &egui::Galley,
    pos: Pos2,
    clip: Rect,
    th: &Theme,
    doc: &Document,
    ranges: &[(usize, usize)],
    guides: bool,
    char_w: f32,
    bracket: Option<(usize, usize)>,
) {
    if galley.rows.is_empty() {
        return;
    }
    let top = (clip.top() - pos.y).max(0.0);
    let bot = (clip.bottom() - pos.y).max(0.0);
    let c0 = galley.cursor_from_pos(vec2(0.0, top));
    let c1 = galley.cursor_from_pos(vec2(1.0e7, bot));
    let (i0, i1) = (c0.ccursor.index, c1.ccursor.index);

    // find matches (visible ones only)
    let sel_lo = doc.sel.0.min(doc.sel.1);
    let sel_hi = doc.sel.0.max(doc.sel.1);
    let start = ranges.partition_point(|r| r.1 < i0);
    for r in ranges[start..].iter() {
        if r.0 > i1 {
            break;
        }
        let a = galley.pos_from_cursor(&galley.from_ccursor(CCursor::new(r.0)));
        let b = galley.pos_from_cursor(&galley.from_ccursor(CCursor::new(r.1)));
        if (a.min.y - b.min.y).abs() > 1.0 {
            continue;
        }
        let rect = Rect::from_min_max(pos2(pos.x + a.min.x, pos.y + a.min.y), pos2(pos.x + b.min.x, pos.y + a.max.y));
        let col = if r.0 == sel_lo && r.1 == sel_hi { th.find_cur } else { th.find_bg };
        p.rect_filled(rect, 2.0, col);
    }

    // matching bracket pair
    if let Some((a, b)) = bracket {
        for idx in [a, b] {
            let r = galley.pos_from_cursor(&galley.from_ccursor(CCursor::new(idx)));
            let rect = Rect::from_min_size(pos2(pos.x + r.min.x, pos.y + r.min.y), vec2(char_w, r.height()));
            p.rect_filled(rect, 2.0, th.bracket_bg);
        }
    }

    // indent guides
    if guides {
        let first = galley.from_ccursor(CCursor::new(i0)).rcursor.row;
        let last = galley.from_ccursor(CCursor::new(i1)).rcursor.row.min(galley.rows.len() - 1);
        let mut last_indent = 0usize;
        for row_i in first..=last {
            let line = doc.line_text(row_i);
            let lead = line.chars().take_while(|c| *c == ' ').count();
            let indent = if line.trim().is_empty() {
                last_indent
            } else {
                last_indent = lead;
                lead
            };
            let row = &galley.rows[row_i];
            let y0 = pos.y + row.rect.min.y;
            let y1 = pos.y + row.rect.max.y;
            for j in 0..(indent / edit::TAB_WIDTH) {
                let x = pos.x + (j * edit::TAB_WIDTH) as f32 * char_w;
                p.line_segment([pos2(x, y0), pos2(x, y1)], Stroke::new(1.0_f32, th.guide));
            }
        }
    }

    // error squiggles
    for d in doc.diagnostics.iter().take(100) {
        let Some(row) = galley.rows.get(d.line) else { continue };
        let y = pos.y + row.rect.max.y - 1.5;
        if y < clip.top() - 10.0 || y > clip.bottom() + 10.0 {
            continue;
        }
        let x0 = pos.x + d.col as f32 * char_w;
        let mut pts: Vec<Pos2> = Vec::with_capacity(8);
        for k in 0..=6 {
            let yy = y + if k % 2 == 0 { 0.0 } else { -2.0 };
            pts.push(pos2(x0 + k as f32 * char_w * 0.35, yy));
        }
        p.add(Shape::line(pts, Stroke::new(1.2_f32, th.error)));
    }
}

fn completion_popup(ctx: &egui::Context, ed: &mut EditorState, anchor: Pos2, editor_id: Id, th: &Theme) {
    if !ed.complete.open || ed.complete.items.is_empty() {
        return;
    }
    let mut clicked: Option<usize> = None;
    egui::Area::new(Id::new("code_complete")).order(egui::Order::Foreground).fixed_pos(anchor).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(230.0);
            for (i, it) in ed.complete.items.iter().enumerate() {
                let (icon, color, tag) = match it.kind {
                    Kind::Snippet => ("▣", th.accent, "snippet"),
                    Kind::Keyword => ("◆", th.color(Tok::Keyword), "keyword"),
                    Kind::Word => ("≡", th.gutter_active, ""),
                };
                ui.horizontal(|ui| {
                    ui.colored_label(color, icon);
                    let r = ui.selectable_label(i == ed.complete.sel, RichText::new(&it.label).monospace());
                    if r.clicked() {
                        clicked = Some(i);
                    }
                    if !tag.is_empty() {
                        ui.weak(tag);
                    }
                });
            }
            ui.separator();
            ui.weak("Tab / Enter = accept   Esc = close");
        });
    });
    if let Some(i) = clicked {
        ed.accept_completion(i);
        if let Some(d) = ed.docs.get(ed.active) {
            set_selection(ctx, editor_id, d.sel.0, d.sel.1);
        }
        ed.pending_select = None;
        ctx.memory_mut(|m| m.request_focus(editor_id));
    }
}

// =====================================================================
//  Keyboard handling (auto-indent, auto-close, tab, comment, lines, completion)
// =====================================================================

/// Returns (text changed, manual completion requested).
fn handle_keys(ctx: &egui::Context, id: Id, ed: &mut EditorState) -> (bool, bool) {
    if !ctx.memory(|m| m.has_focus(id)) {
        ed.complete.open = false;
        return (false, false);
    }
    let manual = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Space));

    // completion popup keys
    if ed.complete.open && !ed.complete.items.is_empty() {
        let (down, up, accept, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter) | i.consume_key(Modifiers::NONE, Key::Tab),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        let n = ed.complete.items.len();
        if down {
            ed.complete.sel = (ed.complete.sel + 1) % n;
            return (false, manual);
        }
        if up {
            ed.complete.sel = (ed.complete.sel + n - 1) % n;
            return (false, manual);
        }
        if accept {
            let i = ed.complete.sel;
            ed.accept_completion(i);
            let s = ed.docs[ed.active].sel;
            set_selection(ctx, id, s.0, s.1);
            ed.pending_select = None;
            return (true, false);
        }
        if esc {
            let (did, caret) = {
                let d = &ed.docs[ed.active];
                (d.id, d.sel.1)
            };
            ed.complete.dismissed = Some((did, caret));
            ed.complete.open = false;
            return (false, manual);
        }
    }

    let (dup, del, mv_up, mv_down, shift_tab, tab, enter, comment, typed) = ctx.input_mut(|i| {
        let dup = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::D);
        let del = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::K);
        let mv_up = i.consume_key(Modifiers::ALT, Key::ArrowUp);
        let mv_down = i.consume_key(Modifiers::ALT, Key::ArrowDown);
        let shift_tab = i.consume_key(Modifiers::SHIFT, Key::Tab);
        let tab = i.consume_key(Modifiers::NONE, Key::Tab);
        let enter = i.consume_key(Modifiers::NONE, Key::Enter);
        let comment = i.consume_key(Modifiers::COMMAND, Key::Slash);

        let mut typed: Vec<char> = Vec::new();
        i.events.retain(|e| match e {
            Event::Text(t) if t.chars().count() == 1 && "([{\")]}".contains(t.as_str()) => {
                typed.push(t.chars().next().unwrap());
                false
            }
            _ => true,
        });
        (dup, del, mv_up, mv_down, shift_tab, tab, enter, comment, typed)
    });

    let marker = ed.docs[ed.active].lang.line_comment();
    let doc = &mut ed.docs[ed.active];
    let mut sel = doc.sel;
    let mut changed = false;

    if dup {
        sel = edit::duplicate_lines(&mut doc.text, sel);
        changed = true;
    }
    if del {
        sel = edit::delete_lines(&mut doc.text, sel);
        changed = true;
    }
    if mv_up {
        sel = edit::move_lines(&mut doc.text, sel, true);
        changed = true;
    }
    if mv_down {
        sel = edit::move_lines(&mut doc.text, sel, false);
        changed = true;
    }
    if shift_tab {
        sel = edit::tab(&mut doc.text, sel, true);
        changed = true;
    } else if tab {
        sel = edit::tab(&mut doc.text, sel, false);
        changed = true;
    }
    if enter {
        let c = edit::newline(&mut doc.text, sel);
        sel = (c, c);
        changed = true;
    }
    if comment {
        sel = edit::toggle_comment(&mut doc.text, sel, marker);
        changed = true;
    }
    for c in typed {
        sel = edit::type_char(&mut doc.text, sel, c);
        changed = true;
    }

    if changed {
        doc.sel = sel;
        set_selection(ctx, id, sel.0, sel.1);
    }
    (changed, manual)
}

/// The only place that depends on egui's internal TextEditState.
fn set_selection(ctx: &egui::Context, id: Id, anchor: usize, caret: usize) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(anchor), CCursor::new(caret))));
    state.store(ctx, id);
}

// =====================================================================
//  Syntax highlighting
// =====================================================================

fn highlight_job(text: &str, font: &FontId, th: &Theme, lang: Lang, big: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    if big || lang == Lang::Plain {
        job.append(text, 0.0, TextFormat { font_id: font.clone(), color: th.color(Tok::Plain), ..Default::default() });
    } else {
        for tok in crate::code_editor::logic::lexer::tokenize(text, lang) {
            job.append(
                &text[tok.start..tok.end],
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: th.color(tok.kind),
                    italics: tok.kind == Tok::Comment,
                    ..Default::default()
                },
            );
        }
    }
    if job.text.is_empty() {
        job.append("", 0.0, TextFormat { font_id: font.clone(), ..Default::default() });
    }
    job
}

// =====================================================================
//  Command palette (Ctrl+P / Ctrl+Shift+P / Ctrl+G)
// =====================================================================

enum Pa {
    Cmd(Cmd),
    File(PathBuf),
    Line(usize),
}

fn palette_ui(ctx: &egui::Context, ed: &mut EditorState) {
    if !ed.palette.open {
        return;
    }
    let (up, down, enter, esc) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });

    let q = ed.palette.query.trim().to_string();
    let mut results: Vec<(String, String, Pa)> = Vec::new();
    match ed.palette.mode {
        PaletteMode::Commands => {
            let mut scored: Vec<(i32, String, String, Cmd)> = Vec::new();
            for c in palette::all() {
                if let Some(s) = palette::fuzzy(&q, c.name) {
                    scored.push((s, c.name.to_string(), c.key.to_string(), c.cmd));
                }
            }
            scored.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, n, k, c) in scored.into_iter().take(12) {
                results.push((n, k, Pa::Cmd(c)));
            }
        }
        PaletteMode::Files => {
            if q.is_empty() {
                for p in ed.recent.iter().take(12) {
                    results.push((ed.rel_path(p), "recent".to_string(), Pa::File(p.clone())));
                }
            } else {
                let mut scored: Vec<(i32, String, PathBuf)> = Vec::new();
                for p in ed.files.iter() {
                    let rel = ed.rel_path(p);
                    if let Some(s) = palette::fuzzy(&q, &rel) {
                        scored.push((s, rel, p.clone()));
                    }
                }
                scored.sort_by(|a, b| b.0.cmp(&a.0));
                for (_, rel, p) in scored.into_iter().take(12) {
                    results.push((rel, String::new(), Pa::File(p)));
                }
            }
        }
        PaletteMode::Goto => {
            let total = ed.docs.get(ed.active).map_or(1, |d| d.line_count());
            if let Ok(n) = q.trim_start_matches(':').trim().parse::<usize>() {
                let n = n.clamp(1, total);
                results.push((format!("Go to line {n}"), format!("of {total}"), Pa::Line(n - 1)));
            }
        }
    }

    let n = results.len();
    if down && n > 0 {
        ed.palette.sel = (ed.palette.sel + 1) % n;
    }
    if up && n > 0 {
        ed.palette.sel = (ed.palette.sel + n - 1) % n;
    }
    ed.palette.sel = ed.palette.sel.min(n.saturating_sub(1));
    let sel = ed.palette.sel;

    let hint = match ed.palette.mode {
        PaletteMode::Commands => "Type a command…",
        PaletteMode::Files => "Search files by name…",
        PaletteMode::Goto => "Type a line number…",
    };
    let mut clicked: Option<usize> = None;

    egui::Window::new("code_palette")
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .anchor(Align2::CENTER_TOP, [0.0, 70.0])
        .default_width(580.0)
        .show(ctx, |ui| {
            ui.set_min_width(580.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut ed.palette.query).hint_text(hint).desired_width(f32::INFINITY),
            );
            if !r.has_focus() {
                r.request_focus();
            }
            if r.changed() {
                ed.palette.sel = 0;
            }
            ui.separator();
            if results.is_empty() {
                ui.weak(if q.is_empty() { "Start typing…" } else { "No matches" });
            }
            for (i, (label, detail, _)) in results.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.selectable_label(i == sel, label.as_str()).clicked() {
                        clicked = Some(i);
                    }
                    if !detail.is_empty() {
                        ui.weak(detail.as_str());
                    }
                });
            }
        });

    let chosen = if enter && n > 0 { Some(sel) } else { clicked };
    if esc {
        ed.palette.open = false;
        return;
    }
    if let Some(i) = chosen {
        ed.palette.open = false;
        if let Some((_, _, act)) = results.into_iter().nth(i) {
            match act {
                Pa::Cmd(c) => ed.run_cmd(c),
                Pa::File(p) => ed.open_file(p),
                Pa::Line(l) => ed.goto(l, 0),
            }
        }
    }
}

// =====================================================================
//  Dialogs
// =====================================================================

fn centered(title: &str) -> egui::Window<'static> {
    egui::Window::new(title.to_string()).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0])
}

fn dialogs(ctx: &egui::Context, ed: &mut EditorState) {
    match ed.dlg.clone() {
        EDialog::None => {}
        EDialog::CloseConfirm(i) => dlg_close(ctx, ed, i),
        EDialog::CloseAllConfirm => dlg_close_all(ctx, ed),
        EDialog::NewItem { dir, is_dir } => dlg_new_item(ctx, ed, dir, is_dir),
        EDialog::Rename(p) => dlg_rename(ctx, ed, p),
        EDialog::Delete(p) => dlg_delete(ctx, ed, p),
        EDialog::OpenFolder => dlg_open_folder(ctx, ed),
        EDialog::Settings => dlg_settings(ctx, ed),
        EDialog::Help => dlg_help(ctx, ed),
    }
}

fn dlg_close(ctx: &egui::Context, ed: &mut EditorState, i: usize) {
    if i >= ed.docs.len() {
        ed.dlg = EDialog::None;
        return;
    }
    let name = ed.docs[i].name();
    let mut save = false;
    let mut discard = false;
    let mut cancel = false;
    centered("Unsaved changes").show(ctx, |ui| {
        ui.label(format!("“{name}” has changes that are not saved."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Save & close").strong()).clicked() {
                save = true;
            }
            if ui.button("Close without saving").clicked() {
                discard = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if save {
        ed.active = i;
        ed.save_active();
        if !ed.docs[i].dirty {
            ed.close_tab(i);
        }
        ed.dlg = EDialog::None;
    } else if discard {
        ed.close_tab(i);
        ed.dlg = EDialog::None;
    } else if cancel {
        ed.dlg = EDialog::None;
    }
}

fn dlg_close_all(ctx: &egui::Context, ed: &mut EditorState) {
    let count = ed.docs.iter().filter(|d| d.dirty).count();
    let mut save = false;
    let mut discard = false;
    let mut cancel = false;
    centered("Unsaved changes").show(ctx, |ui| {
        ui.label(format!("{count} file(s) have changes that are not saved."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Save all & close").strong()).clicked() {
                save = true;
            }
            if ui.button("Close without saving").clicked() {
                discard = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if save {
        ed.save_all();
        if ed.docs.iter().all(|d| !d.dirty) {
            ed.docs.clear();
            ed.active = 0;
            ed.settings_dirty = true;
        }
        ed.dlg = EDialog::None;
    } else if discard {
        ed.docs.clear();
        ed.active = 0;
        ed.settings_dirty = true;
        ed.dlg = EDialog::None;
    } else if cancel {
        ed.dlg = EDialog::None;
    }
}

/// Name field shared by "new" and "rename". Returns (confirmed, cancelled).
fn name_dialog(ctx: &egui::Context, ed: &mut EditorState, title: &str, label: &str, ok_text: &str) -> (bool, bool) {
    let mut ok = false;
    let mut cancel = false;
    centered(title).show(ctx, |ui| {
        ui.label(label);
        let r = ui.add(egui::TextEdit::singleline(&mut ed.dlg_text).desired_width(280.0));
        if !r.has_focus() && !ctx.input(|i| i.pointer.any_down()) {
            r.request_focus();
        }
        if r.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
            ok = true;
        }
        if let Some(e) = &ed.dlg_error {
            ui.colored_label(Color32::from_rgb(235, 110, 110), e.as_str());
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new(ok_text).strong()).clicked() {
                ok = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    (ok, cancel)
}

fn dlg_new_item(ctx: &egui::Context, ed: &mut EditorState, dir: PathBuf, is_dir: bool) {
    let title = if is_dir { "New folder" } else { "New file" };
    let label = if is_dir {
        format!("Folder name (inside {})", ed.rel_path(&dir))
    } else {
        format!("File name (inside {}). Without an extension, .les is added.", ed.rel_path(&dir))
    };
    let (ok, cancel) = name_dialog(ctx, ed, title, &label, "Create");
    if ok {
        let name = ed.dlg_text.clone();
        match ed.create_item(&dir, &name, is_dir) {
            Ok(()) => ed.dlg = EDialog::None,
            Err(e) => ed.dlg_error = Some(e),
        }
    } else if cancel {
        ed.dlg = EDialog::None;
    }
}

fn dlg_rename(ctx: &egui::Context, ed: &mut EditorState, path: PathBuf) {
    let (ok, cancel) = name_dialog(ctx, ed, "Rename", "New name", "Rename");
    if ok {
        let name = ed.dlg_text.clone();
        match ed.rename_item(&path, &name) {
            Ok(()) => ed.dlg = EDialog::None,
            Err(e) => ed.dlg_error = Some(e),
        }
    } else if cancel {
        ed.dlg = EDialog::None;
    }
}

fn dlg_delete(ctx: &egui::Context, ed: &mut EditorState, path: PathBuf) {
    let rel = ed.rel_path(&path);
    let is_dir = path.is_dir();
    let mut yes = false;
    let mut cancel = false;
    centered("Delete").show(ctx, |ui| {
        ui.label(format!("Delete “{rel}”?"));
        if is_dir {
            ui.colored_label(Color32::from_rgb(235, 170, 80), "The folder and everything inside it will be removed.");
        }
        ui.weak("This cannot be undone.");
        if let Some(e) = &ed.dlg_error {
            ui.colored_label(Color32::from_rgb(235, 110, 110), e.as_str());
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Delete").color(Color32::from_rgb(235, 110, 110)).strong()).clicked() {
                yes = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if yes {
        match ed.delete_item(&path) {
            Ok(()) => ed.dlg = EDialog::None,
            Err(e) => ed.dlg_error = Some(e),
        }
    } else if cancel {
        ed.dlg = EDialog::None;
    }
}

fn dlg_open_folder(ctx: &egui::Context, ed: &mut EditorState) {
    let mut nav: Option<PathBuf> = None;
    let mut up = false;
    let mut use_dir = false;
    let mut cancel = false;
    egui::Window::new("Open folder")
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label("Pick the folder that contains your scripts.");
            if !ed.folder.drives.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for d in ed.folder.drives.iter() {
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
                let r = ui.add(egui::TextEdit::singleline(&mut ed.folder.text).desired_width(ui.available_width()));
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    let p = PathBuf::from(ed.folder.text.trim());
                    if p.is_dir() {
                        nav = Some(p);
                    } else {
                        ed.folder.error = Some("That folder does not exist".into());
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height(280.0).auto_shrink([false, false]).show(ui, |ui| {
                if let Some(e) = &ed.folder.error {
                    ui.colored_label(Color32::LIGHT_RED, e.as_str());
                }
                if ed.folder.dirs.is_empty() && ed.folder.error.is_none() {
                    ui.weak("No sub-folders here");
                }
                for name in ed.folder.dirs.iter() {
                    if ui.selectable_label(false, format!("📁 {name}")).clicked() {
                        nav = Some(ed.folder.dir.join(name));
                    }
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Use this folder").strong()).clicked() {
                    use_dir = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
    if up {
        ed.folder.up();
    }
    if let Some(p) = nav {
        ed.folder.go(p);
    }
    if cancel {
        ed.dlg = EDialog::None;
    } else if use_dir {
        let dir = ed.folder.dir.clone();
        match ed.set_project(dir) {
            Ok(()) => ed.dlg = EDialog::None,
            Err(e) => ed.folder.error = Some(e),
        }
    }
}

fn dlg_settings(ctx: &egui::Context, ed: &mut EditorState) {
    let mut close = false;
    centered("Editor settings").show(ctx, |ui| {
        egui::Grid::new("code_settings_grid").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            ui.label("Color theme");
            egui::ComboBox::from_id_source("code_theme_combo").selected_text(ed.theme.name()).show_ui(ui, |ui| {
                for t in ThemeId::ALL {
                    if ui.selectable_label(ed.theme == t, t.name()).clicked() {
                        ed.theme = t;
                        ed.settings_dirty = true;
                    }
                }
            });
            ui.end_row();

            ui.label("Text size");
            if ui.add(egui::Slider::new(&mut ed.font_size, 9.0..=40.0)).changed() {
                ed.settings_dirty = true;
            }
            ui.end_row();

            ui.label("Auto-save");
            if ui.checkbox(&mut ed.auto_save, "Save changed files every few seconds").changed() {
                ed.settings_dirty = true;
            }
            ui.end_row();

            ui.label("On save");
            if ui.checkbox(&mut ed.trim_on_save, "Trim trailing spaces, end file with a new line").changed() {
                ed.settings_dirty = true;
            }
            ui.end_row();

            ui.label("Indent guides");
            if ui.checkbox(&mut ed.show_guides, "Show vertical guide lines").changed() {
                ed.settings_dirty = true;
            }
            ui.end_row();
        });
        ui.add_space(8.0);
        ui.weak("Settings are saved automatically.");
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if close {
        ed.dlg = EDialog::None;
    }
}

fn dlg_help(ctx: &egui::Context, ed: &mut EditorState) {
    let mut close = false;
    centered("Shortcuts & tips").show(ctx, |ui| {
        egui::Grid::new("code_help_grid").num_columns(2).spacing([20.0, 4.0]).show(ui, |ui| {
            for (k, d) in [
                ("Ctrl+P", "Go to file (type part of the name)"),
                ("Ctrl+Shift+P", "Command palette (every command)"),
                ("Ctrl+G", "Go to line"),
                ("Ctrl+F / F3", "Find and replace / next result"),
                ("Ctrl+Shift+F", "Search in all project files"),
                ("Ctrl+S / Ctrl+Shift+S", "Save / save all"),
                ("Ctrl+N / Ctrl+W", "New file / close tab"),
                ("Ctrl+PageUp / PageDown", "Previous / next tab"),
                ("F5 or Ctrl+Enter", "Build / check the script"),
                ("Ctrl+Space", "Show suggestions"),
                ("Tab / Enter", "Accept a suggestion"),
                ("Ctrl+/", "Comment / uncomment lines"),
                ("Ctrl+Shift+D", "Duplicate line"),
                ("Ctrl+Shift+K", "Delete line"),
                ("Alt+Up / Alt+Down", "Move line up / down"),
                ("Tab / Shift+Tab", "Indent / outdent selection"),
                ("Ctrl+B / Ctrl+J", "Show or hide explorer / console"),
                ("Ctrl+Wheel", "Change text size (Ctrl+0 resets)"),
            ] {
                ui.label(RichText::new(k).strong());
                ui.label(d);
                ui.end_row();
            }
        });
        ui.separator();
        ui.label("• Right-click a file in the explorer to rename, delete or create files.");
        ui.label("• Suggestions come from snippets, keywords and words found in your open files.");
        ui.label("• Change the syntax colors from the toolbar if the file type is not recognized.");
        ui.label("• Large files (over 2 MB) open without colors so typing stays fast.");
        ui.separator();
        if ui.button("Close").clicked() {
            close = true;
        }
    });
    if close {
        ed.dlg = EDialog::None;
    }
}