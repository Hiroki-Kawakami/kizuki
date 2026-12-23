/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::fs;
use std::path::Path;

use crate::{Dictionary, Entry, Error, Reading, StrRef, segmenter, symbols};

#[derive(Default)]
pub struct MozcSources {
    pub id_def: String,
    pub connection: String,
    pub segmenter: String,
    pub dictionaries: Vec<String>,
    pub symbols: String,
    pub emoji: String,
    /// CLDR annotations, which give the English names of symbols and emoji.
    pub annotations: Vec<String>,
}

impl MozcSources {
    /// Reads `id.def`, `connection_single_column.txt`, `segmenter.def`, `dictionary*.txt`, `symbol.tsv`,
    /// `emoji_data.tsv` and `annotations*.xml` from `dir`.
    pub fn read_dir(dir: &Path) -> Result<MozcSources, Error> {
        let read_all = |prefix: &str, suffix: &str| -> Result<Vec<String>, Error> {
            let mut names: Vec<String> = fs::read_dir(dir)?
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(prefix) && n.ends_with(suffix))
                .collect();
            names.sort();
            if names.is_empty() {
                return Err(Error::Format(format!(
                    "no {prefix}*{suffix} in {}",
                    dir.display()
                )));
            }
            let texts = names.iter().map(|n| fs::read_to_string(dir.join(n)));
            Ok(texts.collect::<Result<_, _>>()?)
        };
        Ok(MozcSources {
            id_def: fs::read_to_string(dir.join("id.def"))?,
            connection: fs::read_to_string(dir.join("connection_single_column.txt"))?,
            segmenter: fs::read_to_string(dir.join("segmenter.def"))?,
            dictionaries: read_all("dictionary", ".txt")?,
            symbols: fs::read_to_string(dir.join("symbol.tsv"))?,
            emoji: fs::read_to_string(dir.join("emoji_data.tsv"))?,
            annotations: read_all("annotations", ".xml")?,
        })
    }
}

impl Dictionary {
    pub fn from_mozc(src: &MozcSources) -> Result<Dictionary, Error> {
        let pos = parse_id_def(&src.id_def)?;
        let connection = parse_connection(&src.connection, pos.len())?;
        let boundary = segmenter::build_boundary(&pos, &src.segmenter)?;

        let mut rows: Vec<(&str, u16, u16, i16, &str)> = Vec::new();
        for (file, text) in src.dictionaries.iter().enumerate() {
            for (line_no, line) in text.lines().enumerate() {
                if line.is_empty() {
                    continue;
                }
                let f: Vec<&str> = line.split('\t').collect();
                let bad =
                    || Error::Format(format!("dictionary {file} line {}: {line}", line_no + 1));
                if f.len() < 5 {
                    return Err(bad());
                }
                // Spelling corrections are keyed by a misspelled reading.
                if f.len() > 5 {
                    continue;
                }
                let lid: u16 = f[1].parse().map_err(|_| bad())?;
                let rid: u16 = f[2].parse().map_err(|_| bad())?;
                let cost: i16 = f[3].parse().map_err(|_| bad())?;
                if lid as usize >= pos.len() || rid as usize >= pos.len() {
                    return Err(bad());
                }
                rows.push((f[0], lid, rid, cost, f[4]));
            }
        }
        rows.sort_by(|a, b| a.0.cmp(b.0).then(a.3.cmp(&b.3)));

        let mut strings = String::new();
        let mut push = |s: &str| {
            let r = StrRef {
                offset: strings.len() as u32,
                len: s.len() as u32,
            };
            strings.push_str(s);
            r
        };
        let mut readings: Vec<Reading> = Vec::new();
        let mut entries = Vec::with_capacity(rows.len());
        let mut last: Option<&str> = None;
        for (reading, lid, rid, cost, surface) in rows {
            if last != Some(reading) {
                readings.push(Reading {
                    key: push(reading),
                    entries_start: entries.len() as u32,
                    entries_end: entries.len() as u32,
                });
                last = Some(reading);
            }
            entries.push(Entry {
                lid,
                rid,
                cost,
                surface: push(surface),
            });
            readings.last_mut().unwrap().entries_end = entries.len() as u32;
        }

        let symbols = symbols::parse(src);
        Ok(Dictionary {
            pos,
            connection,
            boundary,
            strings,
            readings,
            entries,
            symbol_index: symbols::index(&symbols),
            symbols,
        })
    }
}

fn parse_id_def(text: &str) -> Result<Vec<String>, Error> {
    let mut pos = Vec::new();
    for (line_no, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let bad = || Error::Format(format!("id.def line {}: {line}", line_no + 1));
        let (id, feature) = line.split_once(' ').ok_or_else(bad)?;
        let id: usize = id.parse().map_err(|_| bad())?;
        if id != pos.len() {
            return Err(bad());
        }
        pos.push(feature.to_owned());
    }
    if pos.is_empty() {
        return Err(Error::Format("id.def is empty".into()));
    }
    Ok(pos)
}

fn parse_connection(text: &str, pos_count: usize) -> Result<Vec<i16>, Error> {
    let mut lines = text.lines();
    let size: usize = lines
        .next()
        .and_then(|l| l.trim().parse().ok())
        .ok_or_else(|| Error::Format("connection: missing size".into()))?;
    if size != pos_count {
        return Err(Error::Format(format!(
            "connection: size {size} != pos count {pos_count}"
        )));
    }
    let costs: Vec<i16> = lines
        .map(|l| l.trim().parse::<i16>())
        .collect::<Result<_, _>>()
        .map_err(|e| Error::Format(format!("connection: {e}")))?;
    if costs.len() != size * size {
        return Err(Error::Format(format!(
            "connection: {} values, expected {}",
            costs.len(),
            size * size
        )));
    }
    Ok(costs)
}
