/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

//! C ABI over the engine. The contract is documented in `include/kizuki.h`.

#![allow(clippy::missing_safety_doc)]

use std::ffi::{CStr, c_char};
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use kizuki_core::{
    Config, ConversionLog, Dictionary, Engine, History, Key, KeyEvent, Mode, Modifiers, Output,
    SegmentKind, UserDictionary,
};

pub const KIZUKI_KEY_OTHER: u32 = 0;
pub const KIZUKI_KEY_CHAR: u32 = 1;
pub const KIZUKI_KEY_SPACE: u32 = 2;
pub const KIZUKI_KEY_ENTER: u32 = 3;
pub const KIZUKI_KEY_BACKSPACE: u32 = 4;
pub const KIZUKI_KEY_ESCAPE: u32 = 5;
pub const KIZUKI_KEY_UP: u32 = 6;
pub const KIZUKI_KEY_DOWN: u32 = 7;
pub const KIZUKI_KEY_LEFT: u32 = 8;
pub const KIZUKI_KEY_RIGHT: u32 = 9;
pub const KIZUKI_KEY_KANA: u32 = 10;
pub const KIZUKI_KEY_EISU: u32 = 11;
pub const KIZUKI_KEY_TAB: u32 = 12;

pub const KIZUKI_MODIFIER_CTRL: u32 = 1 << 0;
pub const KIZUKI_MODIFIER_ALT: u32 = 1 << 1;
pub const KIZUKI_MODIFIER_META: u32 = 1 << 2;

pub const KIZUKI_MODE_DIRECT: u32 = 0;
pub const KIZUKI_MODE_KANA: u32 = 1;

pub const KIZUKI_SEGMENT_CONVERTED: u32 = 0;
pub const KIZUKI_SEGMENT_COMPOSING: u32 = 1;
pub const KIZUKI_SEGMENT_ROMAJI: u32 = 2;
pub const KIZUKI_SEGMENT_LABEL: u32 = 3;

pub struct KizukiDictionary {
    user: Arc<UserDictionary>,
    history: Arc<History>,
    log: Option<Arc<ConversionLog>>,
}

/// `raw` points into the other fields, which stay untouched until the next `publish`.
pub struct KizukiEngine {
    engine: Engine,
    output: Output,
    preedit: Vec<KizukiSegment>,
    candidates: Vec<KizukiCandidate>,
    raw: KizukiOutput,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KizukiStr {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KizukiKeyEvent {
    pub key: u32,
    pub character: u32,
    pub modifiers: u32,
    pub time_ms: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KizukiSegment {
    pub text: KizukiStr,
    pub kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KizukiCandidate {
    pub text: KizukiStr,
    pub key: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KizukiOutput {
    pub consumed: bool,
    pub needs_text: bool,
    pub mode: u32,
    pub replaces: KizukiStr,
    pub commit: KizukiStr,
    pub preedit: *const KizukiSegment,
    pub preedit_len: usize,
    pub candidates: *const KizukiCandidate,
    pub candidates_len: usize,
    pub candidate_selected: usize,
    pub candidate_position: usize,
    pub candidate_total: usize,
    pub error: KizukiStr,
}

const EMPTY: KizukiStr = KizukiStr {
    ptr: ptr::null(),
    len: 0,
};

impl KizukiStr {
    /// Empty if the bytes are not UTF-8.
    unsafe fn as_str<'a>(self) -> &'a str {
        if self.len == 0 {
            return "";
        }
        let bytes = unsafe { std::slice::from_raw_parts(self.ptr, self.len) };
        std::str::from_utf8(bytes).unwrap_or_default()
    }
}

impl From<&String> for KizukiStr {
    fn from(s: &String) -> Self {
        KizukiStr {
            ptr: s.as_ptr(),
            len: s.len(),
        }
    }
}

impl From<KizukiKeyEvent> for KeyEvent {
    fn from(event: KizukiKeyEvent) -> Self {
        let key = match event.key {
            KIZUKI_KEY_CHAR => char::from_u32(event.character).map_or(Key::Other, Key::Char),
            KIZUKI_KEY_SPACE => Key::Space,
            KIZUKI_KEY_ENTER => Key::Enter,
            KIZUKI_KEY_BACKSPACE => Key::Backspace,
            KIZUKI_KEY_ESCAPE => Key::Escape,
            KIZUKI_KEY_UP => Key::Up,
            KIZUKI_KEY_DOWN => Key::Down,
            KIZUKI_KEY_LEFT => Key::Left,
            KIZUKI_KEY_RIGHT => Key::Right,
            KIZUKI_KEY_KANA => Key::Kana,
            KIZUKI_KEY_EISU => Key::Eisu,
            KIZUKI_KEY_TAB => Key::Tab,
            _ => Key::Other,
        };
        KeyEvent {
            key,
            modifiers: Modifiers {
                ctrl: event.modifiers & KIZUKI_MODIFIER_CTRL != 0,
                alt: event.modifiers & KIZUKI_MODIFIER_ALT != 0,
                meta: event.modifiers & KIZUKI_MODIFIER_META != 0,
            },
            time_ms: Some(event.time_ms).filter(|&t| t != 0),
        }
    }
}

impl KizukiEngine {
    fn publish(&mut self, output: Output) -> *const KizukiOutput {
        self.output = output;
        let output = &self.output;
        self.preedit = output
            .preedit
            .iter()
            .map(|s| KizukiSegment {
                text: (&s.text).into(),
                kind: match s.kind {
                    SegmentKind::Converted => KIZUKI_SEGMENT_CONVERTED,
                    SegmentKind::Composing => KIZUKI_SEGMENT_COMPOSING,
                    SegmentKind::Romaji => KIZUKI_SEGMENT_ROMAJI,
                    SegmentKind::Label => KIZUKI_SEGMENT_LABEL,
                },
            })
            .collect();
        let list = output.candidates.as_ref();
        self.candidates = list
            .map_or(&[][..], |l| &l.items)
            .iter()
            .map(|(key, text)| KizukiCandidate {
                text: text.into(),
                key: *key as u32,
            })
            .collect();
        self.raw = KizukiOutput {
            consumed: output.consumed,
            needs_text: output.needs_text,
            replaces: (&output.replaces).into(),
            mode: match output.mode {
                Mode::Direct => KIZUKI_MODE_DIRECT,
                Mode::Kana => KIZUKI_MODE_KANA,
            },
            commit: (&output.commit).into(),
            preedit: self.preedit.as_ptr(),
            preedit_len: self.preedit.len(),
            candidates: self.candidates.as_ptr(),
            candidates_len: self.candidates.len(),
            candidate_selected: list.map_or(0, |l| l.selected),
            candidate_position: list.map_or(0, |l| l.position),
            candidate_total: list.map_or(0, |l| l.total),
            error: output.error.as_ref().map_or(EMPTY, Into::into),
        };
        &self.raw
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_dictionary_load(
    path: *const c_char,
    error: *mut c_char,
    error_size: usize,
) -> *mut KizukiDictionary {
    let result = unsafe { CStr::from_ptr(path) }
        .to_str()
        .map_err(|e| e.to_string())
        .and_then(|p| Dictionary::load(Path::new(p)).map_err(|e| e.to_string()));
    match result {
        Ok(dict) => {
            let user = UserDictionary::in_memory(Arc::new(dict));
            Box::into_raw(Box::new(KizukiDictionary {
                user: Arc::new(user),
                history: Arc::new(History::in_memory()),
                log: None,
            }))
        }
        Err(message) => {
            if !error.is_null() && error_size > 0 {
                let len = message.floor_char_boundary(error_size - 1);
                unsafe {
                    ptr::copy_nonoverlapping(message.as_ptr(), error.cast(), len);
                    error.add(len).write(0);
                }
            }
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_dictionary_free(dictionary: *mut KizukiDictionary) {
    if !dictionary.is_null() {
        drop(unsafe { Box::from_raw(dictionary) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_dictionary_set_user_path(
    dictionary: *mut KizukiDictionary,
    path: *const c_char,
) -> bool {
    let dictionary = unsafe { &mut *dictionary };
    let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() else {
        return false;
    };
    let dict = dictionary.user.dictionary().clone();
    dictionary.user = Arc::new(UserDictionary::at(dict, Path::new(path)));
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_dictionary_set_history_path(
    dictionary: *mut KizukiDictionary,
    path: *const c_char,
) -> bool {
    let dictionary = unsafe { &mut *dictionary };
    let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() else {
        return false;
    };
    dictionary.history = Arc::new(History::at(Path::new(path)));
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_dictionary_set_log_path(
    dictionary: *mut KizukiDictionary,
    path: *const c_char,
) -> bool {
    let dictionary = unsafe { &mut *dictionary };
    let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() else {
        return false;
    };
    dictionary.log = Some(Arc::new(ConversionLog::at(Path::new(path))));
    true
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_dictionary_set_logging(
    dictionary: *mut KizukiDictionary,
    enabled: bool,
) {
    if let Some(log) = &unsafe { &*dictionary }.log {
        log.set_enabled(enabled);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_engine_new(
    dictionary: *const KizukiDictionary,
) -> *mut KizukiEngine {
    let dictionary = unsafe { &*dictionary };
    let (user, history) = (dictionary.user.clone(), dictionary.history.clone());
    let mut engine = Engine::with_user_data(user, history, Config::default());
    if let Some(log) = &dictionary.log {
        engine.set_log(log.clone());
    }
    let output = engine.commit();
    let mut engine = Box::new(KizukiEngine {
        engine,
        output: output.clone(),
        preedit: Vec::new(),
        candidates: Vec::new(),
        raw: KizukiOutput {
            consumed: false,
            needs_text: false,
            replaces: EMPTY,
            mode: KIZUKI_MODE_DIRECT,
            commit: EMPTY,
            preedit: ptr::null(),
            preedit_len: 0,
            candidates: ptr::null(),
            candidates_len: 0,
            candidate_selected: 0,
            candidate_position: 0,
            candidate_total: 0,
            error: EMPTY,
        },
    });
    engine.publish(output);
    Box::into_raw(engine)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_engine_free(engine: *mut KizukiEngine) {
    if !engine.is_null() {
        drop(unsafe { Box::from_raw(engine) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_engine_handle(
    engine: *mut KizukiEngine,
    event: KizukiKeyEvent,
) -> *const KizukiOutput {
    let engine = unsafe { &mut *engine };
    let output = engine.engine.handle(event.into());
    engine.publish(output)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_engine_supply_text(
    engine: *mut KizukiEngine,
    selected: KizukiStr,
    before: KizukiStr,
) -> *const KizukiOutput {
    let engine = unsafe { &mut *engine };
    let (selected, before) = unsafe { (selected.as_str(), before.as_str()) };
    let output = engine.engine.supply_text(selected, before);
    engine.publish(output)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_engine_commit(engine: *mut KizukiEngine) -> *const KizukiOutput {
    let engine = unsafe { &mut *engine };
    let output = engine.engine.commit();
    engine.publish(output)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_engine_forget_context(engine: *mut KizukiEngine) {
    unsafe { &mut *engine }.engine.forget_context();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn kizuki_engine_set_mode(
    engine: *mut KizukiEngine,
    mode: u32,
) -> *const KizukiOutput {
    let engine = unsafe { &mut *engine };
    let mode = match mode {
        KIZUKI_MODE_DIRECT => Mode::Direct,
        _ => Mode::Kana,
    };
    let output = engine.engine.set_mode(mode);
    engine.publish(output)
}
