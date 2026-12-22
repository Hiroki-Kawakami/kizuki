/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::sync::Arc;

use kizuki_dict::Dictionary;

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
    Up,
    Down,
    Left,
    Right,
    Kana,
    Eisu,
    /// Any key without a meaning of its own here, such as Tab or a function key.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentKind {
    Converted,
    Composing,
    Romaji,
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

pub struct Engine {
    converter: Converter,
    config: Config,
    mode: Mode,
    romaji: Romaji,
    state: State,
}

impl Engine {
    pub fn new(dict: Arc<Dictionary>, config: Config) -> Engine {
        Engine {
            converter: Converter::new(dict),
            config,
            mode: Mode::Kana,
            romaji: Romaji::default(),
            state: State::Idle,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn handle(&mut self, event: KeyEvent) -> Output {
        let mut commit = String::new();
        let consumed = self.dispatch(event, &mut commit);
        self.output(consumed, commit)
    }

    /// Commits whatever is being composed, for when input ends without a key such as on focus loss.
    pub fn commit(&mut self) -> Output {
        let commit = self.take_visible();
        self.output(true, commit)
    }

    /// Switches the mode without a key press. Leaving kana mode commits whatever is being composed.
    pub fn set_mode(&mut self, mode: Mode) -> Output {
        let mut commit = String::new();
        self.switch_mode(mode, &mut commit);
        self.output(true, commit)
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
                    self.state = State::Converting(self.convert(c.reading, c.hints));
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
        let page_size = self.config.select_keys.len();
        match key {
            Key::Space | Key::Down => {
                c.selected = (c.selected + 1).min(last);
                if !c.list_open {
                    c.spaces += 1;
                    c.list_open = c.spaces >= self.config.list_on_space || key == Key::Down;
                }
            }
            Key::Up => c.selected = c.selected.saturating_sub(1),
            Key::Char(ch) if c.list_open && self.config.select_keys.contains(&ch) => {
                let page_start = c.selected / page_size * page_size;
                let index = page_start
                    + self
                        .config
                        .select_keys
                        .iter()
                        .position(|&k| k == ch)
                        .unwrap();
                if index <= last {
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

    fn convert(&self, reading: Vec<char>, hints: Vec<usize>) -> Converting {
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

    fn output(&self, consumed: bool, commit: String) -> Output {
        let mut preedit = Vec::new();
        let mut candidates = None;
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
                    let page_size = self.config.select_keys.len();
                    let page_start = c.selected / page_size * page_size;
                    let items = c.candidates[page_start..]
                        .iter()
                        .zip(&self.config.select_keys)
                        .map(|(cand, &k)| (k, cand.surface.clone()))
                        .collect();
                    candidates = Some(CandidateList {
                        items,
                        selected: c.selected - page_start,
                        position: c.selected,
                        total: c.candidates.len(),
                    });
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
