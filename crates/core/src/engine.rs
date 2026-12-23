/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::sync::Arc;

use kizuki_dict::{
    Choice, Conversion, ConversionLog, Dictionary, History, Record, Symbol, UserDictionary,
    UserWord, WordClass, infer_words,
};

use crate::convert::{Candidate, Converter, Start};
use crate::kana;
use crate::palette::Palette;
use crate::ranking::Context;
use crate::romaji::Romaji;
use crate::undo::{Origin, Recent, TypedKeys};

const LOGGED_CANDIDATES: usize = 5;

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
    /// Milliseconds from any fixed point. None for a key that must not count as pressed twice in a row,
    /// such as one held down.
    pub time_ms: Option<u64>,
}

impl From<Key> for KeyEvent {
    fn from(key: Key) -> Self {
        KeyEvent {
            key,
            modifiers: Modifiers::default(),
            time_ms: None,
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
    /// The longest time between two presses of a mode key that count as a double press.
    pub double_press_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            select_keys: "123456789".chars().collect(),
            list_on_space: 2,
            double_press_ms: 350,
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
    /// The caller should call `Engine::supply_text` right away.
    pub needs_text: bool,
    /// Text that `commit` and `preedit` take the place of: the selection if there is one, or else what is
    /// right before the text being composed. Empty when nothing is replaced.
    pub replaces: String,
    pub commit: String,
    pub preedit: Vec<PreeditSegment>,
    pub candidates: Option<CandidateList>,
    pub mode: Mode,
    /// A problem with the user dictionary, the history or the log. Input goes on regardless.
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
    start: Start,
}

struct Converting {
    reading: Vec<char>,
    ascii: bool,
    start: Start,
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
    /// symbols.
    fn rest_is_kana(&self) -> bool {
        let len = self.candidates[self.selected].len;
        (self.by_okurigana && len >= self.last_hint())
            || self.reading[len..].iter().all(|&c| is_symbol(c))
    }

    /// Whether the selected candidate extends into the last okurigana.
    fn has_okurigana(&self) -> bool {
        self.candidates[self.selected].len > self.last_hint()
    }

    fn last_hint(&self) -> usize {
        self.hints.iter().max().copied().unwrap_or(0)
    }
}

/// Whether `c` is not part of a word: punctuation, brackets, spaces and so on, but not ー.
fn is_symbol(c: char) -> bool {
    !c.is_alphanumeric()
}

/// Input of a word to register. While it is open, `Engine::state` belongs to that input and what it
/// commits goes to `surface`.
struct Registration {
    origin: Converting,
    surface: String,
    /// How many letters at the end of `surface` are romaji that did not become kana.
    letters: usize,
    choices: Option<Choices>,
}

impl Registration {
    fn resume(&mut self, romaji: &mut Romaji) {
        let mut surface: Vec<char> = self.surface.chars().collect();
        let mut letters = surface.split_off(surface.len() - self.letters);
        if romaji.resume(&mut letters) {
            self.letters = letters.len();
            self.surface = surface.into_iter().chain(letters).collect();
        }
    }
}

struct Choices {
    words: Vec<UserWord>,
    selected: usize,
}

/// What `Engine::track_keys` compares with.
struct Before {
    len: usize,
    is_idle: bool,
    is_converting: bool,
}

pub struct Engine {
    converter: Converter,
    config: Config,
    mode: Mode,
    romaji: Romaji,
    state: State,
    /// Kana typed outside ▽ that is not committed yet. Always empty unless `state` is idle, and during
    /// a registration.
    plain: String,
    registration: Option<Registration>,
    context: Context,
    recent: Option<Recent>,
    typed: TypedKeys,
    origin: Option<Origin>,
    last_mode_press: Option<(Key, u64)>,
    awaits_text: bool,
    log: Option<Arc<ConversionLog>>,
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
            plain: String::new(),
            registration: None,
            recent: None,
            typed: TypedKeys::default(),
            origin: None,
            last_mode_press: None,
            awaits_text: false,
            log: None,
            error: None,
        }
    }

    pub fn set_log(&mut self, log: Arc<ConversionLog>) {
        self.log = Some(log);
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn handle(&mut self, event: KeyEvent) -> Output {
        self.awaits_text = false;
        if self.is_double_press(event) && self.registration.is_none() {
            match event.key {
                Key::Kana if matches!(self.state, State::Idle) => return self.convert_again(),
                Key::Eisu if self.is_composing() => return self.commit_as_typed(),
                _ => {}
            }
        }
        let mut commit = String::new();
        let consumed = if self.registration.is_some() {
            self.registering(event, &mut commit);
            self.typed = if self.is_composing() {
                TypedKeys::unknown()
            } else {
                TypedKeys::default()
            };
            true
        } else {
            let before = Before {
                len: self.typed_len(),
                is_idle: matches!(self.state, State::Idle),
                is_converting: matches!(self.state, State::Converting(_)),
            };
            let consumed = self.dispatch(event, &mut commit);
            if consumed {
                self.track_keys(event, before, &commit);
            } else {
                self.typed.reset();
            }
            consumed
        };
        self.record(&commit);
        if !consumed {
            self.forget_context();
            self.recent = None;
        }
        self.output(consumed, commit)
    }

    fn is_composing(&self) -> bool {
        !matches!(self.state, State::Idle)
            || !self.plain.is_empty()
            || !self.romaji.pending().is_empty()
    }

    /// The length of what is being composed, without pending romaji.
    fn typed_len(&self) -> usize {
        match &self.state {
            State::Idle => self.plain.chars().count(),
            State::Composing(c) => c.reading.len(),
            State::Converting(c) => c.reading.len(),
            State::Searching(_) => 0,
        }
    }

    /// Updates `typed` by how the event changed what is being composed.
    fn track_keys(&mut self, event: KeyEvent, mut before: Before, commit: &str) {
        let is_idle = matches!(self.state, State::Idle);
        let is_composing = self.is_composing();
        if self.typed.take_settled() || matches!(event.key, Key::Kana | Key::Eisu) {
            return;
        }
        if !commit.is_empty() || before.is_idle && !is_idle {
            self.typed.reset();
            before.len = 0;
            if !is_composing {
                return;
            }
        }
        let typed = match event.key {
            _ if event.modifiers != Modifiers::default() => None,
            Key::Char(c) => Some(c),
            // Further presses choose a candidate.
            Key::Space if !(before.is_converting && self.typed.ends_with_space()) => Some(' '),
            _ => None,
        };
        if typed.is_none() && !is_composing {
            self.typed.reset();
            return;
        }
        let pending = self.romaji.pending().chars().count();
        let len = self.typed_len();
        if let Some(c) = typed {
            self.typed.press(c);
        }
        if typed.is_some() || len > before.len {
            self.typed.complete(pending, len.saturating_sub(before.len));
        } else if len < before.len && pending > 0 {
            // `Romaji::resume` took back what is pending now.
            self.typed.erase((before.len - len).saturating_sub(pending));
            self.typed.resume(pending);
        } else {
            self.typed.erase(before.len - len);
            self.typed.truncate_pending(pending);
        }
        if before.is_converting && matches!(self.state, State::Composing(_)) {
            self.typed.drop_space();
        }
    }

    /// Commits what is being composed as the keys it was typed with, or as it is if they are not known.
    fn commit_as_typed(&mut self) -> Output {
        let typed = match &self.state {
            State::Composing(c) if c.ascii => Some(c.reading.iter().collect()),
            State::Converting(c) if c.ascii => Some(c.reading.iter().collect()),
            _ => self.typed.text(),
        };
        let commit = match typed {
            Some(keys) => {
                let (mut reading, hints) = match &self.state {
                    State::Composing(c) => (c.reading.iter().collect(), c.hints.clone()),
                    State::Converting(c) => (c.reading.iter().collect(), c.hints.clone()),
                    _ => (self.plain.clone(), Vec::new()),
                };
                reading.push_str(self.romaji.pending());
                self.log_unconverted(&reading, &hints, &keys);
                self.state = State::Idle;
                self.plain.clear();
                self.romaji.clear();
                self.recent = None;
                keys
            }
            None => self.take_visible(),
        };
        self.typed.reset();
        self.record(&commit);
        self.forget_context();
        self.output(true, commit)
    }

    fn convert_again(&mut self) -> Output {
        let kana = self.romaji.flush();
        self.typed.complete(0, kana.chars().count());
        self.plain.push_str(&kana);
        let recent = self.recent.as_ref();
        if self.plain.is_empty() || recent.is_some_and(|r| r.whole_reading(&self.plain).is_some()) {
            self.awaits_text = true;
        } else {
            self.convert_plain();
        }
        Output {
            needs_text: self.awaits_text,
            ..self.output(true, String::new())
        }
    }

    fn convert_plain(&mut self) {
        let plain = std::mem::take(&mut self.plain);
        let reading = plain.chars().collect();
        let converting = self.convert_words(reading, Vec::new(), Start::Unmarked);
        self.state = State::Converting(converting);
        self.origin = Some(Origin {
            text: String::new(),
            plain,
            recent: None,
            typed: self.typed.clone(),
        });
    }

    fn is_double_press(&mut self, event: KeyEvent) -> bool {
        let last = self.last_mode_press.take();
        if !matches!(event.key, Key::Kana | Key::Eisu) {
            return false;
        }
        let Some(time) = event.time_ms else {
            return false;
        };
        if let Some((key, last_time)) = last
            && key == event.key
            && time.saturating_sub(last_time) <= self.config.double_press_ms
        {
            return true;
        }
        self.last_mode_press = Some((event.key, time));
        false
    }

    fn record(&mut self, commit: &str) {
        if self.registration.is_some() {
            return;
        }
        if let Some(recent) = &mut self.recent {
            recent.record(commit);
        }
        if matches!(self.state, State::Idle) {
            self.origin = None;
        }
    }

    /// Answers `Output::needs_text` with the selected text and what is right before it, or before what is
    /// being composed when nothing is selected. Both are empty if the application does not tell.
    pub fn supply_text(&mut self, selected: &str, before: &str) -> Output {
        let mut replaced = None;
        if std::mem::take(&mut self.awaits_text) {
            replaced = if selected.is_empty() {
                self.reconvert_recent(before)
            } else {
                self.reconvert_selection(selected)
            };
            if replaced.is_none() && !self.plain.is_empty() {
                self.convert_plain();
            }
        }
        Output {
            replaces: replaced.unwrap_or_default(),
            ..self.output(true, String::new())
        }
    }

    fn reconvert_selection(&mut self, selected: &str) -> Option<String> {
        self.refresh_user_data();
        let reading = self.converter.reading_of(selected)?;
        self.forget_context();
        self.recent = None;
        let converting = self.convert_words(reading, Vec::new(), Start::Unmarked);
        self.show_again(converting, selected);
        self.origin = Some(Origin {
            text: selected.to_owned(),
            plain: String::new(),
            recent: None,
            typed: TypedKeys::default(),
        });
        self.typed = TypedKeys::unknown();
        Some(selected.to_owned())
    }

    fn reconvert_recent(&mut self, before: &str) -> Option<String> {
        let recent = self.recent.take_if(|r| before.ends_with(&r.text))?;
        let reading = recent.whole_reading(&self.plain)?;
        let plain = std::mem::take(&mut self.plain);
        self.context = recent.context.clone();
        let converting = if recent.ascii {
            let ascii: String = reading.iter().collect();
            let candidates = self.converter.convert_ascii(&ascii, &self.context);
            self.start_converting(reading, candidates, true)
        } else {
            self.convert_words(reading, recent.hints.clone(), Start::Marked)
        };
        self.show_again(converting, &format!("{}{plain}", recent.text));
        let text = recent.text.clone();
        self.origin = Some(Origin {
            text: text.clone(),
            plain,
            recent: Some(recent),
            typed: self.typed.clone(),
        });
        self.typed = TypedKeys::unknown();
        Some(text)
    }

    /// Converts all but the symbols at the end.
    fn convert_words(
        &mut self,
        mut reading: Vec<char>,
        hints: Vec<usize>,
        start: Start,
    ) -> Converting {
        let len = reading.iter().rposition(|&c| !is_symbol(c));
        let rest = reading.split_off(len.map_or(reading.len(), |i| i + 1));
        let mut converting = self.convert(reading, hints, start);
        converting.reading.extend(rest);
        converting.by_okurigana = !converting.hints.is_empty();
        converting
    }

    /// Opens the list at the candidate that `text` was written with.
    fn show_again(&mut self, mut converting: Converting, text: &str) {
        let candidates = converting.candidates.iter().enumerate();
        converting.selected = candidates
            .filter(|(_, c)| text.starts_with(&c.surface))
            .max_by_key(|(i, c)| (c.len, std::cmp::Reverse(*i)))
            .map_or(0, |(i, _)| i);
        converting.list_open = true;
        self.state = State::Converting(converting);
    }

    /// Stops relating the next word to the last one, for when the cursor may have moved without a key.
    pub fn forget_context(&mut self) {
        self.context = Context::default();
    }

    /// Commits whatever is being composed, for when input ends without a key such as on focus loss.
    /// A registration is abandoned and its reading committed. Text being converted again is put back.
    pub fn commit(&mut self) -> Output {
        self.awaits_text = false;
        let mut commit = String::new();
        if self.origin.is_some() {
            self.registration = None;
            self.put_back(&mut commit);
            commit.push_str(&self.take_visible());
        } else {
            commit = self.take_visible();
            if let Some(r) = self.registration.take() {
                commit = r.origin.reading.iter().collect();
                self.log_unconverted(&commit, &r.origin.hints, &commit);
                self.recent = None;
            }
        }
        self.typed.reset();
        self.record(&commit);
        self.forget_context();
        self.output(true, commit)
    }

    fn put_back(&mut self, commit: &mut String) {
        self.state = State::Idle;
        self.romaji.clear();
        let Some(origin) = self.origin.take() else {
            return;
        };
        self.plain = origin.plain;
        self.typed.settle(origin.typed);
        if !origin.text.is_empty() {
            commit.push_str(&origin.text);
            self.recent = origin.recent.map(|recent| Recent {
                text: String::new(),
                ..recent
            });
            self.forget_context();
        }
    }

    /// Switches the mode without a key press. What is being composed stays until the next key.
    pub fn set_mode(&mut self, mode: Mode) -> Output {
        let mut commit = String::new();
        self.switch_mode(mode, &mut commit);
        if let Some(r) = &mut self.registration {
            if !commit.is_empty() {
                r.letters = 0;
            }
            r.surface.push_str(&commit);
            commit.clear();
        }
        self.record(&commit);
        self.output(true, commit)
    }

    fn registering(&mut self, event: KeyEvent, commit: &mut String) {
        if self.registration.as_ref().unwrap().choices.is_some() {
            self.choosing(event, commit);
            return;
        }
        let is_kana = self.mode == Mode::Kana && matches!(self.state, State::Idle);
        let mut text = String::new();
        let consumed = self.dispatch(event, &mut text);
        let r = self.registration.as_mut().unwrap();
        r.surface.push_str(&text);
        let has_modifiers = event.modifiers != Modifiers::default();
        match event.key {
            Key::Char(c) if is_kana && !has_modifiers && c.is_ascii_lowercase() => {
                let is_letter = |c: &char| c.is_ascii_lowercase();
                let added = text.chars().rev().take_while(is_letter).count();
                if added < text.chars().count() {
                    r.letters = 0;
                }
                r.letters += added;
            }
            Key::Backspace if is_kana && !has_modifiers => {
                if !consumed {
                    r.surface.pop();
                    r.letters = r.letters.saturating_sub(1);
                }
                r.resume(&mut self.romaji);
                return;
            }
            _ if !text.is_empty() || !consumed => r.letters = 0,
            _ => {}
        }
        if consumed || has_modifiers {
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
            self.log(|| Record::Registration {
                word: word.clone(),
                text: r.surface.clone(),
            });
        }
        if let Some(recent) = self.origin.take().and_then(|o| o.recent) {
            self.converter.unlearn(&recent.learned);
        }
        self.recent = None;
        self.forget_context();
        self.mode = Mode::Kana;
        if let Err(e) = self.converter.user_dictionary().add(word) {
            self.error = Some(e.to_string());
        }
    }

    fn switch_mode(&mut self, mode: Mode, commit: &mut String) {
        if mode == Mode::Direct {
            if self.registration.is_some() || matches!(self.state, State::Searching(_)) {
                commit.push_str(&self.take_visible());
            }
            if self.registration.is_none() && !self.is_composing() {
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
        let m = event.modifiers;
        if self.mode == Mode::Direct {
            if self.registration.is_some() || !self.is_composing() {
                return false;
            }
            let is_enter = event.key == Key::Enter && m == Modifiers::default();
            if is_enter
                || m != Modifiers::default()
                || matches!(event.key, Key::Char(_) | Key::Space)
            {
                commit.push_str(&self.take_visible());
                self.forget_context();
                return is_enter;
            }
        }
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
        if event.key == Key::Escape
            && self.registration.is_none()
            && self.origin.is_some()
            && matches!(self.state, State::Composing(_) | State::Converting(_))
        {
            self.put_back(commit);
            return true;
        }
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle if self.registration.is_some() => self.idle(event.key, commit),
            State::Idle => self.typing_plain(event.key, commit),
            State::Composing(c) => self.composing(c, event.key, commit),
            State::Converting(c) => self.converting(c, event.key, commit),
            State::Searching(p) => self.searching(p, event.key, commit),
        }
    }

    /// Commits the reading in the width that Ctrl and `ch` stand for. Returns false if they stand for none.
    fn commit_other_width(&mut self, ch: char, commit: &mut String) -> bool {
        let (reading, hints, ascii) = match &self.state {
            State::Composing(c) => (&c.reading, c.hints.clone(), c.ascii),
            State::Converting(c) => (&c.reading, c.hints.clone(), c.ascii),
            _ => return false,
        };
        let mut text: String = reading.iter().collect();
        let to_other_width = match (ch, ascii) {
            ('q', false) => kana::to_halfwidth_katakana,
            ('e', true) => kana::to_fullwidth,
            _ => return false,
        };
        text.push_str(&self.romaji.flush());
        let converted = to_other_width(&text);
        self.log_unconverted(&text, &hints, &converted);
        commit.push_str(&converted);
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

    /// What is typed to register a word is not logged.
    fn log(&self, record: impl FnOnce() -> Record) {
        if let Some(log) = &self.log
            && self.registration.is_none()
            && log.is_enabled()
        {
            log.add(&record());
        }
    }

    fn log_kana(&self, text: &str) {
        if !text.is_empty() {
            self.log(|| Record::Kana { text: text.into() });
        }
    }

    fn log_unconverted(&self, reading: &str, hints: &[usize], text: &str) {
        if !reading.is_empty() {
            self.log(|| Record::Unconverted {
                reading: reading.into(),
                hints: hints.to_vec(),
                text: text.into(),
            });
        }
    }

    fn log_conversion(&self, c: &Converting) {
        let choice = |c: &Candidate| Choice {
            text: c.surface.clone(),
            len: c.len,
            score: c.score,
            is_registered: c.registered,
        };
        let origin = self.origin.as_ref().filter(|o| !o.text.is_empty());
        self.log(|| {
            Record::Conversion(Conversion {
                reading: c.reading.iter().collect(),
                hints: c.hints.clone(),
                is_ascii: c.ascii,
                is_rest: c.start == Start::Rest,
                is_unmarked: c.start == Start::Unmarked,
                previous: self.context.word.clone(),
                previous_pos: self.context.rid,
                previous_tail: self.context.tail.clone(),
                candidates: c
                    .candidates
                    .iter()
                    .take(LOGGED_CANDIDATES)
                    .map(choice)
                    .collect(),
                selected: c.selected,
                chosen: choice(&c.candidates[c.selected]),
                replaces: origin.map(|o| o.text.clone()),
                corrects: origin
                    .and_then(|o| o.recent.as_ref())
                    .map(|r| r.surface.clone()),
            })
        });
    }

    /// `start` is where the candidate begins in the text being committed.
    fn learn(&mut self, c: &Converting, start: usize) {
        if self.registration.is_some() {
            return;
        }
        self.log_conversion(c);
        let chosen = &c.candidates[c.selected];
        let converter = &self.converter;
        let mut text = chosen.surface.clone();
        text.extend(&c.reading[chosen.len..]);
        let learned = match self.origin.take() {
            Some(origin)
                if !origin.text.is_empty() && origin.text.clone() + &origin.plain == text =>
            {
                origin.recent.map(|r| r.learned).unwrap_or_default()
            }
            Some(Origin {
                recent: Some(recent),
                ..
            }) => {
                converter.unlearn(&recent.learned);
                converter.learn_correction(&c.candidates, c.selected, &self.context)
            }
            _ => converter.learn(&c.candidates, c.selected, &self.context),
        };
        let context = converter.context_after(chosen);
        self.recent = Some(Recent {
            reading: c.reading[..chosen.len].to_vec(),
            hints: c
                .hints
                .iter()
                .copied()
                .filter(|&p| p <= chosen.len)
                .collect(),
            ascii: c.ascii,
            surface: chosen.surface.clone(),
            context: std::mem::replace(&mut self.context, context),
            learned,
            text: String::new(),
            start: Some(start),
        });
    }

    fn commit_katakana(&mut self, reading: &[char], hints: &[usize], commit: &mut String) {
        let reading: String = reading.iter().collect();
        let katakana = kana::to_katakana(&reading);
        self.log_unconverted(&reading, hints, &katakana);
        commit.push_str(&katakana);
        if self.registration.is_none() {
            self.forget_context();
        }
    }

    fn typing_plain(&mut self, key: Key, commit: &mut String) -> bool {
        let has_pending = !self.romaji.pending().is_empty();
        if let Key::Char(_) = key {
            let mut text = String::new();
            self.idle(key, &mut text);
            self.plain.push_str(&text);
            if !matches!(self.state, State::Idle) || text.ends_with(is_symbol) {
                self.commit_plain(commit);
            }
            return true;
        }
        if !has_pending && self.plain.is_empty() {
            return false;
        }
        match key {
            Key::Space => {
                self.plain.push_str(&self.romaji.flush());
                self.plain.push(' ');
            }
            Key::Enter => {
                self.plain.push_str(&self.romaji.flush());
                self.commit_plain(commit);
            }
            Key::Backspace => {
                if !self.romaji.pop() {
                    self.plain.pop();
                }
                let mut plain = self.plain.chars().collect();
                if self.romaji.resume(&mut plain) {
                    self.plain = plain.into_iter().collect();
                }
            }
            Key::Escape => {
                self.romaji.clear();
                self.plain.clear();
            }
            _ => {}
        }
        true
    }

    fn commit_plain(&mut self, commit: &mut String) {
        let plain = std::mem::take(&mut self.plain);
        self.follow_with_kana(&plain);
        self.log_kana(&plain);
        commit.push_str(&plain);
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
                let text: String = c.reading.iter().collect();
                self.log_unconverted(&text, &[], &text);
                commit.push_str(&text);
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
                self.commit_katakana(&c.reading, &c.hints, commit);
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
                    let converting = self.convert(c.reading, c.hints, c.start);
                    self.state = State::Converting(converting);
                    return true;
                }
            }
            Key::Enter => {
                c.reading.extend(self.romaji.flush().chars());
                let kana: String = c.reading.iter().collect();
                self.follow_with_kana(&kana);
                self.log_unconverted(&kana, &c.hints, &kana);
                commit.push_str(&kana);
                return true;
            }
            Key::Backspace => {
                if !self.romaji.pop() && c.reading.pop().is_none() {
                    return true;
                }
                self.romaji.resume(&mut c.reading);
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
            State::Converting(self.convert_growing(c.reading, c.hints, c.start))
        } else {
            State::Composing(c)
        };
        true
    }

    fn convert_growing(
        &mut self,
        reading: Vec<char>,
        hints: Vec<usize>,
        start: Start,
    ) -> Converting {
        Converting {
            by_okurigana: true,
            growing: true,
            list_open: false,
            ..self.convert(reading, hints, start)
        }
    }

    fn growing(&mut self, mut c: Converting, key: Key, commit: &mut String) -> bool {
        match key {
            // The candidate is of an earlier word than the one being typed.
            Key::Char(ch) if ch != 'Q' && ch.is_ascii_uppercase() && !c.has_okurigana() => {
                let kana = self.push_hinted(ch, c.reading.len(), &mut c.hints);
                if !kana.is_empty() {
                    c.reading.extend(kana.chars());
                    c = self.convert_growing(c.reading, c.hints, c.start);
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
                    if kana.ends_with(is_symbol) {
                        c.growing = false;
                        return self.converting(c, Key::Enter, commit);
                    }
                    c = self.convert_growing(c.reading, c.hints, c.start);
                }
            }
            Key::Backspace => {
                let has_popped = self.romaji.pop();
                if !has_popped {
                    c.reading.pop();
                }
                if !self.romaji.resume(&mut c.reading) && has_popped {
                    self.state = State::Converting(c);
                    return true;
                }
                let len = c.reading.len();
                c.hints.retain(|&p| p <= len);
                if c.hints.iter().all(|&p| p == len) {
                    self.state = State::Composing(Composing {
                        reading: c.reading,
                        hints: c.hints,
                        ascii: false,
                        start: c.start,
                        awaits_okurigana: true,
                    });
                    return true;
                }
                c = self.convert_growing(c.reading, c.hints, c.start);
            }
            Key::Space | Key::Down | Key::Up | Key::Tab | Key::Escape => {
                let kana = self.romaji.flush();
                if !kana.is_empty() {
                    c.reading.extend(kana.chars());
                    c = self.convert_growing(c.reading, c.hints, c.start);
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
                    letters: 0,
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
                self.commit_katakana(&c.reading, &c.hints, commit);
                return true;
            }
            Key::Char(ch) => {
                self.commit_selected(c, commit);
                let is_symbol_key = is_symbol(ch) && ch != '-';
                if is_symbol_key && matches!(self.state, State::Composing(_)) {
                    let symbol = self.romaji.push(ch);
                    self.convert_rest(&symbol);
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
                    start: c.start,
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
        if let Some(e) = self.log.as_ref().and_then(|l| l.take_error()) {
            self.error = Some(e.to_string());
        }
    }

    fn convert(&mut self, reading: Vec<char>, hints: Vec<usize>, start: Start) -> Converting {
        self.refresh_user_data();
        let effective: Vec<usize> = hints
            .iter()
            .copied()
            .filter(|&p| p > 0 && p < reading.len())
            .collect();
        let candidates = self
            .converter
            .convert(&reading, &effective, start, &self.context);
        Converting {
            hints,
            start,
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
            start: Start::Marked,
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
        self.learn(&c, commit.len());
        let cand = &c.candidates[c.selected];
        commit.push_str(&cand.surface);
        if c.rest_is_kana() {
            let rest: String = c.reading[cand.len..].iter().collect();
            self.follow_with_kana(&rest);
            self.log_kana(&rest);
            commit.push_str(&rest);
        } else if cand.len < c.reading.len() {
            let len = cand.len;
            self.typed.settle(TypedKeys::unknown());
            self.state = State::Composing(Composing {
                reading: c.reading[len..].to_vec(),
                hints: c
                    .hints
                    .iter()
                    .filter(|&&p| p > len)
                    .map(|&p| p - len)
                    .collect(),
                ascii: false,
                start: Start::Rest,
                awaits_okurigana: false,
            });
        }
    }

    /// Converts what `commit_selected` left, if anything, with `symbol` after it.
    fn convert_rest(&mut self, symbol: &str) {
        let mut c = match std::mem::replace(&mut self.state, State::Idle) {
            State::Composing(c) => c,
            state => {
                self.state = state;
                return;
            }
        };
        c.reading.extend(symbol.chars());
        let len = c.reading.iter().rposition(|&ch| !is_symbol(ch));
        let tail = c.reading.split_off(len.map_or(0, |i| i + 1));
        let has_okurigana = c.hints.iter().max().is_some_and(|&p| c.reading.len() > p);
        let mut converting = if has_okurigana {
            self.convert_growing(c.reading, c.hints, c.start)
        } else {
            self.convert(c.reading, c.hints, c.start)
        };
        converting.growing &= tail.is_empty();
        converting.reading.extend(tail);
        self.state = State::Converting(converting);
    }

    fn take_visible(&mut self) -> String {
        let mut text = String::new();
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => {
                text = std::mem::take(&mut self.plain);
                text.push_str(&self.romaji.flush());
                self.log_kana(&text);
            }
            State::Composing(c) => {
                text.extend(c.reading.iter());
                text.push_str(&self.romaji.flush());
                self.log_unconverted(&text, &c.hints, &text);
            }
            State::Converting(c) => {
                self.learn(&c, 0);
                let cand = &c.candidates[c.selected];
                let mut rest: String = c.reading[cand.len..].iter().collect();
                rest.push_str(&self.romaji.flush());
                self.log_kana(&rest);
                text.push_str(&cand.surface);
                text.push_str(&rest);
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
            State::Idle => {
                if !self.plain.is_empty() {
                    preedit.push(PreeditSegment {
                        text: self.plain.clone(),
                        kind: SegmentKind::Composing,
                    });
                }
            }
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
            needs_text: false,
            replaces: String::new(),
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
