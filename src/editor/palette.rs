//! Command palette: the list of commands and the fuzzy matcher used by Ctrl+P / Ctrl+Shift+P.

use super::theme::ThemeId;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    NewFile,
    NewFolder,
    OpenFolder,
    QuickOpen,
    Save,
    SaveAll,
    CloseTab,
    CloseAll,
    Run,
    Find,
    FindInProject,
    GotoLine,
    ToggleExplorer,
    ToggleBottom,
    FontBigger,
    FontSmaller,
    FontReset,
    ToggleAutoSave,
    ToggleGuides,
    ToggleTrim,
    TrimNow,
    DuplicateLine,
    DeleteLine,
    MoveLineUp,
    MoveLineDown,
    ToggleComment,
    RefreshExplorer,
    Settings,
    Help,
    Theme(ThemeId),
}

pub struct CmdInfo {
    pub cmd: Cmd,
    pub name: &'static str,
    pub key: &'static str,
}

fn ci(cmd: Cmd, name: &'static str, key: &'static str) -> CmdInfo {
    CmdInfo { cmd, name, key }
}

pub fn all() -> Vec<CmdInfo> {
    let mut v = vec![
        ci(Cmd::NewFile, "File: New file", "Ctrl+N"),
        ci(Cmd::NewFolder, "File: New folder", ""),
        ci(Cmd::OpenFolder, "File: Open folder…", ""),
        ci(Cmd::QuickOpen, "File: Go to file…", "Ctrl+P"),
        ci(Cmd::Save, "File: Save", "Ctrl+S"),
        ci(Cmd::SaveAll, "File: Save all", "Ctrl+Shift+S"),
        ci(Cmd::CloseTab, "File: Close tab", "Ctrl+W"),
        ci(Cmd::CloseAll, "File: Close all tabs", ""),
        ci(Cmd::Run, "Run: Build / check script", "F5"),
        ci(Cmd::Find, "Edit: Find and replace", "Ctrl+F"),
        ci(Cmd::FindInProject, "Edit: Find in project", "Ctrl+Shift+F"),
        ci(Cmd::GotoLine, "Edit: Go to line…", "Ctrl+G"),
        ci(Cmd::DuplicateLine, "Edit: Duplicate line", "Ctrl+Shift+D"),
        ci(Cmd::DeleteLine, "Edit: Delete line", "Ctrl+Shift+K"),
        ci(Cmd::MoveLineUp, "Edit: Move line up", "Alt+Up"),
        ci(Cmd::MoveLineDown, "Edit: Move line down", "Alt+Down"),
        ci(Cmd::ToggleComment, "Edit: Toggle comment", "Ctrl+/"),
        ci(Cmd::TrimNow, "Edit: Trim trailing whitespace", ""),
        ci(Cmd::ToggleExplorer, "View: Show / hide explorer", "Ctrl+B"),
        ci(Cmd::ToggleBottom, "View: Show / hide console panel", "Ctrl+J"),
        ci(Cmd::RefreshExplorer, "View: Refresh explorer", ""),
        ci(Cmd::FontBigger, "View: Bigger text", "Ctrl+Wheel"),
        ci(Cmd::FontSmaller, "View: Smaller text", "Ctrl+Wheel"),
        ci(Cmd::FontReset, "View: Reset text size", "Ctrl+0"),
        ci(Cmd::ToggleGuides, "View: Toggle indent guides", ""),
        ci(Cmd::ToggleAutoSave, "Settings: Toggle auto save", ""),
        ci(Cmd::ToggleTrim, "Settings: Toggle trim whitespace on save", ""),
        ci(Cmd::Settings, "Settings: Open settings", ""),
        ci(Cmd::Help, "Help: Shortcuts & tips", "F1"),
    ];
    for t in ThemeId::ALL {
        v.push(ci(Cmd::Theme(t), t.palette_name(), ""));
    }
    v
}

/// Subsequence match with bonuses for consecutive letters and word starts.
pub fn fuzzy(query: &str, text: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let q: Vec<char> = query.chars().flat_map(|c| c.to_lowercase()).collect();
    let t: Vec<char> = text.chars().flat_map(|c| c.to_lowercase()).collect();
    let mut qi = 0;
    let mut score = 0i32;
    let mut last: Option<usize> = None;
    for (i, &c) in t.iter().enumerate() {
        if qi < q.len() && c == q[qi] {
            score += 10;
            if i > 0 && last == Some(i - 1) {
                score += 15;
            }
            if i == 0 || matches!(t[i - 1], '/' | '\\' | '_' | '-' | ' ' | '.' | ':') {
                score += 12;
            }
            last = Some(i);
            qi += 1;
        }
    }
    if qi == q.len() {
        Some(score - t.len() as i32 / 4)
    } else {
        None
    }
}
