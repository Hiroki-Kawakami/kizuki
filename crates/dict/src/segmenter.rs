/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use crate::Error;

/// Rules that come before the given ones, which split some compound verbs such as 食べ|始める. That does
/// for converting whole sentences, but only the first phrase is converted here.
const OWN_RULES: &str = "^動詞,*,*,*,*,連用形 ^動詞,非自立 false\n";

/// Builds the phrase boundary bitset (index `rid * n + lid`) from Mozc `segmenter.def` rules.
/// The first rule whose patterns match both sides decides; pairs no rule matches are boundaries.
pub(crate) fn build_boundary(pos: &[String], rules: &str) -> Result<Vec<u64>, Error> {
    let n = pos.len();
    let mut boundary = vec![0u64; (n * n).div_ceil(64)];
    let mut decided = vec![0u64; boundary.len()];

    let own = OWN_RULES.lines().enumerate();
    for (line_no, line) in own.chain(rules.lines().enumerate()) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [left, right, result] = fields[..] else {
            return Err(Error::Format(format!(
                "segmenter line {}: expected 3 fields",
                line_no + 1
            )));
        };
        let result = match result.to_ascii_lowercase().as_str() {
            "true" => true,
            "false" => false,
            _ => {
                return Err(Error::Format(format!(
                    "segmenter line {}: bad result {result}",
                    line_no + 1
                )));
            }
        };
        let left = Pattern::parse(left);
        let right = Pattern::parse(right);
        let rids: Vec<usize> = (0..n).filter(|&i| left.matches(&pos[i])).collect();
        let lids: Vec<usize> = (0..n).filter(|&i| right.matches(&pos[i])).collect();
        for &rid in &rids {
            for &lid in &lids {
                let i = rid * n + lid;
                let bit = 1u64 << (i % 64);
                if decided[i / 64] & bit == 0 {
                    decided[i / 64] |= bit;
                    if result {
                        boundary[i / 64] |= bit;
                    }
                }
            }
        }
    }

    for i in 0..n * n {
        let bit = 1u64 << (i % 64);
        if decided[i / 64] & bit == 0 {
            boundary[i / 64] |= bit;
        }
    }
    Ok(boundary)
}

/// A `segmenter.def` pattern: comma-separated feature fields where `*` is any non-empty field and
/// `(a|b)` is an alternation. Like Mozc's generator, it matches a prefix of the feature unless it ends in `$`.
struct Pattern {
    fields: Vec<Option<Vec<String>>>,
    anchored_end: bool,
}

impl Pattern {
    fn parse(src: &str) -> Pattern {
        let src = src.strip_prefix('^').unwrap_or(src);
        let (src, anchored_end) = match src.strip_suffix('$') {
            Some(s) => (s, true),
            None => (src, false),
        };
        let fields = src
            .split(',')
            .map(|f| {
                if f == "*" {
                    None
                } else if let Some(inner) = f.strip_prefix('(').and_then(|f| f.strip_suffix(')')) {
                    Some(inner.split('|').map(str::to_owned).collect())
                } else {
                    Some(vec![f.to_owned()])
                }
            })
            .collect();
        Pattern {
            fields,
            anchored_end,
        }
    }

    fn matches(&self, feature: &str) -> bool {
        let target: Vec<&str> = feature.split(',').collect();
        let last = self.fields.len() - 1;
        for (i, field) in self.fields.iter().enumerate() {
            let Some(value) = target.get(i) else {
                return false;
            };
            let prefix_only = i == last && !self.anchored_end;
            let ok = match field {
                None => !value.is_empty(),
                Some(alts) if prefix_only => alts.iter().any(|a| value.starts_with(a.as_str())),
                Some(alts) => alts.iter().any(|a| a == value),
            };
            if !ok {
                return false;
            }
        }
        !self.anchored_end || target.len() == self.fields.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pattern_matches_prefix_unless_anchored() {
        assert!(Pattern::parse("名詞").matches("名詞,一般,*,*,*,*,*"));
        assert!(Pattern::parse("^名詞,数").matches("名詞,数,*,*,*,*,*"));
        assert!(!Pattern::parse("名詞").matches("助動詞,*,*,*,*,*,*"));
        assert!(
            Pattern::parse("動詞,*,*,*,*,*,(あう|合う)")
                .matches("動詞,非自立,*,*,五段・ワ行促音便,基本形,合う")
        );
        assert!(Pattern::parse("助詞,*,*,*,*,*,(ヲ|ニ)$").matches("助詞,格助詞,一般,*,*,*,ニ"));
        assert!(!Pattern::parse("助詞,*,*,*,*,*,(ヲ|ニ)$").matches("助詞,格助詞,一般,*,*,*,ニテ"));
        assert!(Pattern::parse("^名詞,(一般|サ変接続)").matches("名詞,サ変接続,*,*,*,*,*"));
        assert!(!Pattern::parse("^名詞,(一般|サ変接続),*").matches("名詞,固有名詞,*,*,*,*,*"));
        assert!(Pattern::parse("連体詞,").matches("連体詞,*,*,*,*,*,*"));
    }

    #[test]
    fn compound_verbs_are_not_split() {
        let pos: Vec<String> = [
            "動詞,自立,*,*,一段,連用形,*",
            "動詞,自立,*,*,一段,基本形,*",
            "動詞,非自立,*,*,一段,基本形,始める",
        ]
        .map(str::to_owned)
        .into();
        let boundary = build_boundary(&pos, "* * true\n").unwrap();
        let get = |r: usize, l: usize| boundary[0] & (1 << (r * 3 + l)) != 0;
        assert!(!get(0, 2));
        assert!(get(0, 1));
        assert!(get(1, 2));
    }

    #[test]
    fn first_matching_rule_wins() {
        let pos: Vec<String> = ["BOS/EOS", "名詞,一般", "助詞,格助詞"]
            .map(str::to_owned)
            .into();
        let rules = "* ^助詞 false\n名詞 名詞 true\n* * true\n";
        let boundary = build_boundary(&pos, rules).unwrap();
        let get = |r: usize, l: usize| boundary[(r * 3 + l) / 64] & (1 << ((r * 3 + l) % 64)) != 0;
        assert!(!get(1, 2));
        assert!(get(1, 1));
        assert!(get(2, 1));
    }
}
