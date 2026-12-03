//! Tiny, fast tokenizer shared by highlighting, bracket matching and diagnostics.
//! No language is fixed yet: a `Lang` profile only decides comments, quotes and keywords.

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Plain,
    Keyword,
    Type,
    Func,
    Macro,
    Str,
    Num,
    Comment,
}

pub struct Token {
    pub start: usize,
    pub end: usize,
    pub kind: Tok,
}

/// Highlighting profile (chosen from the file extension, changeable from the toolbar).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Lang {
    /// Rust-like (the engine's `.les` scripts for now).
    Script,
    /// C, C++, C#, Java, JavaScript, GLSL, WGSL …
    CLike,
    Lua,
    Python,
    /// JSON, TOML, INI, YAML …
    Data,
    Plain,
}

const SCRIPT_KW: &[&str] = &[
    "fn", "let", "mut", "if", "else", "match", "for", "while", "loop", "return", "break", "continue", "struct",
    "enum", "impl", "trait", "pub", "use", "mod", "const", "static", "as", "in", "self", "Self", "super", "crate",
    "true", "false", "where", "type", "move", "ref", "async", "await", "dyn", "unsafe",
];
const CLIKE_KW: &[&str] = &[
    "if", "else", "for", "while", "do", "switch", "case", "default", "break", "continue", "return", "class", "struct",
    "enum", "interface", "public", "private", "protected", "static", "const", "let", "var", "function", "new", "this",
    "true", "false", "null", "namespace", "using", "import", "export", "from", "try", "catch", "throw", "typeof",
    "async", "await", "extends", "implements", "override", "virtual", "sizeof", "typedef", "uniform", "in", "out",
    "fn", "struct", "var",
];
const LUA_KW: &[&str] = &[
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil",
    "not", "or", "repeat", "return", "then", "true", "until", "while",
];
const PY_KW: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
    "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "nonlocal",
    "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "self",
];
const DATA_KW: &[&str] = &["true", "false", "null"];

const SCRIPT_TY: &[&str] =
    &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "usize", "isize", "f32", "f64", "bool", "char", "str"];
const CLIKE_TY: &[&str] = &[
    "int", "float", "double", "bool", "char", "void", "string", "long", "short", "unsigned", "vec2", "vec3", "vec4",
    "mat4", "f32", "u32", "i32", "number", "any",
];
const PY_TY: &[&str] = &["int", "str", "float", "bool", "list", "dict", "set", "tuple", "bytes"];
const NONE: &[&str] = &[];

impl Lang {
    pub const ALL: [Lang; 6] = [Lang::Script, Lang::CLike, Lang::Lua, Lang::Python, Lang::Data, Lang::Plain];

    pub fn name(self) -> &'static str {
        match self {
            Lang::Script => "Script (Rust-like)",
            Lang::CLike => "C-like",
            Lang::Lua => "Lua",
            Lang::Python => "Python",
            Lang::Data => "Data (JSON/TOML)",
            Lang::Plain => "Plain text",
        }
    }

    pub fn from_path(p: &Path) -> Lang {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        match ext.as_str() {
            "les" | "rs" => Lang::Script,
            "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "java" | "js" | "ts" | "glsl" | "wgsl" | "vert" | "frag" | "go"
            | "kt" | "swift" => Lang::CLike,
            "lua" => Lang::Lua,
            "py" => Lang::Python,
            "json" | "toml" | "ini" | "cfg" | "yaml" | "yml" => Lang::Data,
            _ => Lang::Plain,
        }
    }

    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            Lang::Script => SCRIPT_KW,
            Lang::CLike => CLIKE_KW,
            Lang::Lua => LUA_KW,
            Lang::Python => PY_KW,
            Lang::Data => DATA_KW,
            Lang::Plain => NONE,
        }
    }

    pub fn types(self) -> &'static [&'static str] {
        match self {
            Lang::Script => SCRIPT_TY,
            Lang::CLike => CLIKE_TY,
            Lang::Python => PY_TY,
            _ => NONE,
        }
    }

    /// Marker used by "toggle comment".
    pub fn line_comment(self) -> &'static str {
        match self {
            Lang::Script | Lang::CLike => "//",
            Lang::Lua => "--",
            Lang::Python => "#",
            Lang::Data | Lang::Plain => "",
        }
    }

    fn block_comment(self) -> Option<(&'static str, &'static str)> {
        match self {
            Lang::Script | Lang::CLike => Some(("/*", "*/")),
            Lang::Lua => Some(("--[[", "]]")),
            _ => None,
        }
    }

    fn quotes(self) -> &'static [u8] {
        match self {
            Lang::Script => b"\"",
            Lang::CLike => b"\"'`",
            Lang::Lua | Lang::Python => b"\"'",
            Lang::Data => b"\"",
            Lang::Plain => b"",
        }
    }

    /// Strings may continue over several lines.
    fn multiline_string(self, q: u8) -> bool {
        self == Lang::Script || q == b'`'
    }

    fn macros(self) -> bool {
        self == Lang::Script
    }

    fn capital_is_type(self) -> bool {
        matches!(self, Lang::Script | Lang::CLike | Lang::Python)
    }

    /// Brackets are only checked for languages where they must balance.
    pub fn check_brackets(self) -> bool {
        self != Lang::Plain
    }
}

fn push(out: &mut Vec<Token>, start: usize, end: usize, kind: Tok) {
    if let Some(last) = out.last_mut() {
        if last.kind == kind && last.end == start {
            last.end = end;
            return;
        }
    }
    out.push(Token { start, end, kind });
}

/// Tokens cover the whole text without holes (start..end is always on a UTF-8 boundary).
pub fn tokenize(src: &str, lang: Lang) -> Vec<Token> {
    let b = src.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    if lang == Lang::Plain {
        if n > 0 {
            out.push(Token { start: 0, end: n, kind: Tok::Plain });
        }
        return out;
    }
    let lc = lang.line_comment().as_bytes();
    let block = lang.block_comment();
    let quotes = lang.quotes();
    let mut i = 0;

    while i < n {
        let start = i;
        let c = b[i];

        if let Some((open, close)) = block {
            if b[i..].starts_with(open.as_bytes()) {
                i += open.len();
                while i < n && !b[i..].starts_with(close.as_bytes()) {
                    i += 1;
                }
                i = (i + close.len()).min(n);
                while i < n && !src.is_char_boundary(i) {
                    i += 1;
                }
                push(&mut out, start, i, Tok::Comment);
                continue;
            }
        }
        if !lc.is_empty() && b[i..].starts_with(lc) {
            while i < n && b[i] != b'\n' {
                i += 1;
            }
            push(&mut out, start, i, Tok::Comment);
        } else if quotes.contains(&c) {
            let multi = lang.multiline_string(c);
            i += 1;
            while i < n && b[i] != c {
                if b[i] == b'\n' && !multi {
                    break;
                }
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            if i < n && b[i] == c {
                i += 1;
            }
            i = i.min(n);
            while i < n && !src.is_char_boundary(i) {
                i += 1;
            }
            push(&mut out, start, i, Tok::Str);
        } else if c.is_ascii_digit() {
            while i < n
                && (b[i].is_ascii_alphanumeric()
                    || b[i] == b'_'
                    || (b[i] == b'.' && b.get(i + 1).map_or(false, |d| d.is_ascii_digit())))
            {
                i += 1;
            }
            push(&mut out, start, i, Tok::Num);
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < n && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let word = &src[start..i];
            let kind = if lang.keywords().contains(&word) {
                Tok::Keyword
            } else if lang.macros() && b.get(i) == Some(&b'!') && b.get(i + 1) != Some(&b'=') {
                Tok::Macro
            } else if lang.types().contains(&word)
                || (lang.capital_is_type() && word.starts_with(|ch: char| ch.is_ascii_uppercase()))
            {
                Tok::Type
            } else if b.get(i) == Some(&b'(') {
                Tok::Func
            } else {
                Tok::Plain
            };
            push(&mut out, start, i, kind);
        } else {
            i += 1;
            while i < n && !src.is_char_boundary(i) {
                i += 1;
            }
            push(&mut out, start, i, Tok::Plain);
        }
    }
    out
}