/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::sync::Arc;

use kizuki_dict::{Dictionary, UserDictionary, UserWord, WordClass, infer_words};

use crate::convert::{Candidate, Converter};
use crate::kana;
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
    /// A problem with the user dictionary, for logging. Input goes on regardless.
    pub error: Option<String>,
}

struct Composing {
    reading: Vec<char>,
    hints: Vec<usize>,
}

struct Converting {
    reading: Vec<char>,
    hints: Vec<usize>,
    candidates: Vec<Candidate>,
    selected: usize,
    spaces: usize,
    list_open: bool,
}

enum State {
    Idle,
    Composing(Composing),
    Converting(Converting),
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
    error: Option<String>,
}

impl Engine {
    /// Registered words are kept in memory only.
    pub fn new(dict: Arc<Dictionary>, config: Config) -> Engine {
        Engine::with_user_dictionary(Arc::new(UserDictionary::in_memory(dict)), config)
    }

    pub fn with_user_dictionary(user: Arc<UserDictionary>, config: Config) -> Engine {
        Engine {
            converter: Converter::with_user_dictionary(user),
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
        self.output(consumed, commit)
    }

    /// Commits whatever is being composed, for when input ends without a key such as on focus loss.
    /// A registration is abandoned and its reading committed.
    pub fn commit(&mut self) -> Output {
        let mut commit = self.take_visible();
        if let Some(r) = self.registration.take() {
            commit = r.origin.reading.iter().collect();
        }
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
        self.mode = Mode::Kana;
        if let Err(e) = self.converter.user_dictionary().add(word) {
            self.error = Some(e.to_string());
        }
    }

    fn switch_mode(&mut self, mode: Mode, commit: &mut String) {
        if mode == Mode::Direct {
            commit.push_str(&self.take_visible());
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
        if m.ctrl || m.alt || m.meta {
            commit.push_str(&self.take_visible());
            return false;
        }
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => self.idle(event.key, commit),
            State::Composing(c) => self.composing(c, event.key, commit),
            State::Converting(c) => self.converting(c, event.key, commit),
        }
    }

    fn idle(&mut self, key: Key, commit: &mut String) -> bool {
        let has_pending = !self.romaji.pending().is_empty();
        match key {
            Key::Char('Q') => {
                commit.push_str(&self.romaji.flush());
                self.state = State::Composing(Composing {
                    reading: Vec::new(),
                    hints: Vec::new(),
                });
                true
            }
            Key::Char('q') => true,
            Key::Char(c) if c.is_ascii_uppercase() => {
                commit.push_str(&self.romaji.flush());
                let mut comp = Composing {
                    reading: Vec::new(),
                    hints: Vec::new(),
                };
                comp.reading
                    .extend(self.romaji.push(c.to_ascii_lowercase()).chars());
                self.state = State::Composing(comp);
                true
            }
            Key::Char(c) if Romaji::accepts(c) => {
                commit.push_str(&self.romaji.push(c));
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

    fn composing(&mut self, mut c: Composing, key: Key, commit: &mut String) -> bool {
        match key {
            Key::Char('q' | 'Q') => {
                c.reading.extend(self.romaji.flush().chars());
                commit.push_str(&kana::to_katakana(&c.reading.iter().collect::<String>()));
                return true;
            }
            Key::Char(ch) if ch.is_ascii_uppercase() => {
                let lower = ch.to_ascii_lowercase();
                let mut hint = c.reading.len();
                if self.romaji.pending() == "n" && !"aiueoyn'".contains(lower) {
                    hint += 1;
                }
                if hint > 0 && !c.hints.contains(&hint) {
                    c.hints.push(hint);
                }
                c.reading.extend(self.romaji.push(lower).chars());
            }
            Key::Char(ch) if Romaji::accepts(ch) => c.reading.extend(self.romaji.push(ch).chars()),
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
                commit.extend(c.reading.iter());
                return true;
            }
            Key::Backspace => {
                if !self.romaji.pop() && c.reading.pop().is_none() {
                    return true;
                }
                let len = c.reading.len();
                c.hints.retain(|&p| p <= len);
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

    fn converting(&mut self, mut c: Converting, key: Key, commit: &mut String) -> bool {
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
            Key::Char(ch) if c.list_open && self.config.select_keys.contains(&ch) => {
                if let Some(index) = self.config.index_for(ch, c.selected, last + 1) {
                    c.selected = index;
                    self.commit_selected(c, commit);
                    return true;
                }
            }
            Key::Char('q' | 'Q') => {
                commit.push_str(&kana::to_katakana(&c.reading.iter().collect::<String>()));
                return true;
            }
            Key::Char(_) => {
                self.commit_selected(c, commit);
                return self.dispatch(key.into(), commit);
            }
            Key::Enter => {
                self.commit_selected(c, commit);
                return true;
            }
            Key::Escape if c.list_open => c.list_open = false,
            Key::Escape | Key::Backspace => {
                self.state = State::Composing(Composing {
                    reading: c.reading,
                    hints: c.hints,
                });
                return true;
            }
            _ => {}
        }
        self.state = State::Converting(c);
        true
    }

    fn convert(&mut self, reading: Vec<char>, hints: Vec<usize>) -> Converting {
        if let Err(e) = self.converter.user_dictionary().refresh() {
            self.error = Some(e.to_string());
        }
        let effective: Vec<usize> = hints
            .iter()
            .copied()
            .filter(|&p| p > 0 && p < reading.len())
            .collect();
        let candidates = self.converter.convert(&reading, &effective);
        Converting {
            reading,
            hints,
            candidates,
            selected: 0,
            spaces: 1,
            list_open: self.config.list_on_space <= 1,
        }
    }

    fn commit_selected(&mut self, c: Converting, commit: &mut String) {
        let cand = &c.candidates[c.selected];
        commit.push_str(&cand.surface);
        if cand.len < c.reading.len() {
            let len = cand.len;
            self.state = State::Composing(Composing {
                reading: c.reading[len..].to_vec(),
                hints: c
                    .hints
                    .iter()
                    .filter(|&&p| p > len)
                    .map(|&p| p - len)
                    .collect(),
            });
        }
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
                let cand = &c.candidates[c.selected];
                text.push_str(&cand.surface);
                text.extend(c.reading[cand.len..].iter());
            }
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
                    preedit.push(PreeditSegment {
                        text: format!(
                            "▽{}",
                            with_hints(&c.reading[cand.len..], &c.hints, cand.len)
                        ),
                        kind: SegmentKind::Composing,
                    });
                }
                if c.list_open {
                    let surface = |c: &Candidate| c.surface.clone();
                    candidates = Some(self.config.page(c.selected, &c.candidates, surface));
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
