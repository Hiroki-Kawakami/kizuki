/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::path::PathBuf;
use std::sync::Arc;

use kizuki_core::{Config, Context, Converter, Dictionary, Engine, Key, Start};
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
    conv.convert(&reading, &hints, Start::Marked, &Context::default())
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
    history(&conv);
    symbols(&conv);
    single_words_come_before_compounds(&conv);
    compound_verbs_are_one_phrase(&conv);
    whole_readings_are_not_hidden_by_a_split(&conv);
    okurigana_comes_first_only_when_marked(&conv);
    readings_of_written_text(&conv);
    kana_comes_after_words_in_kanji(&conv);
}

fn compound_verbs_are_one_phrase(conv: &Converter) {
    for (reading, surface) in [
        ("たべはじめる", "食べ始める"),
        ("つかいつづけている", "使い続けている"),
        ("よみおわったら", "読み終わったら"),
        ("べんきょうしはじめる", "勉強し始める"),
        ("かんがえなおす", "考え直す"),
        ("とりだす", "取り出す"),
        ("たべすぎる", "食べすぎる"),
    ] {
        let len = reading.chars().count();
        assert_eq!(convert(conv, reading)[0], (surface.into(), len));
    }
    for (reading, surface) in [
        ("しごとをはじめる", "仕事を"),
        ("ともだちにあう", "友達に"),
        ("たべてもらう", "食べて"),
    ] {
        assert_eq!(convert(conv, reading)[0].0, surface);
    }
}

fn whole_readings_are_not_hidden_by_a_split(conv: &Converter) {
    for (reading, surface) in [
        ("はいち", "配置"),
        ("はいちは", "配置は"),
        ("はいちはどこ", "配置は"),
        ("におい", "臭"),
        ("だそう", "出そう"),
        ("おなじもの", "同じもの"),
        ("ごとき", "如き"),
        ("まで", "迄"),
        ("なれろ", "慣れろ"),
        ("ながかろ", "長かろ"),
    ] {
        assert_eq!(convert(conv, reading)[0].0, surface);
    }
    assert!(convert(conv, "はいち").contains(&("は".into(), 1)));
    assert!(convert(conv, "すこしちがう").iter().any(|c| c.1 == 6));
}

fn okurigana_comes_first_only_when_marked(conv: &Converter) {
    for (reading, surface) in [
        ("かんじ", "漢字"),
        ("かん*じ", "感じ"),
        ("かんじを", "漢字を"),
        ("きく", "菊"),
        ("き*く", "聞く"),
        ("きた", "北"),
        ("き*た", "来た"),
        ("たべる", "食べる"),
        ("おこなう", "行う"),
        ("とりのぞく", "取り除く"),
        ("つきあい", "付き合い"),
        ("ききました", "聞きました"),
    ] {
        assert_eq!(convert(conv, reading)[0].0, surface, "{reading}");
    }
    let c = convert(conv, "かんじ");
    assert!(c.iter().any(|c| c.0 == "感じ"), "{c:?}");
    let reading: Vec<char> = "かんじ".chars().collect();
    for start in [Start::Unmarked, Start::Rest] {
        let c = conv.convert(&reading, &[], start, &Context::default());
        assert_eq!(c[0].surface, "感じ", "{start:?}");
    }
}

fn readings_of_written_text(conv: &Converter) {
    for (text, reading) in [
        ("今日は雨が降った", "きょうはあめがふった"),
        ("自然言語処理", "しぜんげんごしょり"),
        ("送らない", "おくらない"),
        ("カタカナで書く", "かたかなでかく"),
    ] {
        let found = conv.reading_of(text).map(String::from_iter);
        assert_eq!(found.as_deref(), Some(reading), "{text}");
    }
    assert_eq!(conv.reading_of("a\nb"), None);
}

fn kana_comes_after_words_in_kanji(conv: &Converter) {
    for (reading, first, second) in [
        ("さいど", "再度", "サイド"),
        ("いぬ", "犬", "イヌ"),
        ("にほんは", "日本は", "にほんは"),
        ("ありがとう", "有り難う", "ありがとう"),
        ("てすと", "テスト", "テスと"),
        ("ばなな", "バナナ", "バナな"),
    ] {
        let c = convert(conv, reading);
        let position = |s: &str| c.iter().position(|(c, _)| c == s).unwrap();
        assert!(position(first) < position(second), "{reading}: {c:?}");
    }
    let reading: Vec<char> = "さいど".chars().collect();
    let rest = conv.convert(&reading, &[], Start::Rest, &Context::default());
    assert_eq!(rest[0].surface, "サイド");
}

fn single_words_come_before_compounds(conv: &Converter) {
    for (reading, word, compound) in [
        ("にじ", "虹", "2時"),
        ("ごじ", "誤字", "5時"),
        ("さんじ", "惨事", "3時"),
        ("さんかいは", "山塊は", "3回は"),
    ] {
        let c = convert(conv, reading);
        let position = |s: &str| c.iter().position(|(c, _)| c == s);
        assert!(
            position(word).is_some() && position(word) < position(compound),
            "{reading}: {c:?}"
        );
    }

    let dict = conv.user_dictionary().dictionary().clone();
    let conv = Converter::new(dict);
    let two = convert(&conv, "に");
    let reading: Vec<char> = "にじ".chars().collect();
    let context = Context::default();
    let mut uses = 0;
    loop {
        let c = conv.convert(&reading, &[], Start::Marked, &context);
        if c[0].surface == "2時" {
            break;
        }
        let compound = c.iter().position(|c| c.surface == "2時").unwrap();
        conv.learn(&c, compound, &context);
        uses += 1;
        assert!(uses < 10);
    }
    assert_eq!(convert(&conv, "にほん")[0].0, "日本");
    assert_eq!(convert(&conv, "に"), two);
}

fn symbols(conv: &Converter) {
    for (reading, first, symbol) in [
        ("ほし", "星", "☆"),
        ("ほし", "星", "⭐️"),
        ("やじるし", "矢印", "→"),
        ("かっこ", "括弧", "「」"),
        ("はーと", "ハート", "❤️"),
    ] {
        let c = convert(conv, reading);
        assert_eq!(c[0].0, first);
        assert!(c.iter().any(|(s, _)| s == symbol), "{reading}: {c:?}");
    }
    let c = conv.convert_ascii("heart", &Context::default());
    assert!(c.iter().any(|c| c.surface == "❤️"), "{c:?}");
    let found = conv.dictionary().search_symbols(&["hart"]);
    assert!(found.iter().any(|s| s.surface == "📊"), "{found:?}");
}

fn history(conv: &Converter) {
    let mut engine = Engine::new(
        conv.user_dictionary().dictionary().clone(),
        Config::default(),
    );
    let mut typ = |keys: &str| {
        let mut out = None;
        for c in keys.chars() {
            let key = match c {
                ' ' => Key::Space,
                '\n' => Key::Enter,
                '<' => Key::Left,
                _ => Key::Char(c),
            };
            out = Some(engine.handle(key.into()));
        }
        out.unwrap()
    };
    let mut choose = |keys: &str, expected: &str| {
        let mut out = typ(keys);
        for _ in 0..20 {
            if out.preedit[0].text == format!("▼{expected}") {
                typ("\n<");
                return;
            }
            out = typ(" ");
        }
        panic!("{keys}: no {expected}");
    };
    choose("Ame \ngaHuTta", "降った");
    choose("Ame \ngaHuTta", "降った");
    assert_eq!(typ("Ame \ngaHuTta").preedit[0].text, "▼降った");
    typ("\n<");
    // Another form of the same word.
    assert_eq!(typ("Ame \ngaHuRu").preedit[0].text, "▼降る");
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
