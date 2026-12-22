/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::path::PathBuf;
use std::sync::Arc;

use kizuki_core::{Converter, Dictionary};
use kizuki_dict::{MozcSources, UserWord, WordClass};

fn converter() -> Option<Converter> {
    let Some(dir) = std::env::var_os("KIZUKI_MOZC_DIR") else {
        eprintln!("KIZUKI_MOZC_DIR is not set; skipping");
        return None;
    };
    let src = MozcSources::read_dir(&PathBuf::from(dir)).unwrap();
    Some(Converter::new(Arc::new(
        Dictionary::from_mozc(&src).unwrap(),
    )))
}

fn convert(conv: &Converter, input: &str) -> Vec<(String, usize)> {
    let mut reading = Vec::new();
    let mut hints = Vec::new();
    for c in input.chars() {
        if c == '*' {
            hints.push(reading.len());
        } else {
            reading.push(c);
        }
    }
    conv.convert(&reading, &hints)
        .into_iter()
        .map(|c| (c.surface, c.len))
        .collect()
}

#[test]
fn mozc_dictionary() {
    let Some(conv) = converter() else { return };
    dictionary_words(&conv);
    okurigana_hints(&conv);
    user_words(&conv);
}

fn user_words(conv: &Converter) {
    let add = |reading: &str, surface: &str, class| {
        let word = UserWord {
            reading: reading.into(),
            surface: surface.into(),
            class,
        };
        conv.user_dictionary().add(word).unwrap();
    };
    add("ぐぐる", "ググる", WordClass::GodanRa);
    add("ぴよむ", "ピヨむ", WordClass::GodanMa);
    add("ぴよす", "ピヨす", WordClass::GodanSa);
    add("ぴよく", "ピヨく", WordClass::GodanKa);
    add("ぴよう", "ピヨう", WordClass::GodanWa);
    add("ぴよつ", "ピヨつ", WordClass::GodanTa);
    add("ぴよぐ", "ピヨぐ", WordClass::GodanGa);
    add("ばずれる", "バズれる", WordClass::Ichidan);
    add("えもい", "エモい", WordClass::Adjective);
    add("きづき", "気付", WordClass::Noun);
    add("おくる", "奥る", WordClass::GodanRa);
    add("おくる", "億る", WordClass::GodanRa);

    for (reading, expected) in [
        ("ぐぐる", "ググる"),
        ("ぐぐった", "ググった"),
        ("ぐぐって", "ググって"),
        ("ぐぐらない", "ググらない"),
        ("ぐぐります", "ググります"),
        ("ぐぐれば", "ググれば"),
        ("ぐぐろう", "ググろう"),
        ("ぐぐ*る", "ググる"),
        ("ぐぐ*った", "ググった"),
        ("おくった", "億った"),
        ("おく*った", "億った"),
        ("おくらない", "億らない"),
        ("き*づき", "気付"),
        ("ぴよんだ", "ピヨんだ"),
        ("ぴよした", "ピヨした"),
        ("ぴよいた", "ピヨいた"),
        ("ぴよわない", "ピヨわない"),
        ("ぴよたない", "ピヨたない"),
        ("ぴよがない", "ピヨがない"),
        ("ばずれた", "バズれた"),
        ("ばずれない", "バズれない"),
        ("えもかった", "エモかった"),
        ("えもくない", "エモくない"),
        ("きづき", "気付"),
        ("きづきの", "気付の"),
        ("きづきする", "気付する"),
    ] {
        let c = convert(conv, reading);
        let len = reading.chars().filter(|&c| c != '*').count();
        assert_eq!(
            c[0],
            (expected.to_owned(), len),
            "{reading}: {:?}",
            &c[..c.len().min(5)]
        );
    }
    // Other words sharing the start of the reading are not taken over.
    assert_eq!(convert(conv, "きづきました")[0].0, "気づきました");
}

fn okurigana_hints(conv: &Converter) {
    for (reading, expected) in [
        ("おくら*ない", "送らない"),
        ("おく*らない", "送らない"),
        ("おく*ら", "送ら"),
        ("たべられ*ない", "食べられない"),
        ("た*べられない", "食べられない"),
        ("おこな*う", "行う"),
        ("にほんご*が", "日本語が"),
        ("うつく*しい", "美しい"),
        ("よ*んで", "読んで"),
    ] {
        let c = convert(conv, reading);
        assert_eq!(c[0].0, expected, "{reading}: {:?}", &c[..c.len().min(8)]);
    }
    for (reading, kana, kanji) in [
        ("と*りだす", "取りだす", "取り出す"),
        ("はな*しあう", "話しあう", "話し合う"),
    ] {
        let c = convert(conv, reading);
        let position = |s: &str| c.iter().position(|(c, _)| c == s);
        assert!(
            position(kana).is_some() && position(kana) < position(kanji),
            "{reading}: {c:?}"
        );
    }
    assert_eq!(convert(conv, "はな*しあ*う")[0].0, "話し合う");
}

fn dictionary_words(conv: &Converter) {
    let c = convert(conv, "あって");
    let top: Vec<&str> = c.iter().take(6).map(|(s, _)| s.as_str()).collect();
    assert!(
        top.contains(&"合って") && top.contains(&"会って"),
        "{top:?}"
    );
    assert!(c.iter().all(|(s, _)| s != "当って"));

    let c = convert(conv, "あ*って");
    assert!(c.iter().all(|(s, len)| s != "あって" && *len == 3));

    assert_eq!(convert(conv, "か*く")[0].0, "書く");
    assert_eq!(convert(conv, "よういする")[0].0, "用意する");
    assert_eq!(
        convert(conv, "きょうはいいてんきです")[0],
        ("今日は".into(), 4)
    );

    let c = convert(conv, "しぜんげんごしょりそうち");
    assert_eq!(c[0], ("自然言語処理装置".into(), 12));
    assert_eq!(c[1], ("自然言語処理".into(), 9));
}
