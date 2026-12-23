/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

//! Incremental search of symbols and emoji by reading or English name.

use kizuki_dict::Symbol;

use crate::convert::Converter;
use crate::romaji::Romaji;

pub struct Palette {
    /// Keys as typed; they are taken both as romaji and as English.
    pub query: String,
    pub found: Vec<Symbol>,
    pub selected: usize,
}

impl Palette {
    /// Lists the symbols used recently.
    pub fn new(converter: &Converter) -> Palette {
        let mut palette = Palette {
            query: String::new(),
            found: Vec::new(),
            selected: 0,
        };
        palette.search(converter);
        palette
    }

    pub fn push(&mut self, c: char, converter: &Converter) {
        self.query.push(c.to_ascii_lowercase());
        self.search(converter);
    }

    /// Returns false when there was nothing to remove.
    pub fn pop(&mut self, converter: &Converter) -> bool {
        let removed = self.query.pop().is_some();
        self.search(converter);
        removed
    }

    fn search(&mut self, converter: &Converter) {
        self.selected = 0;
        let recent = converter.recent_symbols();
        let dict = converter.dictionary();
        if self.query.is_empty() {
            self.found = recent
                .iter()
                .filter_map(|r| dict.symbols().iter().find(|s| s.surface == *r))
                .cloned()
                .collect();
            return;
        }
        let mut romaji = Romaji::default();
        let kana: String = self.query.chars().map(|c| romaji.push(c)).collect();
        let mut parts = vec![self.query.as_str()];
        if !kana.is_empty() && !kana.contains(|c: char| c.is_ascii()) {
            parts.push(&kana);
        }
        let mut found = dict.search_symbols(&parts);
        found.sort_by_cached_key(|s| {
            let position = recent.iter().position(|r| *r == s.surface);
            position.unwrap_or(usize::MAX)
        });
        self.found = found.into_iter().cloned().collect();
    }
}
