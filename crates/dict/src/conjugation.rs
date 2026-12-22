/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WordClass {
    Noun,
    GodanRa,
    GodanWa,
    GodanTa,
    GodanMa,
    GodanBa,
    GodanNa,
    GodanKa,
    /// Conjugates like 行く.
    GodanKaSokuon,
    GodanGa,
    GodanSa,
    Ichidan,
    Adjective,
}

/// A word in its dictionary form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserWord {
    pub reading: String,
    pub surface: String,
    pub class: WordClass,
}

struct Godan {
    class: WordClass,
    name: &'static str,
    pos: &'static str,
    a: &'static str,
    i: &'static str,
    u: &'static str,
    e: &'static str,
    o: &'static str,
    contracted: &'static str,
    /// What precedes た and て.
    onbin: &'static str,
    voiced: bool,
}

#[rustfmt::skip]
const GODAN: &[Godan] = &[
    Godan { class: WordClass::GodanRa, name: "五段ラ行", pos: "五段動詞", a: "ら", i: "り", u: "る", e: "れ", o: "ろ", contracted: "りゃ", onbin: "っ", voiced: false },
    Godan { class: WordClass::GodanWa, name: "五段ワ行", pos: "五段・ワ行促音便", a: "わ", i: "い", u: "う", e: "え", o: "お", contracted: "や", onbin: "っ", voiced: false },
    Godan { class: WordClass::GodanTa, name: "五段タ行", pos: "五段動詞", a: "た", i: "ち", u: "つ", e: "て", o: "と", contracted: "ちゃ", onbin: "っ", voiced: false },
    Godan { class: WordClass::GodanMa, name: "五段マ行", pos: "五段動詞", a: "ま", i: "み", u: "む", e: "め", o: "も", contracted: "みゃ", onbin: "ん", voiced: true },
    Godan { class: WordClass::GodanBa, name: "五段バ行", pos: "五段動詞", a: "ば", i: "び", u: "ぶ", e: "べ", o: "ぼ", contracted: "びゃ", onbin: "ん", voiced: true },
    Godan { class: WordClass::GodanNa, name: "五段ナ行", pos: "五段動詞", a: "な", i: "に", u: "ぬ", e: "ね", o: "の", contracted: "にゃ", onbin: "ん", voiced: true },
    Godan { class: WordClass::GodanKa, name: "五段カ行", pos: "五段・カ行イ音便", a: "か", i: "き", u: "く", e: "け", o: "こ", contracted: "きゃ", onbin: "い", voiced: false },
    Godan { class: WordClass::GodanKaSokuon, name: "五段カ行促音便", pos: "五段・カ行イ音便", a: "か", i: "き", u: "く", e: "け", o: "こ", contracted: "きゃ", onbin: "っ", voiced: false },
    Godan { class: WordClass::GodanGa, name: "五段ガ行", pos: "五段動詞", a: "が", i: "ぎ", u: "ぐ", e: "げ", o: "ご", contracted: "ぎゃ", onbin: "い", voiced: true },
    Godan { class: WordClass::GodanSa, name: "五段サ行", pos: "五段動詞", a: "さ", i: "し", u: "す", e: "せ", o: "そ", contracted: "しゃ", onbin: "し", voiced: false },
];

const I_ROW: &str = "いきしちにひみりぎじぢびぴ";
const E_ROW: &str = "えけせてねへめれげぜでべぺ";

impl WordClass {
    /// The name used in user dictionary files.
    pub fn name(self) -> &'static str {
        match self {
            WordClass::Noun => "名詞",
            WordClass::Ichidan => "一段",
            WordClass::Adjective => "形容詞",
            _ => self.godan().unwrap().name,
        }
    }

    pub fn from_name(name: &str) -> Option<WordClass> {
        [WordClass::Noun, WordClass::Ichidan, WordClass::Adjective]
            .into_iter()
            .chain(GODAN.iter().map(|g| g.class))
            .find(|c| c.name() == name)
    }

    fn godan(self) -> Option<&'static Godan> {
        GODAN.iter().find(|g| g.class == self)
    }

    fn dictionary_ending(self) -> &'static str {
        match self {
            WordClass::Noun => "",
            WordClass::Ichidan => "る",
            WordClass::Adjective => "い",
            _ => self.godan().unwrap().u,
        }
    }

    /// Every (ending, part-of-speech feature) of a word whose reading without its ending is `stem`.
    fn forms(self, stem: &str) -> Vec<(&'static str, String)> {
        let verb = |kind: &str, form: &str| format!("動詞,自立,*,*,{kind},{form},*");
        match self {
            WordClass::Noun => vec![("", "名詞,一般,*,*,*,*,*".to_owned())],
            WordClass::Ichidan => [
                ("る", "基本形"),
                ("", "未然形"),
                ("", "連用形"),
                ("れ", "仮定形"),
                ("りゃ", "仮定縮約１"),
                ("ろ", "命令ｒｏ"),
                ("よ", "命令ｙｏ"),
                ("よ", "未然ウ接続"),
            ]
            .map(|(e, f)| (e, verb("一段", f)))
            .into(),
            WordClass::Adjective => {
                let kind = if stem.ends_with(|c| I_ROW.contains(c)) {
                    "形容詞・イ段"
                } else {
                    "形容詞・アウオ段"
                };
                [
                    ("い", "基本形"),
                    ("", "ガル接続"),
                    ("かっ", "連用タ接続"),
                    ("く", "連用テ接続"),
                    ("けれ", "仮定形"),
                    ("けりゃ", "仮定縮約１"),
                    ("かろ", "未然ウ接続"),
                ]
                .map(|(e, f)| (e, format!("形容詞,自立,*,*,{kind},{f},*")))
                .into()
            }
            _ => {
                let g = self.godan().unwrap();
                let mut forms = vec![
                    (g.u, "基本形"),
                    (g.a, "未然形"),
                    (g.o, "未然ウ接続"),
                    (g.i, "連用形"),
                    (g.e, "仮定形"),
                    (g.e, "命令ｅ"),
                    (g.contracted, "仮定縮約１"),
                ];
                if g.onbin != g.i {
                    forms.push((g.onbin, "連用タ接続"));
                }
                if self == WordClass::GodanRa {
                    forms.push(("ん", "未然特殊"));
                }
                forms
                    .into_iter()
                    .map(|(e, f)| (e, verb(g.pos, f)))
                    .collect()
            }
        }
    }
}

/// One conjugated form of a user word.
pub(crate) struct Form {
    pub reading: String,
    pub surface: String,
    pub feature: String,
    pub is_dictionary_form: bool,
}

impl UserWord {
    /// None when the word does not end the way its class requires.
    pub(crate) fn conjugate(&self) -> Option<Vec<Form>> {
        let ending = self.class.dictionary_ending();
        let reading = self.reading.strip_suffix(ending)?;
        let surface = self.surface.strip_suffix(ending)?;
        if reading.is_empty() || surface.is_empty() {
            return None;
        }
        let forms = self.class.forms(reading).into_iter().enumerate();
        Some(
            forms
                .map(|(i, (e, feature))| Form {
                    reading: format!("{reading}{e}"),
                    surface: format!("{surface}{e}"),
                    feature,
                    is_dictionary_form: i == 0,
                })
                .collect(),
        )
    }

    /// The word followed by sample forms that tell its class apart, such as 送る（送らない・送った）.
    pub fn describe(&self) -> String {
        let stem = self
            .surface
            .strip_suffix(self.class.dictionary_ending())
            .unwrap_or(&self.surface);
        let (negative, past) = match self.class {
            WordClass::Noun => return format!("{}（活用しない）", self.surface),
            WordClass::Ichidan => ("ない".to_owned(), "た".to_owned()),
            WordClass::Adjective => ("くない".to_owned(), "かった".to_owned()),
            _ => {
                let g = self.class.godan().unwrap();
                let ta = if g.voiced { "だ" } else { "た" };
                (format!("{}ない", g.a), format!("{}{ta}", g.onbin))
            }
        };
        format!("{}（{stem}{negative}・{stem}{past}）", self.surface)
    }
}

/// Conjugating words that `surface`, read as `reading`, could be a form of, most likely first.
/// Only endings written the same way in both are considered.
pub fn infer_words(reading: &str, surface: &str) -> Vec<UserWord> {
    let mut found: Vec<(usize, UserWord)> = Vec::new();
    let mut add = |class: WordClass, suffix: &str, stem_ok: &dyn Fn(&str) -> bool| {
        let (Some(r), Some(s)) = (reading.strip_suffix(suffix), surface.strip_suffix(suffix))
        else {
            return;
        };
        if r.is_empty() || s.is_empty() || !stem_ok(r) {
            return;
        }
        let word = UserWord {
            reading: format!("{r}{}", class.dictionary_ending()),
            surface: format!("{s}{}", class.dictionary_ending()),
            class,
        };
        if found.iter().all(|(_, w)| *w != word) {
            found.push((suffix.chars().count(), word));
        }
    };
    let any = |_: &str| true;
    let ichidan_stem = |r: &str| r.ends_with(|c| I_ROW.contains(c) || E_ROW.contains(c));

    if reading.strip_suffix('る').is_some_and(ichidan_stem) {
        add(WordClass::Ichidan, "る", &any);
    }
    for g in GODAN {
        let stem_ok = |r: &str| g.class != WordClass::GodanKaSokuon || r.ends_with(['い', 'ゆ']);
        let (ta, te) = if g.voiced {
            ("だ", "で")
        } else {
            ("た", "て")
        };
        add(g.class, g.u, &stem_ok);
        for (stem, rest) in [
            (g.a, "ない"),
            (g.a, "なかった"),
            (g.a, "なくて"),
            (g.onbin, ta),
            (g.onbin, te),
            (g.i, "ます"),
            (g.i, "ました"),
            (g.i, "ません"),
            (g.i, "たい"),
            (g.e, "ば"),
            (g.o, "う"),
        ] {
            add(g.class, &format!("{stem}{rest}"), &stem_ok);
        }
    }
    add(WordClass::Ichidan, "る", &any);
    for suffix in [
        "ない",
        "なかった",
        "なくて",
        "た",
        "て",
        "ます",
        "ました",
        "ません",
        "たい",
        "れば",
        "よう",
    ] {
        add(WordClass::Ichidan, suffix, &ichidan_stem);
    }
    for suffix in ["い", "くない", "くて", "かった", "ければ"] {
        add(WordClass::Adjective, suffix, &any);
    }

    // The longer the matched ending, the less likely it is a coincidence.
    found.sort_by_key(|(len, _)| std::cmp::Reverse(*len));
    found.into_iter().map(|(_, w)| w).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inferred(reading: &str, surface: &str) -> Vec<String> {
        infer_words(reading, surface)
            .iter()
            .map(|w| format!("{}/{}/{}", w.reading, w.surface, w.class.name()))
            .collect()
    }

    #[test]
    fn dictionary_forms_offer_matching_classes() {
        assert_eq!(
            inferred("おくる", "送る"),
            ["おくる/送る/五段ラ行", "おくる/送る/一段"]
        );
        assert_eq!(
            inferred("たべる", "食べる"),
            ["たべる/食べる/一段", "たべる/食べる/五段ラ行"]
        );
        assert_eq!(inferred("よむ", "読む"), ["よむ/読む/五段マ行"]);
        assert_eq!(inferred("あるく", "歩く"), ["あるく/歩く/五段カ行"]);
        assert_eq!(
            inferred("もってく", "持ってく"),
            ["もってく/持ってく/五段カ行"]
        );
        assert_eq!(
            inferred("でていく", "出ていく"),
            [
                "でていく/出ていく/五段カ行",
                "でていく/出ていく/五段カ行促音便"
            ]
        );
        assert_eq!(inferred("えもい", "エモい"), ["えもい/エモい/形容詞"]);
    }

    #[test]
    fn conjugated_forms_are_traced_back() {
        assert_eq!(
            inferred("ぐぐった", "ググった"),
            [
                "ぐぐる/ググる/五段ラ行",
                "ぐぐう/ググう/五段ワ行",
                "ぐぐつ/ググつ/五段タ行"
            ]
        );
        assert_eq!(
            inferred("ぐぐらなかった", "ググらなかった")[0],
            "ぐぐる/ググる/五段ラ行"
        );
        assert_eq!(
            inferred("ぐぐりたい", "ググりたい")[0],
            "ぐぐる/ググる/五段ラ行"
        );
        assert_eq!(inferred("たべた", "食べた"), ["たべる/食べる/一段"]);
        assert_eq!(inferred("よんだ", "読んだ")[0], "よむ/読む/五段マ行");
        assert_eq!(inferred("はなした", "話した")[0], "はなす/話す/五段サ行");
        assert_eq!(
            inferred("えもかった", "エモかった")[0],
            "えもい/エモい/形容詞"
        );
    }

    #[test]
    fn nouns_have_nothing_to_infer() {
        assert!(infer_words("きづき", "気付").is_empty());
        assert!(infer_words("ぎっとはぶ", "GitHub").is_empty());
        // The ending is not written in kana.
        assert!(infer_words("おくる", "贈流").is_empty());
        assert!(infer_words("る", "る").is_empty());
    }

    #[test]
    fn description_shows_forms_that_differ_by_class() {
        let describe =
            |r, s| -> Vec<String> { infer_words(r, s).iter().map(UserWord::describe).collect() };
        assert_eq!(
            describe("おくる", "送る"),
            ["送る（送らない・送った）", "送る（送ない・送た）"]
        );
        assert_eq!(describe("およぐ", "泳ぐ"), ["泳ぐ（泳がない・泳いだ）"]);
        assert_eq!(
            describe("えもい", "エモい"),
            ["エモい（エモくない・エモかった）"]
        );
    }

    #[test]
    fn class_names_round_trip() {
        for class in GODAN.iter().map(|g| g.class).chain([
            WordClass::Noun,
            WordClass::Ichidan,
            WordClass::Adjective,
        ]) {
            assert_eq!(WordClass::from_name(class.name()), Some(class));
        }
    }
}
