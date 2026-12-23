/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::Error;
use crate::file::{self, Stamp};

const HEADER: &str = "# reading<TAB>word<TAB>previous reading<TAB>previous word<TAB>uses<TAB>last used (days since 1970-01-01)<TAB>boost\n";
/// Days in which the weight of a use falls to 1/e.
const DECAY_DAYS: f64 = 60.0;
/// Entries that weigh less are dropped.
const MIN_WEIGHT: f64 = 0.05;
const SAVE_DELAY: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct HistoryWord {
    pub reading: String,
    pub surface: String,
}

/// How often words were used, by themselves and after a particular word. Only totals are kept, sorted
/// by reading, so that the file does not tell the order in which they were typed.
pub struct History {
    path: Option<PathBuf>,
    state: Mutex<State>,
    today: fn() -> u32,
}

#[derive(Default)]
struct State {
    stamp: Option<Stamp>,
    entries: BTreeMap<Key, Usage>,
    save_scheduled: bool,
    error: Option<Error>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    word: HistoryWord,
    previous: Option<HistoryWord>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    count: f64,
    day: u32,
    boost: i32,
}

impl Usage {
    fn weight(&self, today: u32) -> f64 {
        self.count * (-f64::from(today.saturating_sub(self.day)) / DECAY_DAYS).exp()
    }
}

fn today() -> u32 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| (d.as_secs() / 86400) as u32)
}

impl History {
    pub fn in_memory() -> History {
        History {
            path: None,
            state: Mutex::default(),
            today,
        }
    }

    /// The file is read by `refresh` and created once something has been used.
    pub fn at(path: &Path) -> History {
        History {
            path: Some(path.to_owned()),
            ..History::in_memory()
        }
    }

    /// Rereads the file if it was changed or removed by someone else. Also reports the failure of an
    /// earlier save.
    pub fn refresh(&self) -> Result<(), Error> {
        let state = &mut *self.lock();
        self.reload_if_changed(state)?;
        state.error.take().map_or(Ok(()), Err)
    }

    /// The number of uses, where older ones count less.
    pub fn weight(&self, word: &HistoryWord, previous: Option<&HistoryWord>) -> f64 {
        let usage = self.usage(word, previous);
        usage.map_or(0.0, |u| u.weight((self.today)()))
    }

    pub fn boost(&self, word: &HistoryWord, previous: Option<&HistoryWord>) -> i32 {
        self.usage(word, previous).map_or(0, |u| u.boost)
    }

    /// Words used with `reading`, last used first by day and then most used first.
    pub fn recent(&self, reading: &str) -> Vec<String> {
        let today = (self.today)();
        let state = self.lock();
        let mut words: Vec<(u32, f64, &str)> = state
            .entries
            .iter()
            .filter(|(k, _)| k.word.reading == reading && k.previous.is_none())
            .map(|(k, u)| (u.day, u.weight(today), k.word.surface.as_str()))
            .collect();
        words.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
        words.into_iter().map(|(_, _, s)| s.to_owned()).collect()
    }

    /// Has no effect on a word that has not been used.
    pub fn set_boost(&self, word: &HistoryWord, previous: Option<&HistoryWord>, boost: i32) {
        if let Some(usage) = self.lock().entries.get_mut(&key(word, previous)) {
            usage.boost = boost;
        }
    }

    /// Saves in the background a little later.
    pub fn add_use(self: &Arc<Self>, word: &HistoryWord, previous: Option<&HistoryWord>) {
        let is_plain =
            |w: &HistoryWord| !format!("{}{}", w.reading, w.surface).contains(['\t', '\n', '\r']);
        if !is_plain(word) || !previous.is_none_or(is_plain) {
            return;
        }
        let today = (self.today)();
        let state = &mut *self.lock();
        let usage = state.entries.entry(key(word, previous)).or_default();
        usage.count = usage.weight(today) + 1.0;
        usage.day = today;
        self.schedule_save(state);
    }

    /// Puts back what `usage` returned earlier.
    pub fn restore(
        self: &Arc<Self>,
        word: &HistoryWord,
        previous: Option<&HistoryWord>,
        usage: Option<Usage>,
    ) {
        let state = &mut *self.lock();
        match usage {
            Some(usage) => state.entries.insert(key(word, previous), usage),
            None => state.entries.remove(&key(word, previous)),
        };
        self.schedule_save(state);
    }

    fn schedule_save(self: &Arc<Self>, state: &mut State) {
        if self.path.is_some() && !state.save_scheduled {
            state.save_scheduled = true;
            let history = self.clone();
            thread::spawn(move || {
                thread::sleep(SAVE_DELAY);
                history.save();
            });
        }
    }

    fn save(&self) {
        let state = &mut *self.lock();
        state.save_scheduled = false;
        if let Err(e) = self.save_locked(state) {
            state.error = Some(e);
        }
    }

    fn save_locked(&self, state: &mut State) -> Result<(), Error> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if self.reload_if_changed(state)? {
            return Ok(());
        }
        self.drop_unused(state);
        let mut text = HEADER.to_owned();
        for (key, usage) in &state.entries {
            let previous = key.previous.as_ref();
            let _ = writeln!(
                text,
                "{}\t{}\t{}\t{}\t{:.3}\t{}\t{}",
                key.word.reading,
                key.word.surface,
                previous.map_or("", |w| &w.reading),
                previous.map_or("", |w| &w.surface),
                usage.count,
                usage.day,
                usage.boost
            );
        }
        file::replace(path, &text, true)?;
        state.stamp = file::stamp(path)?;
        Ok(())
    }

    fn reload_if_changed(&self, state: &mut State) -> Result<bool, Error> {
        let Some(path) = &self.path else {
            return Ok(false);
        };
        let stamp = file::stamp(path)?;
        if stamp == state.stamp {
            return Ok(false);
        }
        state.stamp = stamp;
        state.entries.clear();
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
        };
        let mut bad = Vec::new();
        for (i, line) in text.lines().enumerate() {
            if line.is_empty() || line.starts_with("# ") {
                continue;
            }
            match parse_line(line) {
                Some((key, usage)) => {
                    state.entries.insert(key, usage);
                }
                None => bad.push((i + 1).to_string()),
            }
        }
        self.drop_unused(state);
        if bad.is_empty() {
            Ok(true)
        } else {
            Err(Error::Format(format!(
                "{}: skipped line {}",
                path.display(),
                bad.join(", ")
            )))
        }
    }

    fn drop_unused(&self, state: &mut State) {
        let today = (self.today)();
        state.entries.retain(|_, u| u.weight(today) >= MIN_WEIGHT);
    }

    pub fn usage(&self, word: &HistoryWord, previous: Option<&HistoryWord>) -> Option<Usage> {
        self.lock().entries.get(&key(word, previous)).copied()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

fn key(word: &HistoryWord, previous: Option<&HistoryWord>) -> Key {
    Key {
        word: word.clone(),
        previous: previous.cloned(),
    }
}

fn parse_line(line: &str) -> Option<(Key, Usage)> {
    let fields: Vec<&str> = line.split('\t').collect();
    let [
        reading,
        surface,
        previous_reading,
        previous,
        count,
        day,
        boost,
    ] = fields[..]
    else {
        return None;
    };
    let word = |reading: &str, surface: &str| HistoryWord {
        reading: reading.to_owned(),
        surface: surface.to_owned(),
    };
    let usage = Usage {
        count: count.parse().ok().filter(|c: &f64| c.is_finite())?,
        day: day.parse().ok()?,
        boost: boost.parse().ok()?,
    };
    let key = Key {
        word: word(reading, surface),
        previous: (!previous.is_empty()).then(|| word(previous_reading, previous)),
    };
    Some((key, usage))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(reading: &str, surface: &str) -> HistoryWord {
        HistoryWord {
            reading: reading.into(),
            surface: surface.into(),
        }
    }

    fn on_day(path: &Path, today: fn() -> u32) -> Arc<History> {
        Arc::new(History {
            today,
            ..History::at(path)
        })
    }

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kizuki-history-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("history.tsv")
    }

    fn remove(path: &Path) {
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn uses_fade_and_are_dropped() {
        let path = temp_path("fade");
        let (rain, fall) = (word("あめ", "雨"), word("ふ", "降"));
        let history = on_day(&path, || 1000);
        history.add_use(&fall, None);
        history.add_use(&fall, None);
        history.add_use(&fall, Some(&rain));
        history.set_boost(&fall, None, 252);
        assert_eq!(history.weight(&fall, None), 2.0);
        assert_eq!(history.weight(&fall, Some(&rain)), 1.0);
        history.save();

        let later = on_day(&path, || 1060);
        later.refresh().unwrap();
        assert!((later.weight(&fall, None) - 2.0 / 1f64.exp()).abs() < 1e-3);
        assert_eq!(later.boost(&fall, None), 252);

        // A single use lasts for about six months.
        let later = on_day(&path, || 1179);
        later.refresh().unwrap();
        assert!(later.weight(&fall, Some(&rain)) > 0.0);
        let later = on_day(&path, || 1180);
        later.refresh().unwrap();
        assert_eq!(later.weight(&fall, Some(&rain)), 0.0);
        assert!(later.weight(&fall, None) > 0.0);
        later.add_use(&rain, None);
        later.save();
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 3, "{text}");
        remove(&path);
    }

    #[test]
    fn order_of_use_is_not_saved() {
        let save = |name, words: &[&HistoryWord]| {
            let path = temp_path(name);
            let history = on_day(&path, || 1000);
            words.iter().for_each(|w| history.add_use(w, None));
            history.save();
            let text = fs::read_to_string(&path).unwrap();
            remove(&path);
            text
        };
        let (a, b) = (word("あめ", "雨"), word("ふ", "降"));
        assert_eq!(save("order1", &[&a, &b]), save("order2", &[&b, &a]));
    }

    #[test]
    fn removing_the_file_forgets_everything() {
        let path = temp_path("remove");
        let history = on_day(&path, || 1000);
        let rain = word("あめ", "雨");
        history.add_use(&rain, None);
        history.save();
        history.add_use(&rain, None);
        fs::remove_file(&path).unwrap();
        history.save();
        assert!(!path.exists());
        assert_eq!(history.weight(&rain, None), 0.0);
        history.add_use(&rain, None);
        history.save();
        assert!(path.exists());
        remove(&path);
    }

    #[test]
    fn bad_lines_are_skipped_and_save_failures_reported() {
        let path = temp_path("bad");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            "x\nあめ\t雨\t\t\t2.0\t1000\t0\nあめ\t雨\t\t\tNaN\t1000\t0\n",
        )
        .unwrap();
        let history = on_day(&path, || 1000);
        let error = history.refresh().unwrap_err().to_string();
        assert!(error.ends_with("skipped line 1, 3"), "{error}");
        assert_eq!(history.weight(&word("あめ", "雨"), None), 2.0);

        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        history.save();
        assert!(history.refresh().is_err());
        remove(&path);
    }

    #[cfg(unix)]
    #[test]
    fn file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_path("private");
        let history = on_day(&path, || 1000);
        history.add_use(&word("あめ", "雨"), None);
        history.save();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        remove(&path);
    }
}
