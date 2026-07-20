//! Thin wrapper over `nucleo` fuzzy matching (`docs/DESIGN.md` §5, §10 module D), shared by the
//! command palette and quick open.

use std::cmp::Reverse;

use nucleo::pattern::{CaseMatching, Normalization, Pattern};
use nucleo::{Config, Matcher, Utf32Str};

pub struct Fuzzy {
    matcher: Matcher,
    buf: Vec<char>,
}

impl Fuzzy {
    pub fn new() -> Self {
        Fuzzy {
            matcher: Matcher::new(Config::DEFAULT),
            buf: Vec::new(),
        }
    }

    /// Return the indices of `items` matching `query`, best score first. An empty query keeps
    /// the original order (identity).
    pub fn filter(&mut self, query: &str, items: &[String]) -> Vec<usize> {
        if query.trim().is_empty() {
            return (0..items.len()).collect();
        }
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let mut scored: Vec<(usize, u32)> = items
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let hay = Utf32Str::new(s, &mut self.buf);
                pattern
                    .score(hay, &mut self.matcher)
                    .map(|score| (i, score))
            })
            .collect();
        scored.sort_by_key(|(_, score)| Reverse(*score));
        scored.into_iter().map(|(i, _)| i).collect()
    }
}
