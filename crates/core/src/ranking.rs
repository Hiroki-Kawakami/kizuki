/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

//! Reordering of candidates by what the user chose before.

use kizuki_dict::HistoryWord;

use crate::convert::{BOS_EOS, Candidate, Converter, Word, kanji_len};

/// How far ahead in use a candidate must be to move above another. More than one use, but within reach
/// of two that are weeks apart.
const LEAD: f64 = 1.5;
/// Every this much difference in cost asks for one more use, up to `MAX_EXTRA_LEAD`.
const COST_PER_USE: i32 = 1000;
const MAX_EXTRA_LEAD: i32 = 3;
const MARGIN: i32 = 200;
/// The least a word gains after a word it is known to follow.
const PAIR_BOOST: i32 = 3000;
/// Kana typed since the last word, beyond which the next word is not considered to follow it.
const MAX_TAIL: usize = 10;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    rid: u16,
    word: Option<HistoryWord>,
    /// Kana after the last word, committed without conversion.
    tail: String,
}

impl Context {
    pub fn push_kana(&mut self, text: &str) {
        self.tail.push_str(text);
        if self.tail.contains(['。', '.', '!', '?']) || self.tail.chars().count() > MAX_TAIL {
            *self = Context::default();
        }
    }
}

impl Converter {
    pub(crate) fn left_rid(&self, context: &Context) -> u16 {
        if context.tail.is_empty() {
            return context.rid;
        }
        let dict = self.dictionary();
        dict.lookup(&context.tail)
            .filter(|w| w.surface == context.tail && dict.pos_feature(w.lid).starts_with("助"))
            .min_by_key(|w| dict.connection_cost(context.rid, w.lid) + i32::from(w.cost))
            .map_or(BOS_EOS, |w| w.rid)
    }

    pub(crate) fn rank(&self, candidates: &mut [Candidate], context: &Context) {
        candidates.sort_by_cached_key(|c| self.ranked_score(c, context.word.as_ref()));
    }

    pub fn context_after(&self, chosen: &Candidate) -> Context {
        Context {
            rid: chosen.words.last().map_or(BOS_EOS, |w| w.rid),
            word: self.content_words(chosen).pop(),
            tail: String::new(),
        }
    }

    /// Records that `candidates[selected]` was chosen after `context`.
    pub fn learn(&self, candidates: &[Candidate], selected: usize, context: &Context) {
        let history = self.history();
        let chosen = &candidates[selected];
        let words = self.content_words(chosen);
        let Some(first) = words.first() else {
            return;
        };
        let previous = context.word.as_ref();
        for word in &words {
            history.add_use(word, None);
        }
        if previous.is_some() {
            history.add_use(first, previous);
        }

        let rival = candidates
            .iter()
            .find(|c| !c.registered && c.len == chosen.len && c.surface != chosen.surface);
        let (Some(rival), false) = (rival, chosen.registered) else {
            return;
        };
        let rival_words = self.content_words(rival);
        let Some(word) = words.iter().find(|w| !rival_words.contains(w)) else {
            return;
        };
        let rival_word = rival_words.iter().find(|w| !words.contains(w));
        let lead = |previous| {
            history.weight(word, previous) - rival_word.map_or(0.0, |w| history.weight(w, previous))
        };
        let behind =
            |previous| self.ranked_score(chosen, previous) - self.ranked_score(rival, previous);

        if previous.is_some() && word == first && lead(previous) >= required_lead(behind(previous))
        {
            let old = history.boost(word, previous);
            let mut boost = old.max(PAIR_BOOST);
            let behind = behind(previous) - (boost - old);
            if behind >= 0 {
                boost += behind + MARGIN;
            }
            history.set_boost(word, previous, boost);
        }
        let behind = behind(None);
        if behind >= 0 && lead(None) >= required_lead(behind) {
            history.set_boost(word, None, history.boost(word, None) + behind + MARGIN);
        }
    }

    fn ranked_score(&self, candidate: &Candidate, previous: Option<&HistoryWord>) -> i32 {
        let words = self.content_words(candidate);
        let own: i32 = words.iter().map(|w| self.history().boost(w, None)).sum();
        let pair = match (words.first(), previous) {
            (Some(first), Some(_)) => self.history().boost(first, previous),
            _ => 0,
        };
        candidate.score - own - pair
    }

    fn content_words(&self, candidate: &Candidate) -> Vec<HistoryWord> {
        let words = candidate.words.iter();
        words.filter_map(|w| self.content_word(w)).collect()
    }

    /// The word without its inflection, or None for one that carries no meaning of its own.
    fn content_word(&self, word: &Word) -> Option<HistoryWord> {
        let feature: Vec<&str> = self.dictionary().pos_feature(word.lid).split(',').collect();
        let field = |i: usize| feature.get(i).copied().unwrap_or("");
        let is_content = [
            "名詞",
            "動詞",
            "形容詞",
            "副詞",
            "連体詞",
            "接続詞",
            "感動詞",
        ]
        .contains(&field(0))
            && !["非自立", "接尾"].contains(&field(1))
            && field(4) != "サ変・スル";
        if !is_content {
            return None;
        }
        let reading: Vec<char> = word.reading.chars().collect();
        let surface: Vec<char> = word.surface.chars().collect();
        let kana = reading.len() - kanji_len(&reading, &word.surface);
        let inflection = inflection_len(field(0), field(4), field(5))
            .min(kana)
            .min(reading.len().min(surface.len()) - 1);
        Some(HistoryWord {
            reading: reading[..reading.len() - inflection].iter().collect(),
            surface: surface[..surface.len() - inflection].iter().collect(),
        })
    }
}

fn required_lead(behind: i32) -> f64 {
    LEAD + f64::from((behind.max(0) / COST_PER_USE).min(MAX_EXTRA_LEAD))
}

fn inflection_len(pos: &str, class: &str, form: &str) -> usize {
    match pos {
        "動詞" if class.starts_with("五段") => match form {
            "仮定縮約１" => 2,
            _ => 1,
        },
        "動詞" if class.starts_with("一段") => match form {
            "未然形" | "連用形" => 0,
            "仮定縮約１" => 2,
            _ => 1,
        },
        "形容詞" => match form {
            "ガル接続" => 0,
            "仮定縮約１" => 3,
            "仮定縮約２" | "仮定形" | "連用タ接続" | "未然ウ接続" | "未然ヌ接続" => {
                2
            }
            _ => 1,
        },
        _ => 0,
    }
}
