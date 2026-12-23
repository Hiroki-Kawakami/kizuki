/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::ffi::{CStr, CString};
use std::path::Path;
use std::ptr;
use std::sync::LazyLock;

use kizuki_dict::{Dictionary, MozcSources};
use kizuki_ffi::*;

fn dictionary_file() -> &'static CStr {
    static FILE: LazyLock<CString> = LazyLock::new(write_dictionary);
    &FILE
}

fn write_dictionary() -> CString {
    let src = MozcSources {
        id_def: "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n".into(),
        connection: "2\n0\n0\n0\n0\n".into(),
        segmenter: "* * true\n".into(),
        dictionaries: vec!["かき\t1\t1\t300\t牡蠣\nかき\t1\t1\t500\t柿\n".into()],
        ..Default::default()
    };
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("engine.dict");
    Dictionary::from_mozc(&src).unwrap().save(&path).unwrap();
    CString::new(path.to_str().unwrap()).unwrap()
}

unsafe fn text(s: KizukiStr) -> String {
    let bytes = unsafe { std::slice::from_raw_parts(s.ptr, s.len) };
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn event(key: u32, character: char) -> KizukiKeyEvent {
    KizukiKeyEvent {
        key,
        character: character as u32,
        modifiers: 0,
        time_ms: 0,
    }
}

#[test]
fn converts_again_through_the_c_abi() {
    unsafe {
        let dict = kizuki_dictionary_load(dictionary_file().as_ptr(), ptr::null_mut(), 0);
        let engine = kizuki_engine_new(dict);
        kizuki_dictionary_free(dict);
        for c in "Kaki".chars() {
            kizuki_engine_handle(engine, event(KIZUKI_KEY_CHAR, c));
        }
        kizuki_engine_handle(engine, event(KIZUKI_KEY_SPACE, '\0'));
        kizuki_engine_handle(engine, event(KIZUKI_KEY_ENTER, '\0'));
        let mut needs_text = false;
        for time_ms in [1000, 1200] {
            let kana = KizukiKeyEvent {
                time_ms,
                ..event(KIZUKI_KEY_KANA, '\0')
            };
            needs_text = (*kizuki_engine_handle(engine, kana)).needs_text;
        }
        assert!(needs_text);
        let nothing = KizukiStr {
            ptr: ptr::null(),
            len: 0,
        };
        let before = "生牡蠣";
        let before = KizukiStr {
            ptr: before.as_ptr(),
            len: before.len(),
        };
        let out = &*kizuki_engine_supply_text(engine, nothing, before);
        assert_eq!(text(out.replaces), "牡蠣");
        let preedit = std::slice::from_raw_parts(out.preedit, out.preedit_len);
        assert_eq!(text(preedit[0].text), "▼牡蠣");
        kizuki_engine_free(engine);
    }
}

#[test]
fn converts_through_the_c_abi() {
    unsafe {
        let dict = kizuki_dictionary_load(dictionary_file().as_ptr(), ptr::null_mut(), 0);
        assert!(!dict.is_null());
        let engine = kizuki_engine_new(dict);
        kizuki_dictionary_free(dict);

        for c in "Kaki".chars() {
            kizuki_engine_handle(engine, event(KIZUKI_KEY_CHAR, c));
        }
        kizuki_engine_handle(engine, event(KIZUKI_KEY_SPACE, '\0'));
        let out = &*kizuki_engine_handle(engine, event(KIZUKI_KEY_SPACE, '\0'));
        assert!(out.consumed);
        assert_eq!(out.mode, KIZUKI_MODE_KANA);
        let preedit = std::slice::from_raw_parts(out.preedit, out.preedit_len);
        assert_eq!(preedit.len(), 1);
        assert_eq!(text(preedit[0].text), "▼柿");
        assert_eq!(preedit[0].kind, KIZUKI_SEGMENT_CONVERTED);
        let candidates = std::slice::from_raw_parts(out.candidates, out.candidates_len);
        assert_eq!(text(candidates[0].text), "牡蠣");
        assert_eq!(candidates[1].key, '2' as u32);
        assert_eq!(out.candidate_selected, 1);
        assert_eq!(out.candidate_total, candidates.len());

        let out = &*kizuki_engine_commit(engine);
        assert_eq!(text(out.commit), "柿");
        assert_eq!((out.preedit_len, out.candidates_len), (0, 0));

        let out = &*kizuki_engine_set_mode(engine, KIZUKI_MODE_DIRECT);
        assert_eq!(out.mode, KIZUKI_MODE_DIRECT);
        let out = &*kizuki_engine_handle(engine, event(KIZUKI_KEY_CHAR, 'a'));
        assert!(!out.consumed);
        kizuki_engine_free(engine);
    }
}

#[test]
fn registered_words_are_kept_in_the_user_file() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("user-dictionary.tsv");
    let _ = std::fs::remove_file(&path);
    let user_path = CString::new(path.to_str().unwrap()).unwrap();
    unsafe {
        let dict = kizuki_dictionary_load(dictionary_file().as_ptr(), ptr::null_mut(), 0);
        assert!(kizuki_dictionary_set_user_path(dict, user_path.as_ptr()));
        let engine = kizuki_engine_new(dict);
        kizuki_dictionary_free(dict);
        kizuki_engine_handle(engine, event(KIZUKI_KEY_CHAR, 'U'));
        kizuki_engine_handle(engine, event(KIZUKI_KEY_SPACE, '\0'));
        kizuki_engine_handle(engine, event(KIZUKI_KEY_TAB, '\0'));
        let out = &*kizuki_engine_handle(engine, event(KIZUKI_KEY_CHAR, 'a'));
        let preedit = std::slice::from_raw_parts(out.preedit, out.preedit_len);
        assert_eq!(text(preedit[0].text), "[登録:う]");
        assert_eq!(preedit[0].kind, KIZUKI_SEGMENT_LABEL);
        let out = &*kizuki_engine_handle(engine, event(KIZUKI_KEY_ENTER, '\0'));
        assert_eq!(text(out.commit), "あ");
        assert_eq!(out.error.len, 0);
        kizuki_engine_free(engine);
    }
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.ends_with("\nう\tあ\t名詞\n"), "{saved}");
}

#[test]
fn uses_are_saved_and_read_back() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("history.tsv");
    let _ = std::fs::remove_file(&path);
    let history_path = CString::new(path.to_str().unwrap()).unwrap();
    let new_engine = || unsafe {
        let dict = kizuki_dictionary_load(dictionary_file().as_ptr(), ptr::null_mut(), 0);
        assert!(kizuki_dictionary_set_history_path(
            dict,
            history_path.as_ptr()
        ));
        let engine = kizuki_engine_new(dict);
        kizuki_dictionary_free(dict);
        engine
    };
    let start = |engine| unsafe {
        for c in "Kaki".chars() {
            kizuki_engine_handle(engine, event(KIZUKI_KEY_CHAR, c));
        }
        let out = &*kizuki_engine_handle(engine, event(KIZUKI_KEY_SPACE, '\0'));
        text((*out.preedit).text)
    };
    unsafe {
        let engine = new_engine();
        for _ in 0..2 {
            assert_eq!(start(engine), "▼牡蠣");
            kizuki_engine_handle(engine, event(KIZUKI_KEY_SPACE, '\0'));
            kizuki_engine_handle(engine, event(KIZUKI_KEY_ENTER, '\0'));
            kizuki_engine_forget_context(engine);
        }
        kizuki_engine_free(engine);
        for _ in 0..100 {
            if path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let engine = new_engine();
        assert_eq!(start(engine), "▼柿");
        kizuki_engine_free(engine);
    }
}

#[test]
fn logging_can_be_switched_for_existing_engines() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("log");
    let _ = std::fs::remove_dir_all(&dir);
    let path = CString::new(dir.to_str().unwrap()).unwrap();
    unsafe {
        let dict = kizuki_dictionary_load(dictionary_file().as_ptr(), ptr::null_mut(), 0);
        kizuki_dictionary_set_logging(dict, true);
        assert!(kizuki_dictionary_set_log_path(dict, path.as_ptr()));
        let engine = kizuki_engine_new(dict);
        for (enabled, kana) in [(false, 'a'), (true, 'i'), (false, 'u')] {
            kizuki_dictionary_set_logging(dict, enabled);
            kizuki_engine_handle(engine, event(KIZUKI_KEY_CHAR, kana));
            kizuki_engine_handle(engine, event(KIZUKI_KEY_ENTER, '\0'));
        }
        kizuki_engine_free(engine);
        kizuki_dictionary_free(dict);
    }
    let mut text = String::new();
    for _ in 0..100 {
        if let Some(file) = std::fs::read_dir(&dir).ok().and_then(|mut d| d.next()) {
            text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        }
        if !text.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.contains("\"text\":\"い\""), "{text}");
}

#[test]
fn load_failure_reports_a_truncated_message() {
    let mut error = [1; 8];
    unsafe {
        let dict =
            kizuki_dictionary_load(c"/nonexistent".as_ptr(), error.as_mut_ptr(), error.len());
        assert!(dict.is_null());
        assert_eq!(CStr::from_ptr(error.as_ptr()).to_bytes().len(), 7);
    }
}
