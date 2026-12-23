/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::sync::Arc;

use kizuki_dict::{Dictionary, HistoryWord, MozcSources};

use crate::*;

const POS: &[&str] = &[
    "BOS/EOS,*,*,*,*,*,*",
    "名詞,一般,*,*,*,*,*",
    "名詞,サ変接続,*,*,*,*,*",
    "名詞,副詞可能,*,*,*,*,*",
    "動詞,自立,*,*,五段・ワ行促音便,連用タ接続,*",
    "動詞,自立,*,*,サ変・スル,基本形,する",
    "助詞,接続助詞,*,*,*,*,て",
    "助詞,係助詞,*,*,*,*,は",
    "形容詞,自立,*,*,形容詞・イイ,基本形,*",
    "助動詞,*,*,*,特殊・デス,基本形,です",
    "感動詞,*,*,*,*,*,*",
    "名詞,接尾,一般,*,*,*,*",
    "動詞,自立,*,*,五段動詞,基本形,*",
    "動詞,自立,*,*,五段動詞,連用タ接続,*",
    "助動詞,*,*,*,特殊・タ,基本形,た",
];

const SEGMENTER: &str = "\
* ^(助詞|助動詞) false
^名詞,(一般|サ変接続|形容動詞語幹|副詞可能) ^動詞,自立,*,*,サ変・スル,* false
* ^名詞,接尾 false
* ^形容詞,自立 true
* ^動詞,自立 true
* ^名詞 true
* * true
";

const WORDS: &str = "\
あっ\t4\t4\t2278\t会っ
あっ\t4\t4\t1781\t合っ
あっ\t10\t10\t3000\tあっ
て\t6\t6\t0\tて
て\t1\t1\t5000\t手
あ\t1\t1\t8000\t亜
きょう\t3\t3\t1500\t今日
きょう\t1\t1\t3000\t京
は\t7\t7\t0\tは
は\t1\t1\t6000\t葉
いい\t8\t8\t1000\tいい
いい\t8\t8\t1500\t良い
てんき\t1\t1\t2000\t天気
です\t9\t9\t0\tです
しぜん\t1\t1\t2000\t自然
しぜん\t1\t1\t6000\t至善
げんご\t1\t1\t2000\t言語
げんご\t1\t1\t5000\t原語
ようい\t2\t2\t2000\t用意
ようい\t1\t1\t2500\t容易
する\t5\t5\t500\tする
さん\t11\t11\t1000\tさん
た\t14\t14\t0\tた
き\t1\t1\t3000\t気
づけ\t1\t1\t3000\t付
おく\t1\t1\t3000\t奥
おくる\t12\t12\t3000\t贈る
はき\t1\t1\t8000\t破棄
いいき\t1\t1\t7000\t良い気
";

const SYMBOLS: &str = "\
POS\tCHAR\tReading\tdescription\tadditional
記号\t☀\tてんき はれ\t太陽
記号\t☂\tてんき かさ\t傘
記号\t♨\tおんせん\t温泉
";

const ANNOTATIONS: &str = "\
<annotation cp=\"☀\">sun | weather</annotation>
<annotation cp=\"☂\">umbrella | weather</annotation>
";

fn dict() -> Arc<Dictionary> {
    let id_def: String = POS
        .iter()
        .enumerate()
        .map(|(i, p)| format!("{i} {p}\n"))
        .collect();
    let n = POS.len();
    let connection = format!("{n}\n{}", "100\n".repeat(n * n));
    let src = MozcSources {
        id_def,
        connection,
        segmenter: SEGMENTER.into(),
        dictionaries: vec![WORDS.into()],
        symbols: SYMBOLS.into(),
        annotations: vec![ANNOTATIONS.into()],
        ..Default::default()
    };
    Arc::new(Dictionary::from_mozc(&src).unwrap())
}

fn convert(reading: &str, hints: &[usize]) -> Vec<(String, usize)> {
    let chars: Vec<char> = reading.chars().collect();
    Converter::new(dict())
        .convert(&chars, hints, Start::Marked, &Context::default())
        .into_iter()
        .map(|c| (c.surface, c.len))
        .collect()
}

fn surfaces(cands: &[(String, usize)]) -> Vec<&str> {
    cands.iter().map(|(s, _)| s.as_str()).collect()
}

#[test]
fn okurigana_is_inferred_from_inflected_entries() {
    let c = convert("あって", &[]);
    assert_eq!(c[..2], [("合って".into(), 3), ("会って".into(), 3)]);
}

#[test]
fn a_reading_that_can_be_split_is_also_offered_whole() {
    let c = convert("いいき", &[]);
    assert_eq!(c[0], ("いい".into(), 2));
    assert_eq!(c[1], ("良い".into(), 2));
    assert_eq!(c[2], ("良い気".into(), 3));
}

#[test]
fn okurigana_settles_where_the_phrase_ends() {
    let c = convert("あって", &[1]);
    assert!(c.iter().all(|(_, len)| *len == 3), "{c:?}");
}

#[test]
fn particles_come_first_only_where_no_word_was_marked() {
    let reading: Vec<char> = "はき".chars().collect();
    let converter = Converter::new(dict());
    for (start, first) in [
        (Start::Marked, "破棄"),
        (Start::Unmarked, "は"),
        (Start::Rest, "は"),
    ] {
        let c = converter.convert(&reading, &[], start, &Context::default());
        assert_eq!(c[0].surface, first, "{start:?}");
    }
}

#[test]
fn a_longer_word_overtakes_a_shorter_one_by_use() {
    let mut s = Session::new();
    for _ in 0..2 {
        s.typ("Iiki ");
        assert_eq!(s.preedit(), "▼いい▽き");
        s.typ("  \n");
        assert_eq!(s.take(), "良い気");
    }
    s.typ("Iiki ");
    assert_eq!(s.preedit(), "▼良い気");
}

#[test]
fn okurigana_hint_keeps_words_whose_kanji_end_there() {
    let c = convert("あって", &[1]);
    assert_eq!(surfaces(&c)[..2], ["合って", "会って"]);
    assert!(!surfaces(&c).contains(&"あって"));
}

#[test]
fn only_the_first_phrase_is_converted() {
    let c = convert("きょうはいいてんきです", &[]);
    assert_eq!(c[0], ("今日は".into(), 4));
    assert!(c.iter().all(|(_, len)| *len == 4));
    assert!(surfaces(&c).contains(&"京は"));
}

#[test]
fn suru_verbs_stay_in_one_phrase() {
    let c = convert("よういする", &[]);
    assert_eq!(c[0], ("用意する".into(), 5));
    assert!(surfaces(&c).contains(&"容易する"));
}

#[test]
fn noun_run_is_one_candidate_followed_by_the_leading_noun() {
    let c = convert("しぜんげんご", &[]);
    assert_eq!(c[0], ("自然言語".into(), 6));
    assert_eq!(c[1], ("自然".into(), 3));
    assert_eq!(c[2], ("至善".into(), 3));
    assert!(!surfaces(&c).contains(&"自然原語"));
}

#[test]
fn suffix_is_not_a_noun_junction() {
    let c = convert("しぜんさん", &[]);
    assert_eq!(c[0], ("自然さん".into(), 5));
    assert!(c.iter().all(|(_, len)| *len == 5));
}

#[test]
fn unknown_reading_falls_back_to_kana() {
    assert_eq!(convert("ぬ", &[]), [("ぬ".to_string(), 1)]);
}

struct Session {
    engine: Engine,
    committed: String,
    last: Option<Output>,
}

impl Session {
    fn new() -> Session {
        Session {
            engine: Engine::new(dict(), Config::default()),
            committed: String::new(),
            last: None,
        }
    }

    fn with_user_dictionary(user: Arc<UserDictionary>) -> Session {
        let history = Arc::new(History::in_memory());
        Session {
            engine: Engine::with_user_data(user, history, Config::default()),
            ..Session::new()
        }
    }

    fn key(&mut self, key: impl Into<KeyEvent>) -> &mut Self {
        let out = self.engine.handle(key.into());
        self.committed.push_str(&out.commit);
        self.last = Some(out);
        self
    }

    fn typ(&mut self, keys: &str) -> &mut Self {
        for c in keys.chars() {
            let key = match c {
                ' ' => Key::Space,
                '\n' => Key::Enter,
                _ => Key::Char(c),
            };
            self.key(key);
        }
        self
    }

    /// Presses `key` twice with the cursor after everything committed, or with `selected` at its end.
    fn press_twice(&mut self, key: Key, selected: &str) -> &mut Self {
        for time_ms in [Some(1000), Some(1300)] {
            self.key(KeyEvent {
                time_ms,
                ..key.into()
            });
        }
        if !self.last.as_ref().unwrap().needs_text {
            return self;
        }
        let before = self.committed.strip_suffix(selected).unwrap();
        let out = self.engine.supply_text(selected, before);
        let kept = self.committed.strip_suffix(&out.replaces).unwrap().len();
        self.committed.truncate(kept);
        self.committed.push_str(&out.commit);
        self.last = Some(out);
        self
    }

    fn preedit(&self) -> String {
        self.last
            .as_ref()
            .unwrap()
            .preedit
            .iter()
            .map(|s| s.text.as_str())
            .collect()
    }

    fn list(&self) -> Option<(Vec<String>, usize)> {
        let list = self.last.as_ref().unwrap().candidates.as_ref()?;
        Some((
            list.items.iter().map(|(_, s)| s.clone()).collect(),
            list.selected,
        ))
    }

    fn take(&mut self) -> String {
        std::mem::take(&mut self.committed)
    }
}

#[test]
fn kana_is_held_until_punctuation_or_enter() {
    let mut s = Session::new();
    s.typ("kyouha");
    assert_eq!((s.preedit(), s.take()), ("きょうは".into(), "".into()));
    s.typ(",");
    assert_eq!((s.preedit(), s.take()), ("".into(), "きょうは、".into()));
    s.typ("kon");
    assert_eq!(s.preedit(), "こn");
    s.typ("nnichiha\n");
    assert_eq!(s.take(), "こんにちは");
    assert!(s.last.as_ref().unwrap().consumed);
    s.typ("\n");
    assert!(!s.last.as_ref().unwrap().consumed);
}

#[test]
fn kana_is_committed_when_other_input_starts() {
    let mut s = Session::new();
    for (key, preedit) in [("A", "▽あ"), ("Q", "▽"), ("/", "▽")] {
        s.typ("kan").typ(key);
        assert_eq!((s.preedit(), s.take()), (preedit.into(), "かん".into()));
        s.key(Key::Escape);
    }
    s.typ("ka;");
    assert_eq!(s.take(), "か");
    s.key(Key::Escape).typ("ka");
    let out = s.engine.handle(ctrl('c'));
    assert_eq!((out.consumed, out.commit.as_str()), (false, "か"));
}

#[test]
fn keys_that_edit_held_kana() {
    let mut s = Session::new();
    s.typ("kakik");
    for key in [Key::Left, Key::Right, Key::Up, Key::Down, Key::Tab] {
        assert!(s.key(key).last.as_ref().unwrap().consumed);
        assert_eq!((s.preedit(), s.take()), ("かきk".into(), "".into()));
    }
    s.key(Key::Backspace).key(Key::Backspace);
    assert_eq!(s.preedit(), "か");
    s.typ(" n ");
    assert_eq!((s.preedit(), s.take()), ("か ん ".into(), "".into()));
    s.key(Key::Escape);
    assert_eq!((s.preedit(), s.take()), ("".into(), "".into()));
    assert!(!s.typ(" ").last.as_ref().unwrap().consumed);
}

#[test]
fn uppercase_starts_composition_and_marks_okurigana() {
    let mut s = Session::new();
    s.typ("Atte");
    assert_eq!(s.preedit(), "▽あって");
    s.key(Key::Escape);
    s.typ("AtT");
    assert_eq!(s.preedit(), "▽あ*っt");
    s.key(Key::Backspace).key(Key::Backspace);
    assert_eq!(s.preedit(), "▽あ*");
    s.key(Key::Escape);
    s.typ("KanJ");
    assert_eq!(s.preedit(), "▽かん*j");
    assert_eq!(s.take(), "");
}

#[test]
fn okurigana_starts_conversion() {
    let mut s = Session::new();
    s.typ("AtTe");
    assert_eq!(s.preedit(), "▼合って");
    assert_eq!(s.list(), None);
    s.typ(" ");
    assert_eq!(s.preedit(), "▼会って");
    assert_eq!(s.list().unwrap().1, 1);
    s.typ("ka\n");
    assert_eq!(s.take(), "会ってか");
}

#[test]
fn kana_after_okurigana_is_converted_together_until_a_new_word_or_punctuation() {
    let mut s = Session::new();
    s.typ("AtTa");
    assert_eq!(s.preedit(), "▼合った");
    s.typ("n");
    assert_eq!(s.preedit(), "▼合ったn");
    s.typ("u,");
    assert_eq!(s.take(), "合ったぬ、");
    assert_eq!(s.preedit(), "");
    s.typ("AtTeKi ");
    assert_eq!(s.take(), "合って");
    assert_eq!(s.preedit(), "▼気");
    s.key(Key::Escape).key(Key::Escape);
    s.typ("AtTen\n");
    assert_eq!(s.take(), "合ってん");
    assert_eq!(s.preedit(), "");
    s.typ("AtTen");
    assert_eq!(s.engine.commit().commit, "合ってん");
    s.typ("AtTeq");
    assert_eq!(s.take(), "アッテ");
}

#[test]
fn stepping_back_from_okurigana() {
    let mut s = Session::new();
    s.typ("AtTete");
    s.key(Key::Backspace);
    assert_eq!(s.preedit(), "▼合って");
    s.typ("t").key(Key::Backspace);
    assert_eq!(s.preedit(), "▼合って");
    s.key(Key::Backspace).key(Key::Backspace);
    assert_eq!(s.preedit(), "▽あ*");
    s.typ("tta");
    assert_eq!(s.preedit(), "▼合った");
    s.key(Key::Escape);
    assert_eq!(s.preedit(), "▽あ*った");
    // Escape means that conversion was not wanted.
    s.typ("te");
    assert_eq!(s.preedit(), "▽あ*ったて");
}

#[test]
fn hinted_word_is_converted_once_the_words_before_it_are_committed() {
    let mut s = Session::new();
    s.typ("KyouhaatTe");
    assert_eq!(s.preedit(), "▼今日は▽あ*って");
    s.typ("\n");
    assert_eq!(s.take(), "今日は");
    assert_eq!(s.preedit(), "▼合って");
    s.typ("ha\n");
    assert_eq!(s.take(), "合っては");

    s.typ("KyouhaatTe.");
    assert_eq!(s.take(), "今日は");
    assert_eq!(s.preedit(), "▼合って。");
    s.typ(" ka\n");
    assert_eq!(s.take(), "会って。か");
}

#[test]
fn uppercase_does_not_commit_words_before_the_one_being_typed() {
    let mut s = Session::new();
    for (start, shown, pending, converted) in [
        ("KyouhaA", "▼今日はあ", "▼今日は▽あ*t", "▼今日は▽あ*って"),
        (
            "KyouhakiA",
            "▼今日は▽き*あ",
            "▼今日は▽き*あ*t",
            "▼今日は▽き*あ*って",
        ),
    ] {
        s.typ(start);
        assert_eq!(s.preedit(), shown);
        s.typ("T");
        assert_eq!(s.preedit(), pending);
        s.typ("te");
        assert_eq!(s.preedit(), converted);
        s.key(Key::Backspace).key(Key::Backspace).typ("tte");
        assert_eq!(s.preedit(), converted);
        assert_eq!(s.take(), "");
        s.key(Key::Escape).key(Key::Escape);
    }
}

#[test]
fn letters_leave_the_rest_composing() {
    let mut s = Session::new();
    s.typ("Kyouhaiitenki desu");
    assert_eq!(s.take(), "今日は");
    assert_eq!(s.preedit(), "▽いいてんきです");
}

#[test]
fn punctuation_stays_at_the_end_of_the_rest() {
    let mut s = Session::new();
    s.typ("Kyouhaiitenkidesu .");
    assert_eq!(s.take(), "今日は");
    assert_eq!(s.preedit(), "▼いい▽てんきです。");
    s.typ("\n");
    assert_eq!(s.preedit(), "▼天気です。");
    s.typ("\n");
    assert_eq!(s.take(), "いい天気です。");
    assert_eq!(s.preedit(), "");
}

#[test]
fn left_and_right_turn_pages() {
    let config = Config {
        select_keys: vec!['1', '2'],
        ..Config::default()
    };
    let mut s = Session::new();
    s.engine = Engine::new(dict(), config);
    s.typ("Shizengengo ").key(Key::Right);
    assert_eq!(s.list(), None);
    s.typ(" ").key(Key::Right);
    assert_eq!(s.list().unwrap(), (vec!["至善".into()], 0));
    s.key(Key::Right);
    assert_eq!(s.list().unwrap(), (vec!["至善".into()], 0));
    s.key(Key::Left);
    assert_eq!(s.list().unwrap().1, 0);
    assert_eq!(s.list().unwrap().0, ["自然言語", "自然"]);
    s.key(Key::Left);
    assert_eq!(s.list().unwrap().0, ["自然言語", "自然"]);
}

impl Session {
    fn all_candidates(&mut self) -> Vec<String> {
        let mut all = vec![self.preedit()];
        loop {
            self.key(Key::Space);
            if all.last() == Some(&self.preedit()) {
                return all;
            }
            all.push(self.preedit());
        }
    }
}

#[test]
fn kana_comes_last_unless_phrases_precede_it() {
    let mut s = Session::new();
    s.typ("Ii ");
    assert_eq!(s.all_candidates(), ["▼良い", "▼いい"]);
    s.key(Key::Escape).key(Key::Escape).typ(" ");
    assert_eq!(s.preedit(), "▼良い");
    s.key(Key::Escape).typ("\n");
    assert_eq!(s.take(), "いい");
    s.typ("ii").press_twice(Key::Kana, "");
    assert_eq!(s.preedit(), "▼良い");
    s.key(Key::Escape).key(Key::Escape);

    s.typ("Kyouhaii ");
    s.typ("\n");
    assert_eq!(s.all_candidates(), ["▼いい", "▼良い"]);
    s.key(Key::Escape).key(Key::Escape).typ(" ");
    assert_eq!(s.preedit(), "▼いい");
}

#[test]
fn a_registered_kana_word_is_kept() {
    let user = Arc::new(UserDictionary::in_memory(dict()));
    let mut s = Session::with_user_dictionary(user);
    s.typ("Tenki").start_registration();
    s.typ("tenki\n");
    assert_eq!(s.take(), "てんき");
    s.typ("Tenki ");
    assert_eq!(s.preedit(), "▼てんき");
}

#[test]
fn space_converts_then_opens_list_and_advances() {
    let mut s = Session::new();
    s.typ("Atte ");
    assert_eq!(s.preedit(), "▼合って");
    assert_eq!(s.list(), None);
    s.typ(" ");
    let (items, selected) = s.list().unwrap();
    assert_eq!(items[..2], ["合って", "会って"]);
    assert_eq!(selected, 1);
    s.key(Key::Up);
    assert_eq!(s.list().unwrap().1, 0);
    s.key(Key::Down);
    s.typ("\n");
    assert_eq!(s.take(), "会って");
    assert_eq!(s.preedit(), "");
}

#[test]
fn select_key_picks_from_the_list() {
    let mut s = Session::new();
    s.typ("Atte  1");
    assert_eq!(s.take(), "合って");
}

#[test]
fn digit_before_list_commits_and_types() {
    let mut s = Session::new();
    s.typ("Atte 1\n");
    assert_eq!(s.take(), "合って1");
}

#[test]
fn typing_after_conversion_commits_first() {
    let mut s = Session::new();
    s.typ("Atte ka");
    assert_eq!((s.preedit(), s.take()), ("か".into(), "合って".into()));
}

#[test]
fn enter_goes_through_the_phrases() {
    let mut s = Session::new();
    s.typ("Kyouhaiitenkidesu ");
    assert_eq!(s.preedit(), "▼今日は▽いいてんきです");
    s.typ("\n");
    assert_eq!(s.take(), "今日は");
    assert_eq!(s.preedit(), "▼いい▽てんきです");
    s.typ("\n\n");
    assert_eq!(s.take(), "いい天気です");
    assert_eq!(s.preedit(), "");
    s.typ("Kyouhaiitenkidesu \n").key(Key::Escape);
    assert_eq!(s.preedit(), "▽いいてんきです");
    s.typ("\n");
    assert_eq!(s.take(), "今日はいいてんきです");
}

#[test]
fn second_space_splits_a_noun_run() {
    let mut s = Session::new();
    s.typ("Shizengengo ");
    assert_eq!(s.preedit(), "▼自然言語");
    s.typ(" ");
    assert_eq!(s.preedit(), "▼自然▽げんご");
    assert_eq!(s.list().unwrap().0[..2], ["自然言語", "自然"]);
    s.typ("2");
    assert_eq!(s.take(), "自然");
    assert_eq!(s.preedit(), "▼言語");
    assert_eq!(s.list(), None);
}

#[test]
fn q_commits_katakana() {
    let mut s = Session::new();
    s.typ("Atteq");
    assert_eq!(s.take(), "アッテ");
    s.typ("Atte q");
    assert_eq!(s.take(), "アッテ");
}

#[test]
fn q_and_shift_q_outside_composition() {
    let mut s = Session::new();
    s.typ("q");
    assert_eq!(s.take(), "");
    assert_eq!(s.preedit(), "");
    s.typ("Qatte");
    assert_eq!(s.preedit(), "▽あって");
}

#[test]
fn escape_and_backspace_step_back() {
    let mut s = Session::new();
    s.typ("Atte ");
    s.key(Key::Escape);
    assert_eq!(s.preedit(), "▽あって");
    s.typ(" ");
    s.key(Key::Backspace);
    assert_eq!(s.preedit(), "▽あって");
    s.key(Key::Backspace)
        .key(Key::Backspace)
        .key(Key::Backspace);
    assert_eq!(s.preedit(), "▽");
    s.key(Key::Backspace);
    assert_eq!(s.preedit(), "");
    assert_eq!(s.take(), "");
}

#[test]
fn escape_closes_list_first() {
    let mut s = Session::new();
    s.typ("Atte  ");
    s.key(Key::Escape);
    assert_eq!(s.list(), None);
    assert_eq!(s.preedit(), "▼会って");
}

#[test]
fn mode_keys() {
    let mut s = Session::new();
    s.typ("Atte");
    s.key(Key::Eisu);
    assert_eq!((s.preedit(), s.take()), ("▽あって".into(), "".into()));
    assert_eq!(s.last.as_ref().unwrap().mode, Mode::Direct);
    s.typ("a");
    assert_eq!((s.preedit(), s.take()), ("".into(), "あって".into()));
    assert!(!s.last.as_ref().unwrap().consumed);
    s.key(Key::Kana).key(Key::Kana).typ("a");
    assert_eq!(s.preedit(), "あ");
}

#[test]
fn input_goes_on_when_kana_mode_is_chosen_again() {
    let mut s = Session::new();
    s.typ("ka").key(Key::Eisu).key(Key::Kana).typ("ki");
    assert_eq!((s.preedit(), s.take()), ("かき".into(), "".into()));
    s.key(Key::Eisu).typ("\n");
    assert_eq!((s.preedit(), s.take()), ("".into(), "かき".into()));
    assert!(s.last.as_ref().unwrap().consumed);
    s.typ("\n");
    assert!(!s.last.as_ref().unwrap().consumed);
}

#[test]
fn set_mode_leaves_what_is_being_composed() {
    let mut s = Session::new();
    s.typ("Atte");
    let out = s.engine.set_mode(Mode::Kana);
    assert_eq!(out.commit, "");
    assert_eq!(out.preedit[0].text, "▽あって");
    let out = s.engine.set_mode(Mode::Direct);
    assert_eq!(out.commit, "");
    assert_eq!(out.mode, Mode::Direct);
    assert_eq!(out.preedit[0].text, "▽あって");
    assert_eq!(s.engine.commit().commit, "あって");
}

#[test]
fn commit_ends_composition_without_a_key() {
    let mut s = Session::new();
    s.typ("Kyouhaiitenkidesu ");
    let out = s.engine.commit();
    assert_eq!(out.commit, "今日はいいてんきです");
    assert!(out.preedit.is_empty());
    assert_eq!(out.mode, Mode::Kana);
    assert_eq!(s.engine.commit().commit, "");
}

#[test]
fn other_keys_pass_through_only_when_idle() {
    let mut s = Session::new();
    assert!(!s.key(Key::Other).last.as_ref().unwrap().consumed);
    s.typ("Atte");
    assert!(s.key(Key::Other).last.as_ref().unwrap().consumed);
    assert_eq!(s.preedit(), "▽あって");
    s.typ(" ");
    assert!(s.key(Key::Other).last.as_ref().unwrap().consumed);
    assert_eq!(s.preedit(), "▼合って");
}

impl Session {
    fn start_registration(&mut self) -> &mut Self {
        self.key(Key::Space).key(Key::Tab)
    }
}

#[test]
fn tab_starts_registration_from_any_candidate() {
    let mut s = Session::new();
    s.typ("Atte ").key(Key::Tab);
    assert_eq!(s.preedit(), "[登録:あって]");
    s.typ("  ").key(Key::Tab);
    assert_eq!(s.preedit(), "[登録:あって]");
    s.key(Key::Escape);
    assert_eq!(s.preedit(), "▼合って");
    assert_eq!(s.list(), None);

    s.typ(" ");
    let (list, selected) = (s.list(), s.preedit());
    s.key(Key::Tab);
    assert_eq!(s.list(), None);
    s.key(Key::Escape);
    assert_eq!((s.list(), s.preedit()), (list, selected));
    assert_eq!(s.take(), "");
}

#[test]
fn space_stops_at_the_last_candidate() {
    let mut s = Session::new();
    s.typ("Nu     ");
    assert_eq!(s.list().unwrap().0, ["ぬ"]);
    assert_eq!(s.preedit(), "▼ぬ");
}

#[test]
fn tab_does_nothing_while_composing_and_passes_through_when_idle() {
    let mut s = Session::new();
    assert!(!s.key(Key::Tab).last.as_ref().unwrap().consumed);
    s.typ("Nu").key(Key::Tab);
    assert_eq!(s.preedit(), "▽ぬ");
    assert!(s.last.as_ref().unwrap().consumed);
}

#[test]
fn registered_noun_is_committed_and_comes_first() {
    let mut s = Session::new();
    s.typ("Kiduke").start_registration();
    s.typ("Ki ");
    assert_eq!(s.preedit(), "[登録:きづけ]▼気");
    s.typ("\nDuke \n");
    assert_eq!(s.preedit(), "[登録:きづけ]気付");
    assert_eq!(s.take(), "");
    s.typ("\n");
    assert_eq!(s.take(), "気付");
    assert_eq!(s.preedit(), "");
    s.typ("Kiduke ");
    assert_eq!(s.preedit(), "▼気付");
}

#[test]
fn okurigana_is_never_doubled() {
    for keys in ["Okuru", "OkuRu"] {
        let mut s = Session::new();
        s.typ(keys).start_registration();
        // The kanji is not in the test dictionary, so a letter stands in for it.
        s.key(Key::Eisu).typ("X").key(Key::Kana).typ("ru\n");
        assert_eq!(
            s.list().unwrap(),
            (
                vec![
                    "Xる（Xらない・Xった）".into(),
                    "Xる（Xない・Xた）".into(),
                    "Xる（活用しない）".into()
                ],
                0
            )
        );
        assert_eq!(s.preedit(), "[登録:おくる]Xる");
        s.typ("\n");
        assert_eq!(s.take(), "Xる");
        s.typ("Okuru ");
        assert_eq!(s.preedit(), "▼Xる");
        s.key(Key::Escape).key(Key::Escape);
        s.typ("Okutta ");
        assert_eq!(s.preedit(), "▼Xった");
    }
}

#[test]
fn registering_a_conjugated_form_adds_its_dictionary_form() {
    let mut s = Session::new();
    s.typ("Gugutta").start_registration();
    s.typ("Guguq").typ("tta\n");
    assert_eq!(s.list().unwrap().0[0], "ググる（ググらない・ググった）");
    s.key(Key::Down);
    assert_eq!(s.list().unwrap().1, 1);
    s.key(Key::Escape);
    assert_eq!(s.preedit(), "[登録:ぐぐった]ググった");
    s.typ("\n1");
    assert_eq!(s.take(), "ググった");
    s.typ("Guguru ");
    assert_eq!(s.preedit(), "▼ググる");
}

#[test]
fn latin_words_can_be_registered() {
    let mut s = Session::new();
    s.typ("Nu").start_registration();
    s.key(Key::Eisu);
    s.typ("Ab c");
    s.key(Key::Backspace);
    s.typ("d");
    assert_eq!(s.preedit(), "[登録:ぬ]Ab d");
    assert!(s.last.as_ref().unwrap().consumed);
    s.typ("\n");
    assert_eq!(s.take(), "Ab d");
    assert_eq!(s.last.as_ref().unwrap().mode, Mode::Kana);
}

#[test]
fn mode_change_from_outside_keeps_the_registration() {
    let mut s = Session::new();
    s.typ("Nu").start_registration();
    s.typ("Ki ");
    let out = s.engine.set_mode(Mode::Direct);
    assert_eq!((out.commit.as_str(), out.mode), ("", Mode::Direct));
    s.typ("x");
    assert_eq!(s.preedit(), "[登録:ぬ]気x");
}

#[test]
fn focus_loss_abandons_registration() {
    let mut s = Session::new();
    s.typ("Kiduke").start_registration();
    s.typ("Ki ");
    let out = s.engine.commit();
    assert_eq!(out.commit, "きづけ");
    assert!(out.preedit.is_empty());
    s.typ("a");
    assert_eq!(s.preedit(), "あ");
}

#[test]
fn registration_does_not_nest_and_ignores_shortcuts() {
    let mut s = Session::new();
    s.typ("Nu").start_registration();
    s.typ("Nu ").key(Key::Tab);
    assert_eq!(s.preedit(), "[登録:ぬ]▼ぬ");
    s.key(KeyEvent {
        modifiers: Modifiers {
            meta: true,
            ..Default::default()
        },
        ..Key::Enter.into()
    });
    assert_eq!(s.preedit(), "[登録:ぬ]ぬ");
    assert!(s.last.as_ref().unwrap().consumed);
    assert_eq!(s.take(), "");
}

#[test]
fn failure_to_save_is_reported_but_the_word_is_usable() {
    let dir = std::env::temp_dir().join(format!("kizuki-engine-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let user = Arc::new(UserDictionary::at(dict(), &dir));
    let mut s = Session::with_user_dictionary(user);
    s.typ("Nu").start_registration();
    s.typ("Ki \n\n");
    assert!(s.last.as_ref().unwrap().error.is_some());
    assert_eq!(s.take(), "気");
    s.typ("Nu ");
    assert_eq!(s.preedit(), "▼気");
    std::fs::remove_dir(&dir).unwrap();
}

#[test]
fn a_word_saved_under_several_classes_is_listed_once() {
    let dir = std::env::temp_dir().join(format!("kizuki-classes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("user-dictionary.tsv");
    std::fs::write(&path, "おくる\t送る\t名詞\nおくる\t送る\t五段ラ行\n").unwrap();
    let user = Arc::new(UserDictionary::at(dict(), &path));
    let mut s = Session::with_user_dictionary(user);
    s.typ("Okuru  ");
    let list = s.list().unwrap().0;
    assert_eq!(list[0], "送る");
    assert_eq!(list.iter().filter(|c| *c == "送る").count(), 1, "{list:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_word_comes_first_once_it_was_chosen_twice() {
    let mut s = Session::new();
    for _ in 0..2 {
        s.typ("AtTe");
        assert_eq!(s.preedit(), "▼合って");
        s.typ("  \n");
        assert_eq!(s.take(), "会って");
    }
    s.typ("AtTe");
    assert_eq!(s.preedit(), "▼会って");
    s.typ("  \n");
    assert_eq!(s.take(), "合って");
    s.typ("AtTe");
    assert_eq!(s.preedit(), "▼会って");
}

#[test]
fn a_word_much_worse_than_the_first_takes_more_uses() {
    let mut s = Session::new();
    let mut uses = 0;
    loop {
        s.typ("Shizen ");
        if s.preedit() == "▼至善" {
            break;
        }
        s.typ(" \n");
        uses += 1;
        assert!(uses < 10);
    }
    assert_eq!(uses, 5);
}

#[test]
fn a_word_is_preferred_after_the_word_it_followed() {
    let mut s = Session::new();
    for _ in 0..3 {
        s.typ("AtTe\n");
        s.key(Key::Left);
    }
    for _ in 0..2 {
        s.typ("Tenki \n").typ("de").typ("AtTe  \n");
        s.key(Key::Left);
    }
    s.typ("Tenki \n").typ("de").typ("AtTe");
    assert_eq!(s.preedit(), "▼会って");
    s.key(Key::Escape).key(Key::Escape);
    s.engine.forget_context();
    s.typ("AtTe");
    assert_eq!(s.preedit(), "▼合って");
}

#[test]
fn a_registered_word_stays_first() {
    let mut s = Session::new();
    s.typ("Nu").start_registration();
    s.typ("Ki \n\n");
    for _ in 0..5 {
        s.typ("Nu  \n");
    }
    s.typ("Nu ");
    assert_eq!(s.preedit(), "▼気");
}

#[test]
fn input_of_a_registration_is_not_learned() {
    let mut s = Session::new();
    for _ in 0..5 {
        s.typ("Nu").start_registration();
        s.typ("AtTe  \n");
        assert_eq!(s.preedit(), "[登録:ぬ]会って");
        for _ in 0..3 {
            s.key(Key::Backspace);
        }
        s.key(Key::Escape).key(Key::Escape).key(Key::Escape);
    }
    s.typ("AtTe");
    assert_eq!(s.preedit(), "▼合って");
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent {
        modifiers: Modifiers {
            ctrl: true,
            ..Default::default()
        },
        ..Key::Char(c).into()
    }
}

#[test]
fn symbols_are_typed_with_z() {
    let mut s = Session::new();
    s.typ("zhz/z.");
    assert_eq!((s.preedit(), s.take()), ("".into(), "←・…".into()));
    s.typ("Kyouz/");
    assert_eq!(s.preedit(), "▽きょう・");
    s.key(Key::Escape).typ("AtTez.");
    assert_eq!((s.preedit(), s.take()), ("".into(), "合って…".into()));
}

#[test]
fn symbols_are_committed_at_once() {
    let mut s = Session::new();
    for (keys, committed, preedit) in [
        ("[", "「", ""),
        ("ka]", "か」", ""),
        ("ka(", "か(", ""),
        ("ra-3 ", "", "らー3 "),
        ("Tenki ]", "天気」", ""),
        ("Tenki (", "天気(", ""),
        ("AtTe]", "合って」", ""),
        ("Kyouhaiitenki ]", "今日は", "▼いい▽てんき」"),
        ("Kyouhaiitenki ]\n", "今日はいい", "▼天気」"),
        ("Kyouhaiitenki ]\n\n", "今日はいい天気」", ""),
        ("KyouhaatTe]", "今日は", "▼合って」"),
        ("Tenki[", "", "▽てんき「"),
    ] {
        s.typ(keys);
        assert_eq!((s.take(), s.preedit()), (committed.into(), preedit.into()));
        s.key(Key::Escape).key(Key::Escape).key(Key::Escape);
    }
    s.typ("Tenki ]").press_twice(Key::Kana, "");
    assert_eq!((s.preedit(), s.take()), ("▼天気」".into(), "".into()));
}

#[test]
fn exclamation_and_question_marks_are_wide_in_kana_mode() {
    let mut s = Session::new();
    s.typ("a!?1(\n");
    assert_eq!(s.take(), "あ！？1(");
    s.typ("AtTe?");
    s.typ("Kyou!\n");
    assert_eq!(s.take(), "合って？きょう！");
    s.key(Key::Eisu).key(Key::Char('!'));
    assert!(!s.last.as_ref().unwrap().consumed);
}

#[test]
fn slash_starts_ascii_input() {
    let mut s = Session::new();
    s.typ("/README.md");
    assert_eq!(s.preedit(), "▽README.md");
    s.typ("\n");
    assert_eq!(s.take(), "README.md");
    s.typ("/File").key(ctrl('e'));
    assert_eq!(s.take(), "Ｆｉｌｅ");
    s.typ("//");
    assert_eq!((s.take(), s.preedit()), ("/".into(), "".into()));
    s.typ("/q ");
    assert_eq!(s.preedit(), "▼ｑ");
    s.typ(" \n");
    assert_eq!(s.take(), "q");
    s.typ("/a").key(Key::Backspace);
    assert_eq!(s.preedit(), "▽");
    s.key(Key::Backspace);
    assert_eq!((s.take(), s.preedit()), ("".into(), "".into()));
}

#[test]
fn ascii_input_converts_to_symbols_and_registered_words() {
    let mut s = Session::new();
    s.typ("/weather  ");
    assert_eq!(s.list().unwrap().0, ["☀", "☂", "ｗｅａｔｈｅｒ", "weather"]);
    s.key(Key::Escape).key(Key::Escape);
    assert_eq!(s.preedit(), "▽weather");
    s.typ(" ").start_registration();
    s.typ("Tenki \n\n");
    assert_eq!(s.take(), "天気");
    s.typ("/weather ");
    assert_eq!(s.preedit(), "▼天気");
}

#[test]
fn half_width_katakana_is_committed_with_ctrl() {
    let mut s = Session::new();
    s.typ("Gakkou").key(ctrl('q'));
    assert_eq!(s.take(), "ｶﾞｯｺｳ");
    s.typ("AtTe").key(ctrl('q'));
    assert_eq!((s.take(), s.preedit()), ("ｱｯﾃ".into(), "".into()));
    assert!(!s.key(ctrl('q')).last.as_ref().unwrap().consumed);
}

#[test]
fn symbols_follow_the_words_of_the_same_reading() {
    let c = convert("てんき", &[]);
    assert_eq!(surfaces(&c)[..3], ["天気", "☀", "☂"]);
    assert_eq!(surfaces(&convert("おんせん", &[]))[1], "♨");
}

#[test]
fn a_symbol_moves_up_among_symbols_first() {
    let mut s = Session::new();
    for _ in 0..2 {
        s.typ("Tenki   \n");
        assert_eq!(s.take(), "☂");
    }
    s.typ("Tenki  ");
    assert_eq!(s.list().unwrap().0[..3], ["天気", "☂", "☀"]);
    s.typ("\n");
    for _ in 0..2 {
        s.typ("Tenki  \n");
    }
    s.typ("Tenki ");
    assert_eq!(s.preedit(), "▼☂");
}

#[test]
fn palette_finds_symbols_by_part_of_a_name() {
    let mut s = Session::new();
    s.typ("n;");
    assert_eq!((s.take(), s.preedit()), ("ん".into(), "[記号]".into()));
    assert_eq!(s.list(), None);
    s.typ("brel");
    assert_eq!(s.preedit(), "[記号]brel");
    assert_eq!(s.list().unwrap().0, ["☂  傘"]);
    s.typ("\n");
    assert_eq!((s.take(), s.preedit()), ("☂".into(), "".into()));
    s.typ(";");
    assert_eq!(s.list().unwrap().0, ["☂  傘"]);
    s.typ("tenk");
    assert_eq!(s.list().unwrap().0, ["☂  傘", "☀  太陽"]);
    s.typ("2");
    assert_eq!(s.take(), "☀");
    s.typ(";;");
    assert_eq!((s.take(), s.preedit()), (";".into(), "".into()));
}

#[test]
fn palette_closes_without_committing() {
    let mut s = Session::new();
    s.typ(";zzz\n");
    assert_eq!(s.preedit(), "[記号]zzz");
    s.key(Key::Escape);
    assert_eq!(s.preedit(), "");
    s.typ(";").key(Key::Backspace);
    assert_eq!(s.preedit(), "");
    s.typ(";sun").key(Key::Eisu);
    assert_eq!((s.take(), s.preedit()), ("".into(), "".into()));
    s.key(Key::Kana).typ(";sun");
    let out = s.engine.commit();
    assert_eq!((out.commit.as_str(), out.preedit.len()), ("", 0));
}

#[test]
fn palette_can_be_used_while_registering() {
    let mut s = Session::new();
    s.typ("Nu").start_registration();
    s.typ(";sun\n");
    assert_eq!(s.preedit(), "[登録:ぬ]☀");
    s.typ("\n");
    assert_eq!(s.take(), "☀");
}

#[test]
fn modified_keys_commit_and_pass_through() {
    let mut s = Session::new();
    s.typ("Atte");
    let out = s.engine.handle(ctrl('c'));
    assert!(!out.consumed);
    assert_eq!(out.commit, "あって");
}

#[test]
fn kana_twice_converts_the_last_word_again() {
    let mut s = Session::new();
    s.typ("Youi \n").press_twice(Key::Kana, "");
    assert_eq!((s.preedit(), s.committed.as_str()), ("▼用意".into(), ""));
    assert!(s.last.as_ref().unwrap().candidates.is_some());
    s.typ(" \n");
    assert_eq!(s.take(), "容易");
}

#[test]
fn kana_typed_after_the_word_is_converted_with_it() {
    let mut s = Session::new();
    s.typ("Kyou \nha").press_twice(Key::Kana, "");
    assert_eq!(s.preedit(), "▼今日は");
    s.key(Key::Escape);
    assert_eq!((s.preedit(), s.committed.as_str()), ("は".into(), "今日"));
    s.press_twice(Key::Kana, "");
    assert_eq!(s.preedit(), "▼今日は");
    let out = s.engine.commit();
    assert_eq!(out.commit, "今日は");
}

#[test]
fn held_kana_is_converted_by_itself() {
    let mut s = Session::new();
    s.typ("kyouha ").press_twice(Key::Kana, "");
    assert_eq!((s.preedit(), s.list()), ("▼今日は ".into(), None));
    s.key(Key::Escape);
    assert_eq!((s.preedit(), s.take()), ("きょうは ".into(), "".into()));
    s.press_twice(Key::Eisu, "");
    assert_eq!(s.take(), "kyouha ");

    s.key(Key::Kana).typ("kyouha").press_twice(Key::Kana, "");
    s.press_twice(Key::Eisu, "");
    assert_eq!(s.take(), "kyouha");

    // The application does not tell what is before the cursor.
    s.key(Key::Kana).typ("Youi \nha").press_twice(Key::Kana, "");
    s.key(Key::Escape);
    s.committed = "別の文章".into();
    s.press_twice(Key::Kana, "").typ("\n");
    assert!(s.take().starts_with("別の文章"));
    assert_eq!(s.preedit(), "");
}

#[test]
fn only_quick_presses_outside_composition_count_as_double() {
    let press = |time_ms| KeyEvent {
        time_ms,
        ..Key::Kana.into()
    };
    let mut s = Session::new();
    s.typ("Youi \n");
    let mut needs_text = |keys: &[KeyEvent]| {
        keys.iter()
            .map(|&k| s.engine.handle(k).needs_text)
            .last()
            .unwrap()
    };
    assert!(!needs_text(&[press(Some(1000)), press(Some(1351))]));
    assert!(!needs_text(&[press(None), press(None)]));
    let between = Key::Char('a').into();
    assert!(!needs_text(&[
        press(Some(5000)),
        between,
        press(Some(5100))
    ]));
    let start = Key::Char('A').into();
    assert!(!needs_text(&[start, press(Some(9000)), press(Some(9100))]));
}

#[test]
fn nothing_is_replaced_when_the_text_differs() {
    let mut s = Session::new();
    s.typ("Youi \n");
    s.committed = "別の文章".into();
    s.press_twice(Key::Kana, "");
    assert_eq!((s.preedit(), s.take()), ("".into(), "別の文章".into()));
}

#[test]
fn eisu_twice_turns_kana_back_into_keys() {
    for (keys, expected) in [
        ("hello", "hello"),
        ("hello world ", "hello world "),
        ("test ", "test "),
        ("quick n", "quick n"),
        ("Hello", "Hello"),
        ("Hello ", "Hello "),
        ("Kyou  ", "Kyou "),
        ("OkuRa", "OkuRa"),
        ("/README", "README"),
        ("/readme ", "readme"),
        ("kaTest", "かTest"),
        ("ka.test", "か。test"),
        ("Atte test", "合ってtest"),
        ("Kyouhaiitenki \n", "今日はいいてんき"),
    ] {
        let mut s = Session::new();
        s.typ(keys).press_twice(Key::Eisu, "");
        assert_eq!((s.preedit(), s.take()), ("".into(), expected.into()));
        assert_eq!(s.engine.mode(), Mode::Direct);
        s.press_twice(Key::Eisu, "");
        assert_eq!(s.take(), "");
    }
}

#[test]
fn romaji_goes_on_after_a_wrong_letter_is_erased() {
    // `<` is Backspace.
    let typ = |s: &mut Session, keys: &str| {
        for c in keys.chars() {
            s.key(if c == '<' {
                Key::Backspace
            } else {
                Key::Char(c)
            });
        }
    };
    for (keys, preedit, typed) in [
        ("ks<a", "か", "ka"),
        ("kst<<a", "か", "ka"),
        ("kys<a", "きゃ", "kya"),
        ("ks<<a", "あ", "a"),
        ("ksa<a", "か", "ka"),
        ("hellp<o", "へっぉ", "hello"),
        ("kakk<ta", "かった", "kakta"),
        ("nk<a", "んあ", "na"),
        ("3ks<a", "3か", "3ka"),
        ("Ks<a", "▽か", "Ka"),
        ("Aks<a", "▽あか", "Aka"),
        ("AtTeks<a", "▼合ってか", "AtTeka"),
    ] {
        let mut s = Session::new();
        typ(&mut s, keys);
        assert_eq!(s.preedit(), preedit, "{keys}");
        s.press_twice(Key::Eisu, "");
        assert_eq!(s.take(), typed, "{keys}");
    }

    let mut s = Session::new();
    typ(&mut s, "ks<");
    s.key(Key::Enter);
    assert_eq!(s.take(), "");
}

#[test]
fn only_romaji_goes_on_while_registering() {
    let mut s = Session::new();
    s.typ("Nu").start_registration();
    s.typ("ks").key(Key::Backspace).typ("a");
    assert_eq!(s.preedit(), "[登録:ぬ]か");
    s.key(Key::Eisu).typ("ks").key(Key::Kana);
    s.typ("t").key(Key::Backspace).typ("a");
    assert_eq!(s.preedit(), "[登録:ぬ]かksあ");
    s.key(Key::Backspace).key(Key::Backspace).typ("a");
    assert_eq!(s.preedit(), "[登録:ぬ]かkあ");
}

#[test]
fn erased_kana_is_not_turned_back() {
    let mut s = Session::new();
    s.typ("hellp").key(Key::Backspace).typ("o ki");
    s.key(Key::Backspace).typ("kya").key(Key::Backspace);
    assert_eq!(s.preedit(), "へっぉ き");
    s.press_twice(Key::Eisu, "");
    assert_eq!(s.take(), "hello ky");

    s.key(Key::Kana).typ("Hello ").key(Key::Backspace);
    s.press_twice(Key::Eisu, "");
    assert_eq!(s.take(), "Hello");
}

#[test]
fn reconverted_text_is_kept_by_eisu() {
    let mut s = Session::new();
    s.committed = "今日は".into();
    s.press_twice(Key::Kana, "今日は")
        .press_twice(Key::Eisu, "");
    assert_eq!((s.preedit(), s.take()), ("".into(), "今日は".into()));
}

#[test]
fn selected_text_is_converted_again() {
    let mut s = Session::new();
    s.committed = "あ今日は".into();
    s.press_twice(Key::Kana, "今日は");
    assert_eq!(
        (s.preedit(), s.committed.as_str()),
        ("▼今日は".into(), "あ")
    );
    s.typ(" \n");
    assert_eq!(s.take(), "あ京は");

    s.committed = "謎".into();
    s.press_twice(Key::Kana, "謎");
    assert_eq!((s.preedit(), s.take()), ("".into(), "謎".into()));
}

#[test]
fn correction_counts_more_after_the_same_word_only() {
    let mut s = Session::new();
    s.typ("Tenki \nYoui \n").press_twice(Key::Kana, "");
    s.typ(" \n");
    assert_eq!(s.take(), "天気容易");
    s.typ("Tenki \nYoui ");
    assert_eq!(s.preedit(), "▼容易");
    s.key(Key::Escape).key(Key::Escape);
    s.engine.forget_context();
    s.typ("Youi ");
    assert_eq!(s.preedit(), "▼用意");
}

#[test]
fn correction_takes_back_the_use_of_the_wrong_word() {
    let history = Arc::new(History::in_memory());
    let user = Arc::new(UserDictionary::in_memory(dict()));
    let mut s = Session::new();
    s.engine = Engine::with_user_data(user, history.clone(), Config::default());
    let weight = |surface: &str| {
        let word = HistoryWord {
            reading: "ようい".into(),
            surface: surface.into(),
        };
        history.weight(&word, None).round()
    };
    s.typ("Youi \n").press_twice(Key::Kana, "").typ("\n");
    assert_eq!((weight("用意"), weight("容易")), (1.0, 0.0));
    s.press_twice(Key::Kana, "").typ(" \n");
    assert_eq!((weight("用意"), weight("容易")), (0.0, 1.0));
}

/// Runs `input` with a log and returns the lines without the time.
fn logged(name: &str, input: impl FnOnce(&mut Session)) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!("kizuki-log-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let log = Arc::new(ConversionLog::at(&dir));
    log.set_enabled(true);
    let mut s = Session::new();
    s.engine.set_log(log.clone());
    input(&mut s);
    log.flush();
    let mut lines = Vec::new();
    for file in std::fs::read_dir(&dir).unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        lines.extend(
            text.lines()
                .map(|l| l.split_once(',').unwrap().1.to_owned()),
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
    lines
}

fn assert_has(line: &str, parts: &[&str]) {
    for part in parts {
        assert!(line.contains(part), "{part} is not in {line}");
    }
}

#[test]
fn conversions_are_logged_with_what_precedes_them() {
    let log = logged("conversion", |s| {
        s.typ("Kyouhaiitenki ]\n\nAtTe\nno\nYoui  \n");
    });
    assert_eq!(log.len(), 7, "{log:#?}");
    assert_has(
        &log[0],
        &[
            r#""type":"conversion","reading":"きょうはいいてんき","previous_pos":0"#,
            r#""chosen":{"text":"今日は","length":4,"#,
            r#""selected":0"#,
        ],
    );
    assert_has(
        &log[1],
        &[
            r#""reading":"いいてんき」","rest":true,"previous_reading":"きょう","previous":"今日","#,
            r#""chosen":{"text":"いい","#,
        ],
    );
    assert_has(&log[2], &[r#""reading":"てんき」","rest":true"#]);
    assert_eq!(log[3], r#""type":"kana","text":"」"}"#);
    assert_has(&log[4], &[r#""reading":"あって","okurigana":[1]"#]);
    assert_eq!(log[5], r#""type":"kana","text":"の"}"#);
    assert_has(
        &log[6],
        &[
            r#""previous_tail":"の""#,
            r#""chosen":{"text":"容易""#,
            r#""selected":1,"candidates":[{"text":"用意""#,
        ],
    );
}

#[test]
fn corrections_are_logged_with_what_they_replace() {
    let log = logged("correction", |s| {
        s.typ("Kyou \nha\n")
            .press_twice(Key::Kana, "")
            .typ(" \n")
            .press_twice(Key::Kana, "")
            .key(Key::Escape);
    });
    assert_eq!(log.len(), 3, "{log:#?}");
    assert_eq!(log[1], r#""type":"kana","text":"は"}"#);
    assert_has(
        &log[2],
        &[
            r#""reading":"きょうは""#,
            r#""chosen":{"text":"京は""#,
            r#""replaces":"今日は","corrects":"今日""#,
        ],
    );

    let log = logged("selection", |s| {
        s.typ("Youi \n").press_twice(Key::Kana, "用意").typ("\n");
    });
    assert_has(&log[1], &[r#""replaces":"用意"}"#]);
}

#[test]
fn unconverted_readings_are_logged() {
    let ctrl = |c| KeyEvent {
        modifiers: Modifiers {
            ctrl: true,
            ..Default::default()
        },
        ..Key::Char(c).into()
    };
    let log = logged("unconverted", |s| {
        s.typ("Nu\nNuq/ab\n/ab").key(ctrl('e')).typ("Nu ");
        s.key(ctrl('q'));
        s.typ("hello").press_twice(Key::Eisu, "").key(Key::Kana);
        s.typ("Nu").engine.commit();
        s.typ("ka").engine.commit();
    });
    let unconverted =
        |reading, text| format!(r#""type":"unconverted","reading":"{reading}","text":"{text}"}}"#);
    assert_eq!(
        log,
        [
            unconverted("ぬ", "ぬ"),
            unconverted("ぬ", "ヌ"),
            unconverted("ab", "ab"),
            unconverted("ab", "ａｂ"),
            unconverted("ぬ", "ﾇ"),
            unconverted("へっぉ", "hello"),
            unconverted("ぬ", "ぬ"),
            r#""type":"kana","text":"か"}"#.to_owned(),
        ]
    );
}

#[test]
fn registrations_are_logged_without_how_the_word_was_typed() {
    let log = logged("registration", |s| {
        s.typ("Nu").start_registration().typ("Tenki \n\n");
        assert_eq!(s.take(), "天気");
        s.typ("Nu").start_registration().typ("Tenki \n");
        s.engine.commit();
    });
    assert_eq!(
        log,
        [
            r#""type":"registration","reading":"ぬ","word":"天気","class":"名詞","text":"天気"}"#,
            r#""type":"unconverted","reading":"ぬ","text":"ぬ"}"#,
        ]
    );
}

#[test]
fn direct_input_and_disabled_logs_are_not_written() {
    let dir = std::env::temp_dir().join(format!("kizuki-log-{}-off", std::process::id()));
    let log = Arc::new(ConversionLog::at(&dir));
    let mut s = Session::new();
    s.engine.set_log(log.clone());
    s.typ("Tenki \n");
    log.set_enabled(true);
    s.key(Key::Eisu).typ("secret\n");
    log.flush();
    assert!(!dir.exists());
}

#[test]
fn keys_without_composition_pass_through() {
    let mut s = Session::new();
    for key in [
        Key::Space,
        Key::Enter,
        Key::Backspace,
        Key::Escape,
        Key::Left,
    ] {
        assert!(!s.key(key).last.as_ref().unwrap().consumed);
    }
}
