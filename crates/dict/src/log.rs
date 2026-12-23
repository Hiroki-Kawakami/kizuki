/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::fmt::Write;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::file;
use crate::{Error, HistoryWord, UserWord};

/// Months that are kept besides the current one.
const KEPT_MONTHS: u64 = 6;
const WRITE_DELAY: Duration = Duration::from_secs(5);

/// What was typed and how it was converted, for improving the dictionary. One file a month, with one JSON
/// object a line; old files are removed.
pub struct ConversionLog {
    dir: PathBuf,
    state: Mutex<State>,
    now: fn() -> u64,
}

#[derive(Default)]
struct State {
    is_enabled: bool,
    pending: String,
    write_scheduled: bool,
    error: Option<Error>,
}

pub enum Record {
    Conversion(Conversion),
    /// A reading that was committed as something other than a candidate.
    Unconverted {
        reading: String,
        hints: Vec<usize>,
        text: String,
    },
    /// Text that was never meant to be converted.
    Kana {
        text: String,
    },
    /// `text` is what was committed, which may be a conjugated form of `word`.
    Registration {
        word: UserWord,
        text: String,
    },
}

/// Enough to convert the reading again.
pub struct Conversion {
    pub reading: String,
    pub hints: Vec<usize>,
    pub is_ascii: bool,
    pub is_rest: bool,
    pub is_unmarked: bool,
    /// The word before, its part of speech, and the kana between.
    pub previous: Option<HistoryWord>,
    pub previous_pos: u16,
    pub previous_tail: String,
    /// The first ones.
    pub candidates: Vec<Choice>,
    pub selected: usize,
    pub chosen: Choice,
    /// Committed text that was converted again.
    pub replaces: Option<String>,
    /// The candidate chosen for that text before.
    pub corrects: Option<String>,
}

pub struct Choice {
    pub text: String,
    /// How much of the reading it covers.
    pub len: usize,
    /// Lower is better. Does not include the influence of the history.
    pub score: i32,
    pub is_registered: bool,
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}

impl ConversionLog {
    /// Nothing is recorded until it is enabled. Old files are removed regardless.
    pub fn at(dir: &Path) -> ConversionLog {
        ConversionLog::with_clock(dir, now)
    }

    fn with_clock(dir: &Path, now: fn() -> u64) -> ConversionLog {
        let log = ConversionLog {
            dir: dir.to_owned(),
            state: Mutex::default(),
            now,
        };
        log.lock().error = log.remove_old_files().err();
        log
    }

    pub fn set_enabled(&self, is_enabled: bool) {
        self.lock().is_enabled = is_enabled;
    }

    pub fn is_enabled(&self) -> bool {
        self.lock().is_enabled
    }

    /// The failure of an earlier write.
    pub fn take_error(&self) -> Option<Error> {
        self.lock().error.take()
    }

    /// Written in the background a little later.
    pub fn add(self: &Arc<Self>, record: &Record) {
        let state = &mut *self.lock();
        if !state.is_enabled {
            return;
        }
        state.pending.push_str(&to_json(record, (self.now)()));
        state.pending.push('\n');
        if !state.write_scheduled {
            state.write_scheduled = true;
            let log = self.clone();
            thread::spawn(move || {
                thread::sleep(WRITE_DELAY);
                log.flush();
            });
        }
    }

    /// Writes what is still to be written now.
    pub fn flush(&self) {
        let state = &mut *self.lock();
        state.write_scheduled = false;
        let text = std::mem::take(&mut state.pending);
        if text.is_empty() {
            return;
        }
        if let Err(e) = self.append(&text) {
            state.error = Some(e);
        }
    }

    fn append(&self, text: &str) -> Result<(), Error> {
        let month = month_of((self.now)());
        let name = format!("{:04}-{:02}.jsonl", month / 12, month % 12 + 1);
        let path = self.dir.join(name);
        let is_new = !path.exists();
        file::append(&path, text)?;
        if is_new {
            self.remove_old_files()?;
        }
        Ok(())
    }

    fn remove_old_files(&self) -> Result<(), Error> {
        let files = match fs::read_dir(&self.dir) {
            Ok(files) => files,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let current = month_of((self.now)());
        for file in files {
            let file = file?;
            let month = file.file_name().to_str().and_then(parse_name);
            if month.is_some_and(|m| m + KEPT_MONTHS < current) {
                fs::remove_file(file.path())?;
            }
        }
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

/// Months since the year 0, in UTC.
fn month_of(time: u64) -> u64 {
    // Years start in March here, so that a leap day is the last day of one.
    let days = time / 86400 + 719_468;
    let era = days / 146_097;
    let day = days % 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day_of_year + 2) / 153;
    (era * 400 + year) * 12 + month + 2
}

fn parse_name(name: &str) -> Option<u64> {
    let (year, month) = name.strip_suffix(".jsonl")?.split_once('-')?;
    let is_number = |s: &str, len| s.len() == len && s.bytes().all(|b| b.is_ascii_digit());
    if !is_number(year, 4) || !is_number(month, 2) {
        return None;
    }
    let month: u64 = month.parse().ok().filter(|m| (1..=12).contains(m))?;
    Some(year.parse::<u64>().ok()? * 12 + month - 1)
}

fn to_json(record: &Record, time: u64) -> String {
    let mut json = Object::default();
    json.raw("time", time);
    match record {
        Record::Conversion(c) => {
            json.string("type", "conversion");
            json.string("reading", &c.reading);
            json.hints(&c.hints);
            json.flag("ascii", c.is_ascii);
            json.flag("rest", c.is_rest);
            json.flag("unmarked", c.is_unmarked);
            if let Some(word) = &c.previous {
                json.string("previous_reading", &word.reading);
                json.string("previous", &word.surface);
            }
            json.raw("previous_pos", c.previous_pos);
            if !c.previous_tail.is_empty() {
                json.string("previous_tail", &c.previous_tail);
            }
            json.raw("chosen", choice(&c.chosen));
            json.raw("selected", c.selected);
            let candidates: Vec<String> = c.candidates.iter().map(choice).collect();
            json.raw("candidates", format!("[{}]", candidates.join(",")));
            if let Some(text) = &c.replaces {
                json.string("replaces", text);
            }
            if let Some(text) = &c.corrects {
                json.string("corrects", text);
            }
        }
        Record::Unconverted {
            reading,
            hints,
            text,
        } => {
            json.string("type", "unconverted");
            json.string("reading", reading);
            json.hints(hints);
            json.string("text", text);
        }
        Record::Kana { text } => {
            json.string("type", "kana");
            json.string("text", text);
        }
        Record::Registration { word, text } => {
            json.string("type", "registration");
            json.string("reading", &word.reading);
            json.string("word", &word.surface);
            json.string("class", word.class.name());
            json.string("text", text);
        }
    }
    json.finish()
}

fn choice(c: &Choice) -> String {
    let mut json = Object::default();
    json.string("text", &c.text);
    json.raw("length", c.len);
    json.raw("score", c.score);
    json.flag("registered", c.is_registered);
    json.finish()
}

#[derive(Default)]
struct Object(String);

impl Object {
    fn raw(&mut self, name: &str, value: impl std::fmt::Display) {
        let separator = if self.0.is_empty() { '{' } else { ',' };
        let _ = write!(self.0, "{separator}\"{name}\":{value}");
    }

    fn string(&mut self, name: &str, value: &str) {
        let mut text = String::from('"');
        for c in value.chars() {
            match c {
                '"' | '\\' => text.extend(['\\', c]),
                c if c.is_control() => {
                    let _ = write!(text, "\\u{:04x}", c as u32);
                }
                c => text.push(c),
            }
        }
        text.push('"');
        self.raw(name, text);
    }

    fn flag(&mut self, name: &str, value: bool) {
        if value {
            self.raw(name, true);
        }
    }

    fn hints(&mut self, hints: &[usize]) {
        if !hints.is_empty() {
            self.raw("okurigana", format!("{hints:?}"));
        }
    }

    fn finish(mut self) -> String {
        self.0.push('}');
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WordClass;

    const DECEMBER_23_2026: u64 = 1_798_000_000;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kizuki-log-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn kana(text: &str) -> Record {
        Record::Kana { text: text.into() }
    }

    #[test]
    fn months_are_counted_in_utc() {
        let month = |time| (month_of(time) / 12, month_of(time) % 12 + 1);
        assert_eq!(month(0), (1970, 1));
        assert_eq!(month(951_782_399), (2000, 2));
        assert_eq!(month(951_868_799), (2000, 2));
        assert_eq!(month(951_868_800), (2000, 3));
        assert_eq!(month(DECEMBER_23_2026), (2026, 12));
        assert_eq!(month(1_798_761_599), (2026, 12));
        assert_eq!(month(1_798_761_600), (2027, 1));
    }

    #[test]
    fn records_only_while_enabled() {
        let dir = temp_dir("enabled");
        let log = Arc::new(ConversionLog::with_clock(&dir, || DECEMBER_23_2026));
        log.add(&kana("あ"));
        log.set_enabled(true);
        log.add(&kana("い"));
        log.flush();
        log.add(&kana("う"));
        log.set_enabled(false);
        log.add(&kana("え"));
        log.flush();
        let text = fs::read_to_string(dir.join("2026-12.jsonl")).unwrap();
        assert_eq!(
            text,
            "{\"time\":1798000000,\"type\":\"kana\",\"text\":\"い\"}\n\
             {\"time\":1798000000,\"type\":\"kana\",\"text\":\"う\"}\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir.join("2026-12.jsonl")), 0o600);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_files_are_removed() {
        let dir = temp_dir("old");
        fs::create_dir_all(&dir).unwrap();
        let names = [
            "2026-05.jsonl",
            "2026-06.jsonl",
            "2025-12.jsonl",
            "2025-13.jsonl",
            "2025-12.txt",
            "notes.jsonl",
        ];
        for name in names {
            fs::write(dir.join(name), "").unwrap();
        }
        let log = ConversionLog::with_clock(&dir, || DECEMBER_23_2026);
        assert!(log.take_error().is_none());
        let exists: Vec<bool> = names.iter().map(|n| dir.join(n).exists()).collect();
        assert_eq!(exists, [false, true, false, true, true, true]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_write_is_reported() {
        let dir = temp_dir("failed");
        fs::write(&dir, "").unwrap();
        let log = Arc::new(ConversionLog::with_clock(&dir, || DECEMBER_23_2026));
        assert!(log.take_error().is_some());
        log.set_enabled(true);
        log.add(&kana("あ"));
        log.flush();
        assert!(log.take_error().is_some());
        assert!(log.take_error().is_none());
        fs::remove_file(dir).unwrap();
    }

    #[test]
    fn records_are_written_as_json() {
        let choice = |text: &str, score, is_registered| Choice {
            text: text.into(),
            len: 3,
            score,
            is_registered,
        };
        let conversion = Record::Conversion(Conversion {
            reading: "あって".into(),
            hints: vec![1],
            is_ascii: false,
            is_rest: true,
            is_unmarked: false,
            previous: Some(HistoryWord {
                reading: "こたえ".into(),
                surface: "答え".into(),
            }),
            previous_pos: 7,
            previous_tail: "が".into(),
            candidates: vec![choice("会って", 100, true), choice("合って", 200, false)],
            selected: 1,
            chosen: choice("合って", 200, false),
            replaces: Some("会って。".into()),
            corrects: Some("会って".into()),
        });
        assert_eq!(
            to_json(&conversion, 5),
            "{\"time\":5,\"type\":\"conversion\",\"reading\":\"あって\",\"okurigana\":[1],\
             \"rest\":true,\"previous_reading\":\"こたえ\",\"previous\":\"答え\",\
             \"previous_pos\":7,\"previous_tail\":\"が\",\
             \"chosen\":{\"text\":\"合って\",\"length\":3,\"score\":200},\"selected\":1,\
             \"candidates\":[{\"text\":\"会って\",\"length\":3,\"score\":100,\"registered\":true},\
             {\"text\":\"合って\",\"length\":3,\"score\":200}],\
             \"replaces\":\"会って。\",\"corrects\":\"会って\"}"
        );
        let unconverted = Record::Unconverted {
            reading: "a\"\\\n".into(),
            hints: Vec::new(),
            text: "ａ".into(),
        };
        assert_eq!(
            to_json(&unconverted, 5),
            r#"{"time":5,"type":"unconverted","reading":"a\"\\\u000a","text":"ａ"}"#
        );
        let registration = Record::Registration {
            word: UserWord {
                reading: "ぐぐる".into(),
                surface: "ググる".into(),
                class: WordClass::Noun,
            },
            text: "ググる".into(),
        };
        assert!(to_json(&registration, 5).contains("\"word\":\"ググる\",\"class\":\"名詞\""));
    }
}
