//! Auto-complete: snippets + language keywords + words found in the open files.

use std::collections::{BTreeSet, HashSet};

use super::lexer::Lang;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Snippet,
    Keyword,
    Word,
}

#[derive(Clone)]
pub struct Item {
    pub label: String,
    /// Text to insert; `$0` marks where the caret goes.
    pub insert: String,
    pub kind: Kind,
}

const SCRIPT_SN: &[(&str, &str)] = &[
    ("fn", "fn $0() {\n    \n}"),
    ("struct", "struct $0 {\n    \n}"),
    ("impl", "impl $0 {\n    \n}"),
    ("enum", "enum $0 {\n    \n}"),
    ("if", "if $0 {\n    \n}"),
    ("ifelse", "if $0 {\n    \n} else {\n    \n}"),
    ("for", "for $0 in  {\n    \n}"),
    ("while", "while $0 {\n    \n}"),
    ("loop", "loop {\n    $0\n}"),
    ("match", "match $0 {\n    \n}"),
    ("println", "println!(\"$0\");"),
    ("on_start", "fn on_start() {\n    $0\n}"),
    ("on_update", "fn on_update(dt: f32) {\n    $0\n}"),
];
const CLIKE_SN: &[(&str, &str)] = &[
    ("if", "if ($0) {\n    \n}"),
    ("ifelse", "if ($0) {\n    \n} else {\n    \n}"),
    ("for", "for (int i = 0; i < $0; i++) {\n    \n}"),
    ("while", "while ($0) {\n    \n}"),
    ("func", "function $0() {\n    \n}"),
    ("class", "class $0 {\n    \n}"),
    ("switch", "switch ($0) {\n    case :\n        break;\n}"),
];
const LUA_SN: &[(&str, &str)] = &[
    ("function", "function $0()\n    \nend"),
    ("if", "if $0 then\n    \nend"),
    ("for", "for i = 1, $0 do\n    \nend"),
    ("while", "while $0 do\n    \nend"),
];
const PY_SN: &[(&str, &str)] = &[
    ("def", "def $0():\n    "),
    ("class", "class $0:\n    "),
    ("if", "if $0:\n    "),
    ("for", "for $0 in :\n    "),
    ("while", "while $0:\n    "),
    ("try", "try:\n    $0\nexcept Exception as e:\n    "),
    ("main", "if __name__ == \"__main__\":\n    $0"),
];
const NO_SN: &[(&str, &str)] = &[];

fn snippets(lang: Lang) -> &'static [(&'static str, &'static str)] {
    match lang {
        Lang::Script => SCRIPT_SN,
        Lang::CLike => CLIKE_SN,
        Lang::Lua => LUA_SN,
        Lang::Python => PY_SN,
        _ => NO_SN,
    }
}

/// Adds every identifier (3..=40 chars) of `text` to `set` (capped at 8000 words).
pub fn collect_words(text: &str, set: &mut BTreeSet<String>) {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_alphabetic() || b[i] == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            if i - s >= 3 && i - s <= 40 && set.len() < 8000 {
                set.insert(text[s..i].to_string());
            }
        } else if b[i].is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
}

/// Up to 10 suggestions: snippets first, then keywords, then words from the project.
pub fn candidates(prefix: &str, lang: Lang, words: &[String]) -> Vec<Item> {
    if prefix.is_empty() {
        return Vec::new();
    }
    let p = prefix.to_ascii_lowercase();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Item> = Vec::new();

    for (trigger, body) in snippets(lang) {
        if trigger.starts_with(&p) {
            seen.insert(trigger.to_string());
            out.push(Item { label: trigger.to_string(), insert: body.to_string(), kind: Kind::Snippet });
        }
    }

    let mut kws: Vec<&str> = lang
        .keywords()
        .iter()
        .chain(lang.types().iter())
        .copied()
        .filter(|k| k.to_ascii_lowercase().starts_with(&p) && *k != prefix)
        .collect();
    kws.sort_by(|a, b| (a.len(), *a).cmp(&(b.len(), *b)));
    for k in kws {
        if seen.insert(k.to_string()) {
            out.push(Item { label: k.to_string(), insert: k.to_string(), kind: Kind::Keyword });
        }
    }

    let mut ws: Vec<&String> = words
        .iter()
        .filter(|w| w.len() > prefix.len() && w.to_ascii_lowercase().starts_with(&p))
        .take(80)
        .collect();
    ws.sort_by(|a, b| (a.len(), a.as_str()).cmp(&(b.len(), b.as_str())));
    for w in ws {
        if seen.insert(w.clone()) {
            out.push(Item { label: w.clone(), insert: w.clone(), kind: Kind::Word });
        }
    }
    out.truncate(10);
    out
}
