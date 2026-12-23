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
/// Uses of a symbol under any reading are also counted under this one.
const SYMBOL_READING: &str = "";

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
        if self.tail.contains(['。', '.', '！', '？']) || self.tail.chars().count() > MAX_TAIL {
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
        candidates.sort_by_cached_key(|c| {
            let score = self.ranked_score(c, context.word.as_ref());
            (score, c.symbol, -self.symbol_boost(c))
        });
    }

    /// Orders symbols among themselves.
    fn symbol_boost(&self, candidate: &Candidate) -> i32 {
        if !candidate.symbol {
            return 0;
        }
        self.history().boost(&symbol_use(&candidate.surface), None)
    }

    pub fn context_after(&self, chosen: &Candidate) -> Context {
        Context {
            rid: chosen.words.last().map_or(BOS_EOS, |w| w.rid),
            word: self.content_words(chosen).pop().filter(|_| !chosen.symbol),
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
        let previous = context.word.as_ref().filter(|_| !chosen.symbol);
        for word in &words {
            history.add_use(word, None);
        }
        if previous.is_some() {
            history.add_use(first, previous);
        }
        if chosen.symbol {
            self.learn_symbol(&chosen.surface);
        }
        if chosen.registered {
            return;
        }

        let mut rivals = candidates
            .iter()
            .filter(|c| !c.registered && c.len == chosen.len && c.surface != chosen.surface);
        if chosen.symbol
            && let Some(rival) = rivals.clone().find(|c| c.symbol)
        {
            let weight = |c: &Candidate| history.weight(&symbol_use(&c.surface), None);
            let behind = self.symbol_boost(rival) - self.symbol_boost(chosen);
            if behind >= 0 && weight(chosen) - weight(rival) >= LEAD {
                let boost = self.symbol_boost(rival) + 1;
                history.set_boost(&symbol_use(&chosen.surface), None, boost);
            }
        }
        if let Some(rival) = rivals.next() {
            self.overtake(chosen, rival, previous);
        }
    }

    pub fn learn_symbol(&self, surface: &str) {
        self.history().add_use(&symbol_use(surface), None);
    }

    pub fn recent_symbols(&self) -> Vec<String> {
        self.history().recent(SYMBOL_READING)
    }

    /// Moves `chosen` above `rival` if it was used enough more often.
    fn overtake(&self, chosen: &Candidate, rival: &Candidate, previous: Option<&HistoryWord>) {
        let history = self.history();
        let words = self.content_words(chosen);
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

        if previous.is_some()
            && words.first() == Some(word)
            && lead(previous) >= required_lead(behind(previous))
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
        let required = match (chosen.symbol, rival.symbol) {
            (true, true) if behind == 0 => return,
            (true, false) => LEAD + f64::from(MAX_EXTRA_LEAD),
            _ => required_lead(behind),
        };
        if behind >= 0 && lead(None) >= required {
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
        if candidate.symbol {
            return words
                .map(|w| HistoryWord {
                    reading: w.reading.clone(),
                    surface: w.surface.clone(),
                })
                .collect();
        }
        // First, so that a compound moves up by itself and not by the words in it.
        let compound = candidate.compound.then(|| self.compound_word(candidate));
        let words = words.filter_map(|w| self.content_word(w));
        compound.into_iter().chain(words).collect()
    }

    /// The nouns of a compound as one word, without the particles after them.
    fn compound_word(&self, candidate: &Candidate) -> HistoryWord {
        let is_noun = |w: &Word| self.dictionary().pos_feature(w.lid).starts_with("名詞");
        let count = candidate.words.iter().rposition(is_noun);
        let nouns = &candidate.words[..count.map_or(0, |i| i + 1)];
        HistoryWord {
            reading: nouns.iter().map(|w| w.reading.as_str()).collect(),
            surface: nouns.iter().map(|w| w.surface.as_str()).collect(),
        }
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

fn symbol_use(surface: &str) -> HistoryWord {
    HistoryWord {
        reading: SYMBOL_READING.to_owned(),
        surface: surface.to_owned(),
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
