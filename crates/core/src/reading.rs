/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

//! Guesses how text that is already written is read.

use crate::convert::{BOS_EOS, Converter, UNKNOWN_COST};
use crate::kana;

const MAX_LEN: usize = 40;

struct Node {
    start: usize,
    end: usize,
    reading: String,
    lid: u16,
    rid: u16,
    cost: i32,
    /// The cheapest way to get here from the start.
    best: Option<(i32, Option<usize>)>,
}

impl Converter {
    /// None when some part of `text` is not in the dictionary, or `text` is too long.
    pub fn reading_of(&self, text: &str) -> Option<Vec<char>> {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() || chars.len() > MAX_LEN {
            return None;
        }
        let mut nodes = self.nodes_in(&chars);
        nodes.sort_by_key(|n| n.start);
        let dict = self.dictionary();
        for i in 0..nodes.len() {
            let (before, rest) = nodes.split_at_mut(i);
            let node = &mut rest[0];
            let came_from = if node.start == 0 {
                Some((dict.connection_cost(BOS_EOS, node.lid), None))
            } else {
                let previous = before.iter().enumerate();
                previous
                    .filter(|(_, p)| p.end == node.start)
                    .filter_map(|(j, p)| {
                        let cost = p.best?.0 + dict.connection_cost(p.rid, node.lid);
                        Some((cost, Some(j)))
                    })
                    .min()
            };
            node.best = came_from.map(|(cost, previous)| (cost + node.cost, previous));
        }
        let last = (0..nodes.len()).filter(|&i| nodes[i].end == chars.len());
        let (_, last) = last
            .filter_map(|i| {
                let cost = nodes[i].best?.0 + dict.connection_cost(nodes[i].rid, BOS_EOS);
                Some((cost, i))
            })
            .min()?;

        let mut readings = Vec::new();
        let mut next = Some(last);
        while let Some(i) = next {
            readings.push(nodes[i].reading.as_str());
            next = nodes[i].best.and_then(|(_, previous)| previous);
        }
        Some(readings.iter().rev().flat_map(|r| r.chars()).collect())
    }

    fn nodes_in(&self, text: &[char]) -> Vec<Node> {
        let mut nodes = Vec::new();
        let mut add = |surface: &str, reading: &str, lid: u16, rid: u16, cost: i32| {
            let Some(first) = surface.chars().next() else {
                return;
            };
            for start in (0..text.len()).filter(|&i| text[i] == first) {
                let len = surface.chars().count();
                if text[start..].len() >= len
                    && surface.chars().eq(text[start..][..len].iter().copied())
                {
                    nodes.push(Node {
                        start,
                        end: start + len,
                        reading: reading.to_owned(),
                        lid,
                        rid,
                        cost,
                        best: None,
                    });
                }
            }
        };
        for (reading, w) in self.dictionary().words() {
            add(w.surface, reading, w.lid, w.rid, i32::from(w.cost));
        }
        for (reading, entries) in self.user_dictionary().index().iter() {
            for e in entries {
                add(&e.surface, reading, e.pos, e.pos, 0);
            }
        }
        let mut kana: Vec<char> = text.to_vec();
        kana.sort_unstable();
        kana.dedup();
        for c in kana {
            let hiragana = kana::to_hiragana(c);
            if matches!(hiragana, 'ぁ'..='ゖ' | 'ー' | '、' | '。' | '！' | '？') {
                let (surface, reading) = (c.to_string(), hiragana.to_string());
                add(&surface, &reading, BOS_EOS, BOS_EOS, UNKNOWN_COST);
            }
        }
        nodes
    }
}
