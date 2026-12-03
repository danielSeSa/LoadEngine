#[derive(Default)]
pub struct FindState {
    pub open: bool,
    pub query: String,
    pub replace: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub focus_query: bool,
    cache_key: Option<(u64, u64, String, bool, bool)>,
    /// Match ranges as char indices (valid for the cached document revision).
    pub ranges: Vec<(usize, usize)>,
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

impl FindState {
    /// Byte ranges (start, end), at most 5000.
    pub fn matches(&self, text: &str) -> Vec<(usize, usize)> {
        if self.query.is_empty() {
            return Vec::new();
        }
        let lowered;
        let q;
        let hay: &str = if self.case_sensitive {
            q = self.query.clone();
            text
        } else {
            // ascii lowercase keeps byte offsets, so the ranges stay valid for `text`
            lowered = text.to_ascii_lowercase();
            q = self.query.to_ascii_lowercase();
            &lowered
        };
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        for (i, s) in hay.match_indices(q.as_str()) {
            let e = i + s.len();
            if self.whole_word {
                let before_ok = i == 0 || !is_word_byte(bytes[i - 1]);
                let after_ok = e >= bytes.len() || !is_word_byte(bytes[e]);
                if !(before_ok && after_ok) {
                    continue;
                }
            }
            out.push((i, e));
            if out.len() >= 5000 {
                break;
            }
        }
        out
    }

    /// Recomputes `ranges` only when document, text revision or search options changed.
    pub fn refresh(&mut self, doc_id: u64, rev: u64, text: &str) {
        let key = (doc_id, rev, self.query.clone(), self.case_sensitive, self.whole_word);
        if self.cache_key.as_ref() == Some(&key) {
            return;
        }
        let m = self.matches(text);
        self.ranges = to_char_ranges(text, &m);
        self.cache_key = Some(key);
    }
}

/// Converts sorted, non-overlapping byte ranges to char ranges.
pub fn to_char_ranges(text: &str, m: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(m.len());
    let (mut last_b, mut last_c) = (0usize, 0usize);
    for &(s, e) in m {
        last_c += text[last_b..s].chars().count();
        last_b = s;
        out.push((last_c, last_c + text[s..e].chars().count()));
    }
    out
}