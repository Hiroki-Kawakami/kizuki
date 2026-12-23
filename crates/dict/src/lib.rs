/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

mod binary;
mod conjugation;
mod file;
mod history;
mod log;
mod mozc;
mod segmenter;
mod symbols;
mod user;

use std::fmt;

pub use conjugation::{UserWord, WordClass, infer_words};
pub use history::{History, HistoryWord, Usage};
pub use log::{Choice, Conversion, ConversionLog, Record};
pub use mozc::MozcSources;
pub use symbols::Symbol;
pub use user::{UserDictionary, UserEntry, UserIndex};

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Format(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "io: {e}"),
            Error::Format(msg) => write!(f, "format: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word<'a> {
    pub surface: &'a str,
    pub lid: u16,
    pub rid: u16,
    pub cost: i16,
}

#[derive(Clone, Copy)]
struct Entry {
    lid: u16,
    rid: u16,
    cost: i16,
    surface: StrRef,
}

#[derive(Clone, Copy)]
struct StrRef {
    offset: u32,
    len: u32,
}

#[derive(Clone, Copy)]
struct Reading {
    key: StrRef,
    entries_start: u32,
    entries_end: u32,
}

/// Part-of-speech id 0 is BOS/EOS.
pub struct Dictionary {
    pos: Vec<String>,
    connection: Vec<i16>,
    boundary: Vec<u64>,
    strings: String,
    readings: Vec<Reading>,
    entries: Vec<Entry>,
    symbols: Vec<Symbol>,
    symbol_index: symbols::SymbolIndex,
}

impl Dictionary {
    pub fn pos_count(&self) -> usize {
        self.pos.len()
    }

    pub fn pos_feature(&self, id: u16) -> &str {
        &self.pos[id as usize]
    }

    pub fn pos_id(&self, feature: &str) -> Option<u16> {
        self.pos.iter().position(|p| p == feature).map(|i| i as u16)
    }

    pub fn connection_cost(&self, rid: u16, lid: u16) -> i32 {
        self.connection[rid as usize * self.pos.len() + lid as usize] as i32
    }

    /// Whether a phrase boundary falls between a word ending in `rid` and the next word starting in `lid`.
    pub fn is_boundary(&self, rid: u16, lid: u16) -> bool {
        let i = rid as usize * self.pos.len() + lid as usize;
        self.boundary[i / 64] & (1 << (i % 64)) != 0
    }

    pub fn words(&self) -> impl Iterator<Item = (&str, Word<'_>)> {
        self.readings.iter().flat_map(|r| {
            let entries = &self.entries[r.entries_start as usize..r.entries_end as usize];
            entries.iter().map(|e| (self.str(r.key), self.word(e)))
        })
    }

    pub fn lookup(&self, reading: &str) -> impl Iterator<Item = Word<'_>> {
        let range = self
            .readings
            .binary_search_by(|r| self.str(r.key).cmp(reading))
            .map(|i| self.readings[i].entries_start as usize..self.readings[i].entries_end as usize)
            .unwrap_or(0..0);
        self.entries[range].iter().map(|e| self.word(e))
    }

    fn word(&self, e: &Entry) -> Word<'_> {
        Word {
            surface: self.str(e.surface),
            lid: e.lid,
            rid: e.rid,
            cost: e.cost,
        }
    }

    fn str(&self, r: StrRef) -> &str {
        &self.strings[r.offset as usize..(r.offset + r.len) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources() -> MozcSources {
        MozcSources {
            id_def: "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 助詞,格助詞,一般,*,*,*,に\n"
                .into(),
            connection: "3\n0\n10\n20\n30\n40\n50\n60\n70\n80\n".into(),
            segmenter: "* ^助詞 false\n* * true\n".into(),
            dictionaries: vec![
                "かき\t1\t1\t500\t柿\nに\t2\t2\t100\tに\nかき\t1\t1\t300\t牡蠣\n".into(),
                "あ\t1\t1\t1\t亜\tSPELLING_CORRECTION\n".into(),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn mozc_sources_round_trip_through_binary() {
        let dict = Dictionary::from_mozc(&sources()).unwrap();
        let dict = Dictionary::from_bytes(&dict.to_bytes()).unwrap();

        let words: Vec<&str> = dict.lookup("かき").map(|w| w.surface).collect();
        assert_eq!(words, ["牡蠣", "柿"]);
        assert_eq!(dict.lookup("に").next().unwrap().lid, 2);
        assert_eq!(dict.lookup("あ").count(), 0);
        assert_eq!(dict.lookup("か").count(), 0);

        assert_eq!(dict.connection_cost(1, 2), 50);
        assert!(!dict.is_boundary(1, 2));
        assert!(dict.is_boundary(2, 1));
        assert_eq!(dict.pos_id("名詞,一般,*,*,*,*,*"), Some(1));
    }

    #[test]
    fn truncated_binary_is_rejected() {
        let bytes = Dictionary::from_mozc(&sources()).unwrap().to_bytes();
        assert!(Dictionary::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    }
}
