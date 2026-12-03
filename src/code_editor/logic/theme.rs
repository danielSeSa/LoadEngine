//! Editor colour themes (only the editor surface is themed, not the whole app).

use egui::Color32;

use super::lexer::Tok;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeId {
    OneDark,
    Dracula,
    Monokai,
    Light,
}

impl ThemeId {
    pub const ALL: [ThemeId; 4] = [ThemeId::OneDark, ThemeId::Dracula, ThemeId::Monokai, ThemeId::Light];

    pub fn name(self) -> &'static str {
        match self {
            ThemeId::OneDark => "One Dark",
            ThemeId::Dracula => "Dracula",
            ThemeId::Monokai => "Monokai",
            ThemeId::Light => "Light",
        }
    }

    pub fn palette_name(self) -> &'static str {
        match self {
            ThemeId::OneDark => "Theme: One Dark",
            ThemeId::Dracula => "Theme: Dracula",
            ThemeId::Monokai => "Theme: Monokai",
            ThemeId::Light => "Theme: Light",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ThemeId::OneDark => "onedark",
            ThemeId::Dracula => "dracula",
            ThemeId::Monokai => "monokai",
            ThemeId::Light => "light",
        }
    }

    pub fn from_key(k: &str) -> Option<ThemeId> {
        ThemeId::ALL.into_iter().find(|t| t.key() == k)
    }

    pub fn theme(self) -> Theme {
        let c = Color32::from_rgb;
        let a = Color32::from_rgba_unmultiplied;
        match self {
            ThemeId::OneDark => Theme {
                bg: c(40, 44, 52),
                gutter_bg: c(33, 37, 43),
                gutter_fg: c(75, 82, 99),
                gutter_active: c(171, 178, 191),
                selection: c(55, 85, 130),
                find_bg: a(229, 192, 123, 70),
                find_cur: a(229, 192, 123, 150),
                bracket_bg: a(120, 160, 255, 80),
                guide: a(255, 255, 255, 24),
                error: c(224, 108, 117),
                accent: c(97, 175, 239),
                fg: c(171, 178, 191),
                tok: [
                    c(171, 178, 191),
                    c(198, 120, 221),
                    c(229, 192, 123),
                    c(97, 175, 239),
                    c(86, 182, 194),
                    c(152, 195, 121),
                    c(209, 154, 102),
                    c(92, 99, 112),
                ],
            },
            ThemeId::Dracula => Theme {
                bg: c(40, 42, 54),
                gutter_bg: c(33, 34, 44),
                gutter_fg: c(98, 114, 164),
                gutter_active: c(248, 248, 242),
                selection: c(68, 71, 120),
                find_bg: a(241, 250, 140, 60),
                find_cur: a(241, 250, 140, 140),
                bracket_bg: a(189, 147, 249, 90),
                guide: a(255, 255, 255, 22),
                error: c(255, 85, 85),
                accent: c(139, 233, 253),
                fg: c(248, 248, 242),
                tok: [
                    c(248, 248, 242),
                    c(255, 121, 198),
                    c(139, 233, 253),
                    c(80, 250, 123),
                    c(189, 147, 249),
                    c(241, 250, 140),
                    c(189, 147, 249),
                    c(98, 114, 164),
                ],
            },
            ThemeId::Monokai => Theme {
                bg: c(39, 40, 34),
                gutter_bg: c(33, 34, 29),
                gutter_fg: c(117, 113, 94),
                gutter_active: c(248, 248, 242),
                selection: c(85, 85, 70),
                find_bg: a(230, 219, 116, 60),
                find_cur: a(230, 219, 116, 140),
                bracket_bg: a(166, 226, 46, 70),
                guide: a(255, 255, 255, 22),
                error: c(249, 38, 114),
                accent: c(102, 217, 239),
                fg: c(248, 248, 242),
                tok: [
                    c(248, 248, 242),
                    c(249, 38, 114),
                    c(102, 217, 239),
                    c(166, 226, 46),
                    c(253, 151, 31),
                    c(230, 219, 116),
                    c(174, 129, 255),
                    c(117, 113, 94),
                ],
            },
            ThemeId::Light => Theme {
                bg: c(255, 255, 255),
                gutter_bg: c(246, 246, 246),
                gutter_fg: c(160, 160, 160),
                gutter_active: c(60, 60, 60),
                selection: c(173, 214, 255),
                find_bg: a(255, 223, 93, 120),
                find_cur: a(255, 180, 40, 170),
                bracket_bg: a(0, 100, 255, 50),
                guide: a(0, 0, 0, 26),
                error: c(203, 36, 49),
                accent: c(0, 92, 197),
                fg: c(36, 41, 46),
                tok: [
                    c(36, 41, 46),
                    c(215, 58, 73),
                    c(111, 66, 193),
                    c(0, 92, 197),
                    c(227, 98, 9),
                    c(3, 47, 98),
                    c(0, 92, 197),
                    c(106, 115, 125),
                ],
            },
        }
    }
}

pub struct Theme {
    pub bg: Color32,
    pub gutter_bg: Color32,
    pub gutter_fg: Color32,
    pub gutter_active: Color32,
    pub selection: Color32,
    pub find_bg: Color32,
    pub find_cur: Color32,
    pub bracket_bg: Color32,
    pub guide: Color32,
    pub error: Color32,
    pub accent: Color32,
    pub fg: Color32,
    tok: [Color32; 8],
}

impl Theme {
    pub fn color(&self, k: Tok) -> Color32 {
        self.tok[k as usize]
    }
}
