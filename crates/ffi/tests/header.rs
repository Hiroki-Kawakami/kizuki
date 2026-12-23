/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

//! Compiles `kizuki.h` with `cc` and checks that its layouts and constants match the Rust side.

use std::fmt::Write;
use std::mem::{offset_of, size_of};
use std::path::Path;
use std::process::Command;

use kizuki_ffi::*;

macro_rules! structs {
    ($($name:ident { $($field:ident),* $(,)? })*) => {
        vec![$(
            (format!("sizeof({})", stringify!($name)), size_of::<$name>()),
            $((
                format!("offsetof({}, {})", stringify!($name), stringify!($field)),
                offset_of!($name, $field),
            ),)*
        )*]
    };
}

macro_rules! constants {
    ($($name:ident),* $(,)?) => {
        vec![$((stringify!($name).to_owned(), $name as usize)),*]
    };
}

#[test]
fn header_matches_rust() {
    let mut expected = structs! {
        KizukiStr { ptr, len }
        KizukiKeyEvent { key, character, modifiers, time_ms }
        KizukiSegment { text, kind }
        KizukiCandidate { text, key }
        KizukiOutput {
            consumed, needs_text, mode, replaces, commit, preedit, preedit_len, candidates,
            candidates_len, candidate_selected, candidate_position, candidate_total, error,
        }
    };
    expected.extend(constants![
        KIZUKI_KEY_OTHER,
        KIZUKI_KEY_CHAR,
        KIZUKI_KEY_SPACE,
        KIZUKI_KEY_ENTER,
        KIZUKI_KEY_BACKSPACE,
        KIZUKI_KEY_ESCAPE,
        KIZUKI_KEY_UP,
        KIZUKI_KEY_DOWN,
        KIZUKI_KEY_LEFT,
        KIZUKI_KEY_RIGHT,
        KIZUKI_KEY_KANA,
        KIZUKI_KEY_EISU,
        KIZUKI_KEY_TAB,
        KIZUKI_MODIFIER_CTRL,
        KIZUKI_MODIFIER_ALT,
        KIZUKI_MODIFIER_META,
        KIZUKI_MODE_DIRECT,
        KIZUKI_MODE_KANA,
        KIZUKI_SEGMENT_CONVERTED,
        KIZUKI_SEGMENT_COMPOSING,
        KIZUKI_SEGMENT_ROMAJI,
        KIZUKI_SEGMENT_LABEL,
    ]);

    let mut source = String::from("#include \"kizuki.h\"\n");
    for (expr, value) in &expected {
        writeln!(source, "_Static_assert({expr} == {value}, \"{expr}\");").unwrap();
    }
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("header.c");
    std::fs::write(&file, source).unwrap();

    let output = Command::new("cc")
        .args(["-std=c11", "-fsyntax-only", "-I"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/include"))
        .arg(&file)
        .output()
        .expect("cc is required");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
