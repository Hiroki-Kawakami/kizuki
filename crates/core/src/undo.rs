/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

//! What is remembered of recent input so that it can be taken back.

use crate::ranking::{Context, Learned, MAX_TAIL};

/// The last conversion that was committed.
pub struct Recent {
    pub reading: Vec<char>,
    pub hints: Vec<usize>,
    pub ascii: bool,
    pub surface: String,
    /// What preceded it.
    pub context: Context,
    pub learned: Learned,
    /// Everything committed from `surface` on.
    pub text: String,
    /// Where `surface` begins in the text being committed by the current event.
    pub start: Option<usize>,
}

impl Recent {
    pub fn record(&mut self, commit: &str) {
        let start = self.start.take().unwrap_or(0);
        self.text.push_str(&commit[start..]);
    }

    /// The reading including the kana typed after the conversion and `plain`, which is not committed yet.
    /// None if something other than kana and symbols follows the conversion.
    pub fn whole_reading(&self, plain: &str) -> Option<Vec<char>> {
        let tail = self.text.strip_prefix(&self.surface)?.to_owned() + plain;
        let is_kana = |c: char| matches!(c, 'ぁ'..='ゖ' | 'ー');
        let is_symbol = |c: char| !c.is_alphanumeric() && c != ' ';
        if self.ascii && !tail.is_empty()
            || !tail.chars().all(|c| is_kana(c) || is_symbol(c))
            || tail.chars().count() > MAX_TAIL
        {
            return None;
        }
        Some(self.reading.iter().copied().chain(tail.chars()).collect())
    }
}

/// Text being converted again, which is put back if the user gives up.
pub struct Origin {
    pub text: String,
    /// Kana after `text` that was not committed.
    pub plain: String,
    pub recent: Option<Recent>,
    pub typed: TypedKeys,
}

/// The keys that what is being composed was typed with.
#[derive(Clone, Default)]
pub struct TypedKeys {
    /// Keys, and how many characters they became.
    done: Vec<(String, usize)>,
    /// Keys of the romaji that is still pending.
    pending: String,
    is_unknown: bool,
    is_settled: bool,
}

impl TypedKeys {
    pub fn reset(&mut self) {
        *self = TypedKeys::default();
    }

    /// Replaces the keys during an event, which then does not add its own.
    pub fn settle(&mut self, typed: TypedKeys) {
        *self = TypedKeys {
            is_settled: true,
            ..typed
        };
    }

    pub fn unknown() -> TypedKeys {
        TypedKeys {
            is_unknown: true,
            ..Default::default()
        }
    }

    pub fn take_settled(&mut self) -> bool {
        std::mem::take(&mut self.is_settled)
    }

    pub fn press(&mut self, key: char) {
        self.pending.push(key);
    }

    /// All but the last `pending` keys became `count` characters.
    pub fn complete(&mut self, pending: usize, count: usize) {
        let len = self.pending.chars().count().saturating_sub(pending);
        let split = self.pending.char_indices().nth(len);
        let rest = self
            .pending
            .split_off(split.map_or(self.pending.len(), |(i, _)| i));
        let keys = std::mem::replace(&mut self.pending, rest);
        if count > 0 || !keys.is_empty() {
            self.done.push((keys, count));
        }
    }

    /// Drops the keys of pending romaji other than the first `pending`.
    pub fn truncate_pending(&mut self, pending: usize) {
        self.pending = self.pending.chars().take(pending).collect();
    }

    /// Drops the keys of the last `count` characters.
    pub fn erase(&mut self, mut count: usize) {
        while count > 0
            && let Some((keys, chars)) = self.done.last_mut()
        {
            if *chars > count {
                *chars -= count;
                keys.pop();
                return;
            }
            count -= *chars;
            self.done.pop();
        }
    }

    /// Makes the last `count` characters, which are letters, pending romaji again.
    pub fn resume(&mut self, mut count: usize) {
        self.pending.clear();
        while count > 0
            && let Some((keys, chars)) = self.done.last_mut()
        {
            if let Some(key) = keys.pop() {
                self.pending.insert(0, key);
            }
            *chars -= 1;
            count -= 1;
            if *chars == 0 {
                self.done.pop();
            }
        }
    }

    pub fn ends_with_space(&self) -> bool {
        self.done
            .last()
            .is_some_and(|(keys, _)| keys.ends_with(' '))
    }

    pub fn drop_space(&mut self) {
        if self.ends_with_space()
            && let Some((keys, _)) = self.done.last_mut()
        {
            keys.pop();
        }
    }

    pub fn text(&self) -> Option<String> {
        let done = self.done.iter().map(|(keys, _)| keys.as_str());
        (!self.is_unknown).then(|| done.chain([self.pending.as_str()]).collect())
    }
}
