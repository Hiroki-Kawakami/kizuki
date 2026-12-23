/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

pub fn to_katakana(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ぁ'..='ゖ' | 'ゝ' | 'ゞ' => char::from_u32(c as u32 + 0x60).unwrap(),
            _ => c,
        })
        .collect()
}

pub fn to_hiragana(c: char) -> char {
    match c {
        'ァ'..='ヶ' | 'ヽ' | 'ヾ' => char::from_u32(c as u32 - 0x60).unwrap(),
        _ => c,
    }
}

pub fn to_fullwidth(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '!'..='~' => char::from_u32(c as u32 + 0xfee0).unwrap(),
            ' ' => '\u{3000}',
            _ => c,
        })
        .collect()
}

pub fn to_halfwidth_katakana(s: &str) -> String {
    #[rustfmt::skip]
    const ROWS: &[(&str, &str)] = &[
        ("アイウエオ", "ｱｲｳｴｵ"), ("カキクケコ", "ｶｷｸｹｺ"), ("サシスセソ", "ｻｼｽｾｿ"),
        ("タチツテト", "ﾀﾁﾂﾃﾄ"), ("ナニヌネノ", "ﾅﾆﾇﾈﾉ"), ("ハヒフヘホ", "ﾊﾋﾌﾍﾎ"),
        ("マミムメモ", "ﾏﾐﾑﾒﾓ"), ("ヤユヨ", "ﾔﾕﾖ"), ("ラリルレロ", "ﾗﾘﾙﾚﾛ"),
        ("ワヲンヮヰヱヵヶ", "ﾜｦﾝﾜｲｴｶｹ"), ("ァィゥェォッャュョ", "ｧｨｩｪｫｯｬｭｮ"),
        ("ー、。「」・", "ｰ､｡｢｣･"),
    ];
    let lookup = |c: char| {
        ROWS.iter()
            .find_map(|(wide, narrow)| narrow.chars().nth(wide.chars().position(|w| w == c)?))
    };
    let mut out = String::new();
    for c in to_katakana(s).chars() {
        // In Unicode a voiced kana is one or two code points after the plain one.
        let before = |n| char::from_u32(c as u32 - n).unwrap();
        let (plain, mark) = match c {
            'ヴ' => ('ウ', "ﾞ"),
            'ガ' | 'ギ' | 'グ' | 'ゲ' | 'ゴ' | 'ザ' | 'ジ' | 'ズ' | 'ゼ' | 'ゾ' | 'ダ' | 'ヂ'
            | 'ヅ' | 'デ' | 'ド' | 'バ' | 'ビ' | 'ブ' | 'ベ' | 'ボ' => (before(1), "ﾞ"),
            'パ' | 'ピ' | 'プ' | 'ペ' | 'ポ' => (before(2), "ﾟ"),
            _ => (c, ""),
        };
        out.push(lookup(plain).unwrap_or(plain));
        out.push_str(mark);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_width() {
        assert_eq!(to_fullwidth("File~1!"), "Ｆｉｌｅ～１！");
        assert_eq!(
            to_halfwidth_katakana("がっこう、ぱーてぃーゔぉ→漢"),
            "ｶﾞｯｺｳ､ﾊﾟｰﾃｨｰｳﾞｫ→漢"
        );
    }

    #[test]
    fn converts_between_hiragana_and_katakana() {
        assert_eq!(to_katakana("ゔぁいおりん、ー"), "ヴァイオリン、ー");
        assert_eq!(to_hiragana('ヴ'), 'ゔ');
        assert_eq!(to_hiragana('会'), '会');
    }
}
