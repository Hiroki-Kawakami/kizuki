/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

#[rustfmt::skip]
const TABLE: &[(&str, &str)] = &[
    ("a", "あ"), ("i", "い"), ("u", "う"), ("e", "え"), ("o", "お"),
    ("ka", "か"), ("ki", "き"), ("ku", "く"), ("ke", "け"), ("ko", "こ"),
    ("kya", "きゃ"), ("kyi", "きぃ"), ("kyu", "きゅ"), ("kye", "きぇ"), ("kyo", "きょ"),
    ("ga", "が"), ("gi", "ぎ"), ("gu", "ぐ"), ("ge", "げ"), ("go", "ご"),
    ("gya", "ぎゃ"), ("gyi", "ぎぃ"), ("gyu", "ぎゅ"), ("gye", "ぎぇ"), ("gyo", "ぎょ"),
    ("sa", "さ"), ("si", "し"), ("shi", "し"), ("su", "す"), ("se", "せ"), ("so", "そ"),
    ("sya", "しゃ"), ("syu", "しゅ"), ("sye", "しぇ"), ("syo", "しょ"),
    ("sha", "しゃ"), ("shu", "しゅ"), ("she", "しぇ"), ("sho", "しょ"),
    ("za", "ざ"), ("zi", "じ"), ("zu", "ず"), ("ze", "ぜ"), ("zo", "ぞ"),
    ("zya", "じゃ"), ("zyu", "じゅ"), ("zye", "じぇ"), ("zyo", "じょ"),
    ("ja", "じゃ"), ("ji", "じ"), ("ju", "じゅ"), ("je", "じぇ"), ("jo", "じょ"),
    ("jya", "じゃ"), ("jyu", "じゅ"), ("jye", "じぇ"), ("jyo", "じょ"),
    ("ta", "た"), ("ti", "ち"), ("chi", "ち"), ("tu", "つ"), ("tsu", "つ"), ("te", "て"), ("to", "と"),
    ("tya", "ちゃ"), ("tyu", "ちゅ"), ("tye", "ちぇ"), ("tyo", "ちょ"),
    ("cha", "ちゃ"), ("chu", "ちゅ"), ("che", "ちぇ"), ("cho", "ちょ"),
    ("cya", "ちゃ"), ("cyu", "ちゅ"), ("cye", "ちぇ"), ("cyo", "ちょ"),
    ("tsa", "つぁ"), ("tsi", "つぃ"), ("tse", "つぇ"), ("tso", "つぉ"),
    ("tha", "てゃ"), ("thi", "てぃ"), ("thu", "てゅ"), ("the", "てぇ"), ("tho", "てょ"),
    ("twu", "とぅ"),
    ("da", "だ"), ("di", "ぢ"), ("du", "づ"), ("de", "で"), ("do", "ど"),
    ("dya", "ぢゃ"), ("dyu", "ぢゅ"), ("dye", "ぢぇ"), ("dyo", "ぢょ"),
    ("dha", "でゃ"), ("dhi", "でぃ"), ("dhu", "でゅ"), ("dhe", "でぇ"), ("dho", "でょ"),
    ("dwu", "どぅ"),
    ("na", "な"), ("ni", "に"), ("nu", "ぬ"), ("ne", "ね"), ("no", "の"),
    ("nya", "にゃ"), ("nyi", "にぃ"), ("nyu", "にゅ"), ("nye", "にぇ"), ("nyo", "にょ"),
    ("nn", "ん"), ("n'", "ん"), ("xn", "ん"),
    ("ha", "は"), ("hi", "ひ"), ("hu", "ふ"), ("fu", "ふ"), ("he", "へ"), ("ho", "ほ"),
    ("hya", "ひゃ"), ("hyi", "ひぃ"), ("hyu", "ひゅ"), ("hye", "ひぇ"), ("hyo", "ひょ"),
    ("fa", "ふぁ"), ("fi", "ふぃ"), ("fe", "ふぇ"), ("fo", "ふぉ"), ("fyu", "ふゅ"),
    ("ba", "ば"), ("bi", "び"), ("bu", "ぶ"), ("be", "べ"), ("bo", "ぼ"),
    ("bya", "びゃ"), ("byi", "びぃ"), ("byu", "びゅ"), ("bye", "びぇ"), ("byo", "びょ"),
    ("pa", "ぱ"), ("pi", "ぴ"), ("pu", "ぷ"), ("pe", "ぺ"), ("po", "ぽ"),
    ("pya", "ぴゃ"), ("pyi", "ぴぃ"), ("pyu", "ぴゅ"), ("pye", "ぴぇ"), ("pyo", "ぴょ"),
    ("ma", "ま"), ("mi", "み"), ("mu", "む"), ("me", "め"), ("mo", "も"),
    ("mya", "みゃ"), ("myi", "みぃ"), ("myu", "みゅ"), ("mye", "みぇ"), ("myo", "みょ"),
    ("ya", "や"), ("yu", "ゆ"), ("ye", "いぇ"), ("yo", "よ"),
    ("ra", "ら"), ("ri", "り"), ("ru", "る"), ("re", "れ"), ("ro", "ろ"),
    ("rya", "りゃ"), ("ryi", "りぃ"), ("ryu", "りゅ"), ("rye", "りぇ"), ("ryo", "りょ"),
    ("wa", "わ"), ("wi", "うぃ"), ("we", "うぇ"), ("wo", "を"), ("wyi", "ゐ"), ("wye", "ゑ"),
    ("va", "ゔぁ"), ("vi", "ゔぃ"), ("vu", "ゔ"), ("ve", "ゔぇ"), ("vo", "ゔぉ"),
    ("xa", "ぁ"), ("xi", "ぃ"), ("xu", "ぅ"), ("xe", "ぇ"), ("xo", "ぉ"),
    ("la", "ぁ"), ("li", "ぃ"), ("lu", "ぅ"), ("le", "ぇ"), ("lo", "ぉ"),
    ("xya", "ゃ"), ("xyu", "ゅ"), ("xyo", "ょ"), ("lya", "ゃ"), ("lyu", "ゅ"), ("lyo", "ょ"),
    ("xtu", "っ"), ("xtsu", "っ"), ("ltu", "っ"), ("ltsu", "っ"),
    ("xwa", "ゎ"), ("lwa", "ゎ"), ("xka", "ゕ"), ("xke", "ゖ"),
    (",", "、"), (".", "。"), ("-", "ー"), ("[", "「"), ("]", "」"), ("!", "！"), ("?", "？"),
    ("zh", "←"), ("zj", "↓"), ("zk", "↑"), ("zl", "→"),
    ("z.", "…"), ("z,", "‥"), ("z/", "・"), ("z-", "〜"), ("z[", "『"), ("z]", "』"),
];

const VOWELS: &str = "aiueo";

#[derive(Default)]
pub struct Romaji {
    pending: String,
}

impl Romaji {
    pub fn accepts(c: char) -> bool {
        c.is_ascii_lowercase()
            || c == '\''
            || TABLE.iter().any(|(k, _)| k.len() == 1 && k.starts_with(c))
    }

    /// Whether `c` belongs to a sequence that has already begun.
    pub fn continues(&self, c: char) -> bool {
        !self.pending.is_empty()
            && TABLE.iter().any(|(k, _)| {
                k.strip_prefix(self.pending.as_str())
                    .is_some_and(|rest| rest.starts_with(c))
            })
    }

    pub fn pending(&self) -> &str {
        &self.pending
    }

    /// Returns the kana completed by `c`. Characters that cannot start any sequence are returned as they are.
    pub fn push(&mut self, c: char) -> String {
        self.pending.push(c);
        let mut out = String::new();
        while !self.pending.is_empty() {
            let exact = lookup(&self.pending);
            let longer = TABLE
                .iter()
                .any(|(k, _)| k.len() > self.pending.len() && k.starts_with(&self.pending));
            if longer {
                break;
            }
            if let Some(kana) = exact {
                out.push_str(kana);
                self.pending.clear();
                break;
            }
            let mut chars = self.pending.chars();
            let first = chars.next().unwrap();
            let second = chars.next();
            if first == 'n' && second.is_some() {
                out.push('ん');
            } else if second == Some(first) && !VOWELS.contains(first) {
                out.push('っ');
            } else {
                out.push(first);
            }
            self.pending.remove(0);
        }
        out
    }

    /// Ends the pending sequence: a lone `n` becomes ん, anything else incomplete is dropped.
    pub fn flush(&mut self) -> String {
        let out = match lookup(&self.pending) {
            Some(kana) => kana.to_owned(),
            None if self.pending == "n" => "ん".to_owned(),
            None => String::new(),
        };
        self.pending.clear();
        out
    }

    pub fn pop(&mut self) -> bool {
        self.pending.pop().is_some()
    }

    /// Takes letters that did not become kana back from the end of `text` if they can still begin some,
    /// unless a sequence is pending. Returns whether there were any.
    pub fn resume(&mut self, text: &mut Vec<char>) -> bool {
        if !self.pending.is_empty() {
            return false;
        }
        let letters = text.iter().rev().take_while(|c| c.is_ascii_lowercase());
        let first = text.len() - letters.count();
        for start in first..text.len() {
            let letters: String = text[start..].iter().collect();
            let begins_kana = TABLE
                .iter()
                .any(|(k, _)| k.len() > letters.len() && k.starts_with(&letters));
            if begins_kana && lookup(&letters).is_none() {
                text.truncate(start);
                self.pending = letters;
                return true;
            }
        }
        false
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

fn lookup(romaji: &str) -> Option<&'static str> {
    TABLE.iter().find(|(k, _)| *k == romaji).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert(input: &str) -> (String, String) {
        let mut r = Romaji::default();
        let out: String = input.chars().map(|c| r.push(c)).collect();
        (out, r.pending().to_owned())
    }

    #[test]
    fn converts_romaji() {
        assert_eq!(convert("kanji"), ("かんじ".into(), "".into()));
        assert_eq!(convert("shinnyuu"), ("しんゆう".into(), "".into()));
        assert_eq!(convert("shin'yuu"), ("しんゆう".into(), "".into()));
        assert_eq!(convert("kitte"), ("きって".into(), "".into()));
        assert_eq!(convert("kyouha,"), ("きょうは、".into(), "".into()));
        assert_eq!(convert("kon"), ("こ".into(), "n".into()));
        assert_eq!(convert("tsu"), ("つ".into(), "".into()));
        assert_eq!(convert("koohii-"), ("こおひいー".into(), "".into()));
        assert_eq!(
            convert("zhzjzkzlz.z,z/z-z[z]za"),
            ("←↓↑→…‥・〜『』ざ".into(), "".into())
        );
    }

    #[test]
    fn flush_completes_lone_n_only() {
        let mut r = Romaji::default();
        r.push('n');
        assert_eq!(r.flush(), "ん");
        r.push('k');
        assert_eq!(r.flush(), "");
        assert_eq!(r.pending(), "");
    }
}
