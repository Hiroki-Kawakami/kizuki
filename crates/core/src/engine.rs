/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::sync::Arc;

use kizuki_dict::{Dictionary, History, Symbol, UserDictionary, UserWord, WordClass, infer_words};

use crate::convert::{Candidate, Converter};
use crate::kana;
use crate::palette::Palette;
use crate::ranking::Context;
use crate::romaji::Romaji;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A printable character as typed, with Shift already applied.
    Char(char),
    Space,
    Enter,
    Backspace,
    Escape,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Kana,
    Eisu,
    /// Any key without a meaning of its own here, such as a function key.
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl From<Key> for KeyEvent {
    fn from(key: Key) -> Self {
        KeyEvent {
            key,
            modifiers: Modifiers::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Direct,
    Kana,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    /// Keys that pick a candidate on the current page; their count is the page size.
    pub select_keys: Vec<char>,
    /// The Space press, counted from the one that starts conversion, that opens the candidate list.
    pub list_on_space: usize,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            select_keys: "123456789".chars().collect(),
            list_on_space: 2,
        }
    }
}

impl Config {
    fn page_start(&self, selected: usize) -> usize {
        selected / self.select_keys.len() * self.select_keys.len()
    }

    /// The item that `key` picks on the page showing `selected`.
    fn index_for(&self, key: char, selected: usize, total: usize) -> Option<usize> {
        let offset = self.select_keys.iter().position(|&k| k == key)?;
        Some(self.page_start(selected) + offset).filter(|&i| i < total)
    }

    /// The first item of the next or previous page, or `selected` when there is no such page.
    fn turn_page(&self, selected: usize, total: usize, forward: bool) -> usize {
        let start = self.page_start(selected);
        let size = self.select_keys.len();
        let target = if forward {
            Some(start + size).filter(|&i| i < total)
        } else {
            start.checked_sub(size)
        };
        target.unwrap_or(selected)
    }

    fn page<T>(&self, selected: usize, all: &[T], text: impl Fn(&T) -> String) -> CandidateList {
        let start = self.page_start(selected);
        CandidateList {
            items: all[start..]
                .iter()
                .zip(&self.select_keys)
                .map(|(item, &key)| (key, text(item)))
                .collect(),
            selected: selected - start,
            position: selected,
            total: all.len(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    Converted,
    Composing,
    Romaji,
    /// Tells what the text after it is for. Not part of the input.
    Label,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreeditSegment {
    pub text: String,
    pub kind: SegmentKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateList {
    /// The current page, as (select key, candidate).
    pub items: Vec<(char, String)>,
    /// Index of the selected candidate within `items`.
    pub selected: usize,
    pub position: usize,
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// False when the application should handle the key itself, after inserting `commit`.
    pub consumed: bool,
    pub commit: String,
    pub preedit: Vec<PreeditSegment>,
    pub candidates: Option<CandidateList>,
    pub mode: Mode,
    /// A problem with the user dictionary or the history, for logging. Input goes on regardless.
    pub error: Option<String>,
}

#[derive(Default)]
struct Composing {
    reading: Vec<char>,
    hints: Vec<usize>,
    /// The first kana after the last hint has not been typed yet; it will start conversion.
    awaits_okurigana: bool,
    /// The reading is ASCII, taken as typed.
    ascii: bool,
}

struct Converting {
    reading: Vec<char>,
    ascii: bool,
    hints: Vec<usize>,
    candidates: Vec<Candidate>,
    selected: usize,
    spaces: usize,
    list_open: bool,
    /// Started by okurigana rather than Space.
    by_okurigana: bool,
    /// Kana typed next extends the reading. Ends once a candidate is chosen.
    growing: bool,
}

enum State {
    Idle,
    Composing(Composing),
    Converting(Converting),
    Searching(Palette),
}

impl Converting {
    /// Whether what follows the selected candidate is to be left as it is: okurigana typed as such, or
    /// punctuation.
    fn rest_is_kana(&self) -> bool {
        let len = self.candidates[self.selected].len;
        (self.by_okurigana && len >= self.last_hint())
            || self.reading[len..].iter().all(|&c| is_punctuation(c))
    }

    /// Whether the selected candidate extends into the last okurigana.
    fn has_okurigana(&self) -> bool {
        self.candidates[self.selected].len > self.last_hint()
    }

    fn last_hint(&self) -> usize {
        self.hints.iter().max().copied().unwrap_or(0)
    }
}

fn is_punctuation(c: char) -> bool {
    "、。,.!?！？".contains(c)
}

/// Input of a word to register. While it is open, `Engine::state` belongs to that input and what it
/// commits goes to `surface`.
struct Registration {
    origin: Converting,
    surface: String,
    choices: Option<Choices>,
}

struct Choices {
    words: Vec<UserWord>,
    selected: usize,
}

pub struct Engine {
    converter: Converter,
    config: Config,
    mode: Mode,
    romaji: Romaji,
    state: State,
    registration: Option<Registration>,
    context: Context,
    error: Option<String>,
}

impl Engine {
    /// Registered words and the history are kept in memory only.
    pub fn new(dict: Arc<Dictionary>, config: Config) -> Engine {
        let user = UserDictionary::in_memory(dict);
        Engine::with_user_data(Arc::new(user), Arc::new(History::in_memory()), config)
    }

    pub fn with_user_data(
        user: Arc<UserDictionary>,
        history: Arc<History>,
        config: Config,
    ) -> Engine {
        Engine {
            converter: Converter::with_user_data(user, history),
            context: Context::default(),
            config,
            mode: Mode::Kana,
            romaji: Romaji::default(),
            state: State::Idle,
            registration: None,
            error: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn handle(&mut self, event: KeyEvent) -> Output {
        let mut commit = String::new();
        let consumed = if self.registration.is_some() {
            self.registering(event, &mut commit);
            true
        } else {
            self.dispatch(event, &mut commit)
        };
        if !consumed {
            self.forget_context();
        }
        self.output(consumed, commit)
    }

    /// Stops relating the next word to the last one, for when the cursor may have moved without a key.
    pub fn forget_context(&mut self) {
        self.context = Context::default();
    }

    /// Commits whatever is being composed, for when input ends without a key such as on focus loss.
    /// A registration is abandoned and its reading committed.
    pub fn commit(&mut self) -> Output {
        let mut commit = self.take_visible();
        if let Some(r) = self.registration.take() {
            commit = r.origin.reading.iter().collect();
        }
        self.forget_context();
        self.output(true, commit)
    }

    /// Switches the mode without a key press. Leaving kana mode commits whatever is being composed.
    pub fn set_mode(&mut self, mode: Mode) -> Output {
        let mut commit = String::new();
        self.switch_mode(mode, &mut commit);
        if let Some(r) = &mut self.registration {
            r.surface.push_str(&commit);
            commit.clear();
        }
        self.output(true, commit)
    }

    fn registering(&mut self, event: KeyEvent, commit: &mut String) {
        if self.registration.as_ref().unwrap().choices.is_some() {
            self.choosing(event, commit);
            return;
        }
        let mut text = String::new();
        let consumed = self.dispatch(event, &mut text);
        let r = self.registration.as_mut().unwrap();
        r.surface.push_str(&text);
        if consumed || event.modifiers != Modifiers::default() {
            return;
        }
        match event.key {
            Key::Enter if r.surface.is_empty() => self.cancel_registration(),
            Key::Enter => self.submit_registration(commit),
            Key::Escape => self.cancel_registration(),
            Key::Backspace => {
                r.surface.pop();
            }
            Key::Space if !r.surface.is_empty() => r.surface.push(' '),
            Key::Char(c) => r.surface.push(c),
            _ => {}
        }
    }

    fn cancel_registration(&mut self) {
        if let Some(r) = self.registration.take() {
            self.state = State::Converting(r.origin);
            self.mode = Mode::Kana;
        }
    }

    fn submit_registration(&mut self, commit: &mut String) {
        let r = self.registration.as_mut().unwrap();
        let reading: String = r.origin.reading.iter().collect();
        let mut words = infer_words(&reading, &r.surface);
        words.push(UserWord {
            reading,
            surface: r.surface.clone(),
            class: WordClass::Noun,
        });
        if words.len() == 1 {
            self.register(words.remove(0), commit);
        } else {
            r.choices = Some(Choices { words, selected: 0 });
        }
    }

    fn choosing(&mut self, event: KeyEvent, commit: &mut String) {
        let r = self.registration.as_mut().unwrap();
        let choices = r.choices.as_mut().unwrap();
        let last = choices.words.len() - 1;
        let picked = match event.key {
            _ if event.modifiers != Modifiers::default() => None,
            Key::Space | Key::Down => {
                choices.selected = (choices.selected + 1).min(last);
                None
            }
            Key::Up => {
                choices.selected = choices.selected.saturating_sub(1);
                None
            }
            Key::Left | Key::Right => {
                let forward = event.key == Key::Right;
                choices.selected = self.config.turn_page(choices.selected, last + 1, forward);
                None
            }
            Key::Escape | Key::Backspace => {
                r.choices = None;
                return;
            }
            Key::Enter => Some(choices.selected),
            Key::Char(ch) => self.config.index_for(ch, choices.selected, last + 1),
            _ => None,
        };
        if let Some(i) = picked {
            let word = choices.words.swap_remove(i);
            self.register(word, commit);
        }
    }

    /// Commits the text as it was typed, which may be a conjugated form of `word`.
    fn register(&mut self, word: UserWord, commit: &mut String) {
        if let Some(r) = self.registration.take() {
            commit.push_str(&r.surface);
        }
        self.forget_context();
        self.mode = Mode::Kana;
        if let Err(e) = self.converter.user_dictionary().add(word) {
            self.error = Some(e.to_string());
        }
    }

    fn switch_mode(&mut self, mode: Mode, commit: &mut String) {
        if mode == Mode::Direct {
            commit.push_str(&self.take_visible());
            if self.registration.is_none() {
                self.forget_context();
            }
        }
        self.mode = mode;
    }

    fn dispatch(&mut self, event: KeyEvent, commit: &mut String) -> bool {
        match event.key {
            Key::Kana => {
                self.switch_mode(Mode::Kana, commit);
                return true;
            }
            Key::Eisu => {
                self.switch_mode(Mode::Direct, commit);
                return true;
            }
            _ => {}
        }
        if self.mode == Mode::Direct {
            return false;
        }
        let m = event.modifiers;
        if let Key::Char(ch) = event.key
            && m.ctrl
            && !(m.alt || m.meta)
            && self.commit_other_width(ch, commit)
        {
            return true;
        }
        if m.ctrl || m.alt || m.meta {
            commit.push_str(&self.take_visible());
            return false;
        }
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => {
                let start = commit.len();
                let consumed = self.idle(event.key, commit);
                self.follow_with_kana(&commit[start..]);
                consumed
            }
            State::Composing(c) => self.composing(c, event.key, commit),
            State::Converting(c) => self.converting(c, event.key, commit),
            State::Searching(p) => self.searching(p, event.key, commit),
        }
    }

    /// Commits the reading in the width that Ctrl and `ch` stand for. Returns false if they stand for none.
    fn commit_other_width(&mut self, ch: char, commit: &mut String) -> bool {
        let (reading, ascii) = match &self.state {
            State::Composing(c) => (&c.reading, c.ascii),
            State::Converting(c) => (&c.reading, c.ascii),
            _ => return false,
        };
        let mut text: String = reading.iter().collect();
        let to_other_width = match (ch, ascii) {
            ('q', false) => kana::to_halfwidth_katakana,
            ('e', true) => kana::to_fullwidth,
            _ => return false,
        };
        text.push_str(&self.romaji.flush());
        commit.push_str(&to_other_width(&text));
        self.state = State::Idle;
        if self.registration.is_none() {
            self.forget_context();
        }
        true
    }

    fn searching(&mut self, mut p: Palette, key: Key, commit: &mut String) -> bool {
        let last = p.found.len().saturating_sub(1);
        let mut picked = None;
        match key {
            Key::Char(';') if p.query.is_empty() => {
                commit.push(';');
                return true;
            }
            Key::Space | Key::Down => p.selected = (p.selected + 1).min(last),
            Key::Up => p.selected = p.selected.saturating_sub(1),
            Key::Left | Key::Right => {
                let forward = key == Key::Right;
                p.selected = self.config.turn_page(p.selected, p.found.len(), forward);
            }
            Key::Enter => picked = Some(p.selected),
            Key::Char(ch) if self.config.select_keys.contains(&ch) => {
                picked = self.config.index_for(ch, p.selected, p.found.len());
            }
            Key::Char(ch) => p.push(ch, &self.converter),
            Key::Backspace if p.pop(&self.converter) => {}
            Key::Backspace | Key::Escape => return true,
            _ => {}
        }
        if let Some(symbol) = picked.and_then(|i| p.found.get(i)) {
            commit.push_str(&symbol.surface);
            if self.registration.is_none() {
                self.converter.learn_symbol(&symbol.surface);
                self.forget_context();
            }
            return true;
        }
        self.state = State::Searching(p);
        true
    }

    fn follow_with_kana(&mut self, text: &str) {
        if self.registration.is_none() {
            self.context.push_kana(text);
        }
    }

    fn learn(&mut self, c: &Converting) {
        if self.registration.is_none() {
            self.converter
                .learn(&c.candidates, c.selected, &self.context);
            self.context = self.converter.context_after(&c.candidates[c.selected]);
        }
    }

    fn commit_katakana(&mut self, reading: &[char], commit: &mut String) {
        commit.push_str(&kana::to_katakana(&reading.iter().collect::<String>()));
        if self.registration.is_none() {
            self.forget_context();
        }
    }

    fn idle(&mut self, key: Key, commit: &mut String) -> bool {
        let has_pending = !self.romaji.pending().is_empty();
        match key {
            Key::Char('Q') => {
                commit.push_str(&self.romaji.flush());
                self.state = State::Composing(Composing::default());
                true
            }
            Key::Char('q') => true,
            Key::Char(c) if c.is_ascii_uppercase() => {
                commit.push_str(&self.romaji.flush());
                let mut comp = Composing::default();
                comp.reading
                    .extend(self.romaji.push(c.to_ascii_lowercase()).chars());
                self.state = State::Composing(comp);
                true
            }
            Key::Char(c) if Romaji::accepts(c) || self.romaji.continues(c) => {
                commit.push_str(&self.romaji.push(c));
                true
            }
            Key::Char('/') => {
                commit.push_str(&self.romaji.flush());
                self.state = State::Composing(Composing {
                    ascii: true,
                    ..Default::default()
                });
                true
            }
            Key::Char(';') => {
                commit.push_str(&self.romaji.flush());
                self.refresh_user_data();
                self.state = State::Searching(Palette::new(&self.converter));
                true
            }
            Key::Char(c) => {
                commit.push_str(&self.romaji.flush());
                commit.push(c);
                true
            }
            Key::Backspace if has_pending => {
                self.romaji.pop();
                true
            }
            Key::Escape if has_pending => {
                self.romaji.clear();
                true
            }
            _ => {
                commit.push_str(&self.romaji.flush());
                false
            }
        }
    }

    fn composing_ascii(&mut self, mut c: Composing, key: Key, commit: &mut String) -> bool {
        match key {
            Key::Char('/') if c.reading.is_empty() => {
                commit.push('/');
                return true;
            }
            Key::Char(ch) => c.reading.push(ch),
            Key::Space if !c.reading.is_empty() => {
                self.refresh_user_data();
                let reading: String = c.reading.iter().collect();
                let candidates = self.converter.convert_ascii(&reading, &self.context);
                self.state = State::Converting(self.start_converting(c.reading, candidates, true));
                return true;
            }
            Key::Enter => {
                commit.extend(c.reading.iter());
                if self.registration.is_none() {
                    self.forget_context();
                }
                return true;
            }
            Key::Backspace if c.reading.pop().is_some() => {}
            Key::Backspace | Key::Escape => return true,
            _ => {}
        }
        self.state = State::Composing(c);
        true
    }

    fn composing(&mut self, mut c: Composing, key: Key, commit: &mut String) -> bool {
        if c.ascii {
            return self.composing_ascii(c, key, commit);
        }
        match key {
            Key::Char('q' | 'Q') => {
                c.reading.extend(self.romaji.flush().chars());
                self.commit_katakana(&c.reading, commit);
                return true;
            }
            Key::Char(ch) if ch.is_ascii_uppercase() => {
                let kana = self.push_hinted(ch, c.reading.len(), &mut c.hints);
                c.reading.extend(kana.chars());
                c.awaits_okurigana = !c.hints.is_empty();
                return self.composed(c);
            }
            Key::Char(ch) if Romaji::accepts(ch) || self.romaji.continues(ch) => {
                c.reading.extend(self.romaji.push(ch).chars());
                return self.composed(c);
            }
            Key::Char(ch) => {
                c.reading.extend(self.romaji.flush().chars());
                c.reading.push(ch);
            }
            Key::Space => {
                c.reading.extend(self.romaji.flush().chars());
                if !c.reading.is_empty() {
                    let converting = self.convert(c.reading, c.hints);
                    self.state = State::Converting(converting);
                    return true;
                }
            }
            Key::Enter => {
                c.reading.extend(self.romaji.flush().chars());
                let kana: String = c.reading.iter().collect();
                self.follow_with_kana(&kana);
                commit.push_str(&kana);
                return true;
            }
            Key::Backspace => {
                if !self.romaji.pop() && c.reading.pop().is_none() {
                    return true;
                }
                let len = c.reading.len();
                c.hints.retain(|&p| p <= len);
                c.awaits_okurigana = c.hints.contains(&len);
            }
            Key::Escape => {
                self.romaji.clear();
                return true;
            }
            _ => {}
        }
        self.state = State::Composing(c);
        true
    }

    /// Types an uppercase letter after `len` kana, adding a hint there. Returns the kana it completes.
    fn push_hinted(&mut self, ch: char, len: usize, hints: &mut Vec<usize>) -> String {
        let lower = ch.to_ascii_lowercase();
        let mut hint = len;
        if self.romaji.pending() == "n" && !"aiueoyn'".contains(lower) {
            hint += 1;
        }
        if hint > 0 && !hints.contains(&hint) {
            hints.push(hint);
        }
        self.romaji.push(lower)
    }

    /// Starts conversion if `c` has just received its first okurigana.
    fn composed(&mut self, c: Composing) -> bool {
        let has_okurigana = c.hints.iter().max().is_some_and(|&p| c.reading.len() > p);
        // A pending sequence means that the kana so far is only っ or ん.
        self.state = if c.awaits_okurigana && has_okurigana && self.romaji.pending().is_empty() {
            State::Converting(self.convert_growing(c.reading, c.hints))
        } else {
            State::Composing(c)
        };
        true
    }

    fn convert_growing(&mut self, reading: Vec<char>, hints: Vec<usize>) -> Converting {
        Converting {
            by_okurigana: true,
            growing: true,
            list_open: false,
            ..self.convert(reading, hints)
        }
    }

    fn growing(&mut self, mut c: Converting, key: Key, commit: &mut String) -> bool {
        match key {
            // The candidate is of an earlier word than the one being typed.
            Key::Char(ch) if ch != 'Q' && ch.is_ascii_uppercase() && !c.has_okurigana() => {
                let kana = self.push_hinted(ch, c.reading.len(), &mut c.hints);
                if !kana.is_empty() {
                    c.reading.extend(kana.chars());
                    c = self.convert_growing(c.reading, c.hints);
                }
            }
            Key::Char(ch)
                if ch != 'q'
                    && (ch.is_ascii_lowercase()
                        || "'-".contains(ch)
                        || self.romaji.continues(ch)) =>
            {
                let kana = self.romaji.push(ch);
                if !kana.is_empty() {
                    c.reading.extend(kana.chars());
                    c = self.convert_growing(c.reading, c.hints);
                }
            }
            Key::Backspace => {
                if self.romaji.pop() {
                    self.state = State::Converting(c);
                    return true;
                }
                c.reading.pop();
                let len = c.reading.len();
                c.hints.retain(|&p| p <= len);
                if c.hints.iter().all(|&p| p == len) {
                    self.state = State::Composing(Composing {
                        reading: c.reading,
                        hints: c.hints,
                        ascii: false,
                        awaits_okurigana: true,
                    });
                    return true;
                }
                c = self.convert_growing(c.reading, c.hints);
            }
            Key::Space | Key::Down | Key::Up | Key::Tab | Key::Escape => {
                let kana = self.romaji.flush();
                if !kana.is_empty() {
                    c.reading.extend(kana.chars());
                    c = self.convert_growing(c.reading, c.hints);
                }
                c.growing = false;
                return self.converting(c, key, commit);
            }
            Key::Enter | Key::Char(_) => {
                // Not converted again, so that what is committed is what was shown.
                c.reading.extend(self.romaji.flush().chars());
                c.growing = false;
                return self.converting(c, key, commit);
            }
            _ => {}
        }
        self.state = State::Converting(c);
        true
    }

    fn converting(&mut self, mut c: Converting, key: Key, commit: &mut String) -> bool {
        if c.growing {
            return self.growing(c, key, commit);
        }
        let last = c.candidates.len() - 1;
        match key {
            Key::Tab if self.registration.is_none() => {
                self.registration = Some(Registration {
                    origin: c,
                    surface: String::new(),
                    choices: None,
                });
                return true;
            }
            Key::Space | Key::Down => {
                c.selected = (c.selected + 1).min(last);
                if !c.list_open {
                    c.spaces += 1;
                    c.list_open = c.spaces >= self.config.list_on_space || key == Key::Down;
                }
            }
            Key::Up => c.selected = c.selected.saturating_sub(1),
            Key::Left | Key::Right if c.list_open => {
                let forward = key == Key::Right;
                c.selected = self.config.turn_page(c.selected, last + 1, forward);
            }
            Key::Char(ch) if c.list_open && self.config.select_keys.contains(&ch) => {
                if let Some(index) = self.config.index_for(ch, c.selected, last + 1) {
                    c.selected = index;
                    self.commit_selected(c, commit);
                    self.convert_rest("");
                    return true;
                }
            }
            Key::Char('q' | 'Q') if !c.ascii => {
                self.commit_katakana(&c.reading, commit);
                return true;
            }
            Key::Char(ch) => {
                self.commit_selected(c, commit);
                if is_punctuation(ch) && matches!(self.state, State::Composing(_)) {
                    let punctuation = self.romaji.push(ch);
                    self.convert_rest(&punctuation);
                    return true;
                }
                // Letters leave the rest unconverted: the next one would commit a candidate barely seen.
                return self.dispatch(key.into(), commit);
            }
            Key::Enter => {
                self.commit_selected(c, commit);
                self.convert_rest("");
                return true;
            }
            Key::Escape if c.list_open => c.list_open = false,
            Key::Escape | Key::Backspace => {
                self.state = State::Composing(Composing {
                    reading: c.reading,
                    hints: c.hints,
                    ascii: c.ascii,
                    awaits_okurigana: false,
                });
                return true;
            }
            _ => {}
        }
        self.state = State::Converting(c);
        true
    }

    fn refresh_user_data(&mut self) {
        if let Err(e) = self.converter.user_dictionary().refresh() {
            self.error = Some(e.to_string());
        }
        if let Err(e) = self.converter.history().refresh() {
            self.error = Some(e.to_string());
        }
    }

    fn convert(&mut self, reading: Vec<char>, hints: Vec<usize>) -> Converting {
        self.refresh_user_data();
        let effective: Vec<usize> = hints
            .iter()
            .copied()
            .filter(|&p| p > 0 && p < reading.len())
            .collect();
        let candidates = self.converter.convert(&reading, &effective, &self.context);
        Converting {
            hints,
            ..self.start_converting(reading, candidates, false)
        }
    }

    fn start_converting(
        &self,
        reading: Vec<char>,
        candidates: Vec<Candidate>,
        ascii: bool,
    ) -> Converting {
        Converting {
            reading,
            ascii,
            hints: Vec::new(),
            candidates,
            selected: 0,
            spaces: 1,
            list_open: self.config.list_on_space <= 1,
            by_okurigana: false,
            growing: false,
        }
    }

    fn commit_selected(&mut self, c: Converting, commit: &mut String) {
        self.learn(&c);
        let cand = &c.candidates[c.selected];
        commit.push_str(&cand.surface);
        if c.rest_is_kana() {
            let rest: String = c.reading[cand.len..].iter().collect();
            self.follow_with_kana(&rest);
            commit.push_str(&rest);
        } else if cand.len < c.reading.len() {
            let len = cand.len;
            self.state = State::Composing(Composing {
                reading: c.reading[len..].to_vec(),
                hints: c
                    .hints
                    .iter()
                    .filter(|&&p| p > len)
                    .map(|&p| p - len)
                    .collect(),
                ascii: false,
                awaits_okurigana: false,
            });
        }
    }

    /// Converts what `commit_selected` left, if anything, with `punctuation` after it.
    fn convert_rest(&mut self, punctuation: &str) {
        let mut c = match std::mem::replace(&mut self.state, State::Idle) {
            State::Composing(c) => c,
            state => {
                self.state = state;
                return;
            }
        };
        c.reading.extend(punctuation.chars());
        let len = c.reading.iter().rposition(|&ch| !is_punctuation(ch));
        let tail = c.reading.split_off(len.map_or(0, |i| i + 1));
        let has_okurigana = c.hints.iter().max().is_some_and(|&p| c.reading.len() > p);
        let mut converting = if has_okurigana {
            self.convert_growing(c.reading, c.hints)
        } else {
            self.convert(c.reading, c.hints)
        };
        converting.growing &= tail.is_empty();
        converting.reading.extend(tail);
        self.state = State::Converting(converting);
    }

    fn take_visible(&mut self) -> String {
        let mut text = String::new();
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => text.push_str(&self.romaji.flush()),
            State::Composing(c) => {
                text.extend(c.reading.iter());
                text.push_str(&self.romaji.flush());
            }
            State::Converting(c) => {
                self.learn(&c);
                let cand = &c.candidates[c.selected];
                text.push_str(&cand.surface);
                text.extend(c.reading[cand.len..].iter());
                text.push_str(&self.romaji.flush());
            }
            State::Searching(_) => {}
        }
        text
    }

    fn output(&mut self, consumed: bool, commit: String) -> Output {
        let mut preedit = Vec::new();
        let mut candidates = None;
        if let Some(r) = &self.registration {
            let reading: String = r.origin.reading.iter().collect();
            preedit.push(PreeditSegment {
                text: format!("[登録:{reading}]"),
                kind: SegmentKind::Label,
            });
            if !r.surface.is_empty() {
                preedit.push(PreeditSegment {
                    text: r.surface.clone(),
                    kind: SegmentKind::Composing,
                });
            }
            if let Some(c) = &r.choices {
                candidates = Some(self.config.page(c.selected, &c.words, UserWord::describe));
            }
        }
        let pending = self.romaji.pending();
        match &self.state {
            State::Idle => {}
            State::Composing(c) => {
                preedit.push(PreeditSegment {
                    text: format!("▽{}", with_hints(&c.reading, &c.hints, 0)),
                    kind: SegmentKind::Composing,
                });
            }
            State::Converting(c) => {
                let cand = &c.candidates[c.selected];
                preedit.push(PreeditSegment {
                    text: format!("▼{}", cand.surface),
                    kind: SegmentKind::Converted,
                });
                if cand.len < c.reading.len() {
                    let rest = &c.reading[cand.len..];
                    preedit.push(PreeditSegment {
                        text: if c.rest_is_kana() {
                            rest.iter().collect()
                        } else {
                            format!("▽{}", with_hints(rest, &c.hints, cand.len))
                        },
                        kind: SegmentKind::Composing,
                    });
                }
                if c.list_open {
                    let surface = |c: &Candidate| c.surface.clone();
                    candidates = Some(self.config.page(c.selected, &c.candidates, surface));
                }
            }
            State::Searching(p) => {
                preedit.push(PreeditSegment {
                    text: "[記号]".to_owned(),
                    kind: SegmentKind::Label,
                });
                if !p.query.is_empty() {
                    preedit.push(PreeditSegment {
                        text: p.query.clone(),
                        kind: SegmentKind::Composing,
                    });
                }
                if !p.found.is_empty() {
                    let describe = |s: &Symbol| format!("{}  {}", s.surface, s.name);
                    candidates = Some(self.config.page(p.selected, &p.found, describe));
                }
            }
        }
        if !pending.is_empty() {
            preedit.push(PreeditSegment {
                text: pending.to_owned(),
                kind: SegmentKind::Romaji,
            });
        }
        Output {
            consumed,
            commit,
            preedit,
            candidates,
            mode: self.mode,
            error: self.error.take(),
        }
    }
}

fn with_hints(reading: &[char], hints: &[usize], offset: usize) -> String {
    let mut s = String::new();
    for (i, ch) in reading.iter().enumerate() {
        if i > 0 && hints.contains(&(i + offset)) {
            s.push('*');
        }
        s.push(*ch);
    }
    if !reading.is_empty() && hints.contains(&(reading.len() + offset)) {
        s.push('*');
    }
    s
}
