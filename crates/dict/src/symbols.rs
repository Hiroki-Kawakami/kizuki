/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::collections::HashMap;

use crate::{Dictionary, MozcSources};

const VARIATION_SELECTOR: char = '\u{fe0f}';

/// A symbol or an emoji.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub surface: String,
    /// Empty when unknown.
    pub name: String,
    /// Readings and English names in lower case.
    pub keys: Vec<String>,
}

pub(crate) type SymbolIndex = HashMap<String, Vec<u32>>;

pub(crate) fn index(symbols: &[Symbol]) -> SymbolIndex {
    let mut index = SymbolIndex::new();
    for (i, symbol) in symbols.iter().enumerate() {
        for key in &symbol.keys {
            index.entry(key.clone()).or_default().push(i as u32);
        }
    }
    index
}

impl Dictionary {
    pub fn symbols(&self) -> &[Symbol] {
        &self.symbols
    }

    /// Symbols that have exactly this reading or English name.
    pub fn symbols_for(&self, key: &str) -> impl Iterator<Item = &Symbol> {
        let found = self.symbol_index.get(&key.to_lowercase());
        found
            .into_iter()
            .flatten()
            .map(|&i| &self.symbols[i as usize])
    }

    /// Symbols with a reading or an English name containing any of `parts`: exact matches first, then
    /// those starting with it.
    pub fn search_symbols(&self, parts: &[&str]) -> Vec<&Symbol> {
        let distance = |key: &str, part: &str| match key.find(part)? {
            0 if key.len() == part.len() => Some(0),
            0 => Some(1),
            _ => Some(2),
        };
        let mut found: Vec<(i32, &Symbol)> = self
            .symbols
            .iter()
            .filter_map(|s| {
                let keys = s.keys.iter();
                let best = keys
                    .flat_map(|key| parts.iter().filter_map(move |part| distance(key, part)))
                    .min()?;
                Some((best, s))
            })
            .collect();
        found.sort_by_key(|(distance, _)| *distance);
        found.into_iter().map(|(_, s)| s).collect()
    }
}

pub(crate) fn parse(src: &MozcSources) -> Vec<Symbol> {
    let annotations = parse_annotations(&src.annotations);
    let mut symbols: Vec<Symbol> = Vec::new();
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut add = |surface: &str, readings: &str, name: &str| {
        let i = *known.entry(surface.to_owned()).or_insert_with(|| {
            let bare = surface.replace(VARIATION_SELECTOR, "");
            let annotation = annotations.get(bare.as_str());
            let english_name = annotation.map_or("", |a| &a.name);
            symbols.push(Symbol {
                surface: surface.to_owned(),
                name: if name.is_empty() { english_name } else { name }.to_owned(),
                keys: annotation.map_or(Vec::new(), |a| a.keys.clone()),
            });
            symbols.len() - 1
        });
        let symbol = &mut symbols[i];
        for reading in readings.split([' ', '\u{3000}']).filter(|r| !r.is_empty()) {
            let reading = reading.to_lowercase();
            if !symbol.keys.contains(&reading) {
                symbol.keys.push(reading);
            }
        }
    };

    for line in src.symbols.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        let [_, surface, readings, description, rest @ ..] = &f[..] else {
            continue;
        };
        if surface.chars().any(is_hentaigana) {
            continue;
        }
        let detail = rest.first().copied().unwrap_or("");
        add(
            surface,
            readings,
            if detail.is_empty() {
                description
            } else {
                detail
            },
        );
    }
    for line in src.emoji.lines().filter(|l| !l.starts_with("# ")) {
        let f: Vec<&str> = line.split('\t').collect();
        if let [_, surface, readings, ..] = f[..] {
            add(surface, readings, "");
        }
    }
    symbols
}

/// Few fonts have these.
fn is_hentaigana(c: char) -> bool {
    ('\u{1b000}'..='\u{1b12f}').contains(&c)
}

#[derive(Default)]
struct Annotation {
    name: String,
    keys: Vec<String>,
}

fn parse_annotations(files: &[String]) -> HashMap<String, Annotation> {
    let mut annotations: HashMap<String, Annotation> = HashMap::new();
    for line in files.iter().flat_map(|text| text.lines()) {
        let element = line.trim().strip_prefix("<annotation cp=\"");
        let Some((attributes, text)) = element
            .and_then(|e| e.strip_suffix("</annotation>"))
            .and_then(|e| e.split_once('>'))
        else {
            continue;
        };
        let Some((cp, attributes)) = attributes.split_once('"') else {
            continue;
        };
        let annotation = annotations.entry(unescape(cp)).or_default();
        let text = unescape(text);
        if attributes.contains("type=\"tts\"") {
            annotation.name = text.clone();
        }
        for key in text.split(" | ").map(str::to_lowercase) {
            if !annotation.keys.contains(&key) {
                annotation.keys.push(key);
            }
        }
    }
    annotations
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict() -> Dictionary {
        let src = MozcSources {
            id_def: "0 BOS/EOS,*,*,*,*,*,*\n".into(),
            connection: "1\n0\n".into(),
            segmenter: "* * true\n".into(),
            symbols: "POS\tCHAR\tReading\tdescription\tadditional\n\
                記号\t♥\tはーと とらんぷ\t記号\tハート\n\
                # comment\n\
                記号\t＆\tあんど\tアンパサンド\n\
                記号\t𛀀\tえ\t変体仮名\n"
                .into(),
            emoji: "# comment\n2764 FE0F\t❤️\tはーと\t\t絵文字\t\tE0.6\n".into(),
            annotations: vec![
                "<annotation cp=\"❤\">heart | Love</annotation>\n\
                 <annotation cp=\"❤\" type=\"tts\">red heart</annotation>\n\
                 <annotation cp=\"&amp;\">and</annotation>\n"
                    .into(),
            ],
            ..Default::default()
        };
        let dict = Dictionary::from_mozc(&src).unwrap();
        Dictionary::from_bytes(&dict.to_bytes()).unwrap()
    }

    fn surfaces<'a>(symbols: impl IntoIterator<Item = &'a Symbol>) -> Vec<&'a str> {
        symbols.into_iter().map(|s| s.surface.as_str()).collect()
    }

    #[test]
    fn symbols_are_found_by_reading_and_english_name() {
        let dict = dict();
        assert_eq!(surfaces(dict.symbols()), ["♥", "＆", "❤️"]);
        assert_eq!(surfaces(dict.symbols_for("はーと")), ["♥", "❤️"]);
        assert_eq!(surfaces(dict.symbols_for("LOVE")), ["❤️"]);
        assert_eq!(dict.symbols_for("は").count(), 0);
        assert_eq!(dict.symbols()[0].name, "ハート");
        assert_eq!(dict.symbols()[1].name, "アンパサンド");
        assert_eq!(dict.symbols()[2].name, "red heart");
    }

    #[test]
    fn search_prefers_closer_matches() {
        let dict = dict();
        assert_eq!(surfaces(dict.search_symbols(&["ear"])), ["❤️"]);
        assert_eq!(surfaces(dict.search_symbols(&["ど", "love"])), ["❤️", "＆"]);
        assert!(dict.search_symbols(&["zzz"]).is_empty());
    }
}
