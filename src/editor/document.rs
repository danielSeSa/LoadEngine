use std::{fs, io, path::PathBuf};

use super::diagnostics::{self, Diagnostic};
use super::edit::byte_idx;
use super::lexer::{self, Lang, Tok, Token};

/// Above this size highlighting and diagnostics are switched off (keeps typing fast).
pub const BIG_FILE: usize = 2_000_000;
const MAX_OPEN: u64 = 32 * 1024 * 1024;

pub struct Document {
    pub id: u64,
    pub path: PathBuf,
    pub text: String,
    pub dirty: bool,
    /// (anchor, caret) as char indices
    pub sel: (usize, usize),
    pub diagnostics: Vec<Diagnostic>,
    pub lang: Lang,
    /// Created with "New file" and never saved yet.
    pub untitled: bool,
    /// Grows with every text change (cache key).
    pub rev: u64,
    /// Byte offset of every line start.
    pub line_bytes: Vec<usize>,
    /// Char index of every line start.
    pub line_chars: Vec<usize>,
    /// (byte offset, bracket) outside strings and comments.
    pub brackets: Vec<(usize, u8)>,
    pub tokens: Vec<Token>,
}

impl Document {
    pub fn new(id: u64, path: PathBuf, text: String, dirty: bool) -> Self {
        let lang = Lang::from_path(&path);
        let mut d = Self {
            id,
            path,
            text,
            dirty,
            sel: (0, 0),
            diagnostics: Vec::new(),
            lang,
            untitled: false,
            rev: 0,
            line_bytes: Vec::new(),
            line_chars: Vec::new(),
            brackets: Vec::new(),
            tokens: Vec::new(),
        };
        d.refresh();
        d
    }

    pub fn open(id: u64, path: PathBuf) -> io::Result<Self> {
        let len = fs::metadata(&path)?.len();
        if len > MAX_OPEN {
            return Err(io::Error::new(io::ErrorKind::Other, "file is larger than 32 MB"));
        }
        let text = fs::read_to_string(&path)?.replace("\r\n", "\n");
        Ok(Self::new(id, path, text, false))
    }

    pub fn save(&mut self, trim: bool) -> io::Result<()> {
        if trim {
            self.trim_trailing();
        }
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(&self.path, &self.text)?;
        self.dirty = false;
        self.untitled = false;
        Ok(())
    }

    /// Removes trailing spaces/tabs and makes sure the file ends with a newline.
    pub fn trim_trailing(&mut self) {
        let mut out = String::with_capacity(self.text.len() + 1);
        for (i, line) in self.text.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(line.trim_end_matches([' ', '\t']));
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if out != self.text {
            self.text = out;
            let total = self.text.chars().count();
            self.sel = (self.sel.0.min(total), self.sel.1.min(total));
            self.dirty = true;
            self.refresh();
        }
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn is_big(&self) -> bool {
        self.text.len() > BIG_FILE
    }

    pub fn line_count(&self) -> usize {
        self.line_bytes.len().max(1)
    }

    /// (line, column) of a char index, both 0-based.
    pub fn line_col(&self, idx: usize) -> (usize, usize) {
        if self.line_chars.is_empty() {
            return (0, 0);
        }
        let l = self.line_chars.partition_point(|&s| s <= idx).saturating_sub(1);
        (l, idx - self.line_chars[l])
    }

    /// Text of a line without its '\n'.
    pub fn line_text(&self, i: usize) -> &str {
        let Some(&s) = self.line_bytes.get(i) else { return "" };
        let e = self.line_bytes.get(i + 1).map_or(self.text.len(), |&n| n.saturating_sub(1));
        self.text.get(s..e).unwrap_or("")
    }

    /// Call after every text change.
    pub fn refresh(&mut self) {
        self.rev += 1;
        self.line_bytes.clear();
        self.line_chars.clear();
        self.line_bytes.push(0);
        self.line_chars.push(0);
        let mut chars = 0usize;
        for (bi, c) in self.text.char_indices() {
            chars += 1;
            if c == '\n' {
                self.line_bytes.push(bi + 1);
                self.line_chars.push(chars);
            }
        }
        self.brackets.clear();
        if self.is_big() {
            self.tokens.clear();
            self.diagnostics.clear();
            return;
        }
        self.tokens = lexer::tokenize(&self.text, self.lang);
        self.diagnostics = diagnostics::check(&self.text, &self.tokens, self.lang);
        let bytes = self.text.as_bytes();
        for t in &self.tokens {
            if matches!(t.kind, Tok::Comment | Tok::Str) {
                continue;
            }
            for i in t.start..t.end {
                if matches!(bytes[i], b'(' | b')' | b'[' | b']' | b'{' | b'}') {
                    self.brackets.push((i, bytes[i]));
                }
            }
        }
    }

    /// Char indices of the bracket next to the caret and its partner.
    pub fn match_bracket(&self, caret: usize) -> Option<(usize, usize)> {
        if self.brackets.is_empty() {
            return None;
        }
        let cb = byte_idx(&self.text, caret);
        let bytes = self.text.as_bytes();
        for p in [Some(cb), cb.checked_sub(1)].into_iter().flatten() {
            if p >= bytes.len() {
                continue;
            }
            let Ok(k) = self.brackets.binary_search_by_key(&p, |&(pos, _)| pos) else { continue };
            let ch = self.brackets[k].1;
            let (open, close, fwd) = match ch {
                b'(' => (b'(', b')', true),
                b'[' => (b'[', b']', true),
                b'{' => (b'{', b'}', true),
                b')' => (b'(', b')', false),
                b']' => (b'[', b']', false),
                _ => (b'{', b'}', false),
            };
            let mut depth = 0i32;
            let mut j = k as isize;
            loop {
                let (mp, c) = self.brackets[j as usize];
                if c == open {
                    depth += if fwd { 1 } else { -1 };
                } else if c == close {
                    depth += if fwd { -1 } else { 1 };
                }
                if depth == 0 {
                    return Some((self.text[..p].chars().count(), self.text[..mp].chars().count()));
                }
                j += if fwd { 1 } else { -1 };
                if j < 0 || j as usize >= self.brackets.len() {
                    break;
                }
            }
        }
        None
    }

    /// True when the caret sits inside a string or comment (no auto-complete there).
    pub fn in_string_or_comment(&self, caret: usize) -> bool {
        if self.tokens.is_empty() {
            return false;
        }
        let probe = byte_idx(&self.text, caret).saturating_sub(1);
        let k = self.tokens.partition_point(|t| t.end <= probe);
        self.tokens.get(k).map_or(false, |t| t.start <= probe && matches!(t.kind, Tok::Comment | Tok::Str))
    }
}