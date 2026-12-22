/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use crate::{Dictionary, Error, UserWord, WordClass};

const HEADER: &str =
    "# reading<TAB>word in dictionary form<TAB>class (名詞, 五段ラ行, 一段, 形容詞, ...)\n";

/// Words registered by the user, kept in a text file that can also be edited by hand.
pub struct UserDictionary {
    dict: Arc<Dictionary>,
    path: Option<PathBuf>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    stamp: Option<(SystemTime, u64)>,
    words: Vec<UserWord>,
    /// Words that could not be written to the file.
    unsaved: Vec<UserWord>,
    index: Arc<UserIndex>,
}

/// Conjugated forms by reading, most recently registered first.
pub type UserIndex = HashMap<String, Vec<UserEntry>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserEntry {
    pub surface: String,
    pub pos: u16,
    pub is_dictionary_form: bool,
}

impl UserDictionary {
    /// Keeps words in memory only.
    pub fn in_memory(dict: Arc<Dictionary>) -> UserDictionary {
        UserDictionary {
            dict,
            path: None,
            state: Mutex::default(),
        }
    }

    /// The file is read by `refresh` and created by the first `add`.
    pub fn at(dict: Arc<Dictionary>, path: &Path) -> UserDictionary {
        UserDictionary {
            path: Some(path.to_owned()),
            ..UserDictionary::in_memory(dict)
        }
    }

    pub fn dictionary(&self) -> &Arc<Dictionary> {
        &self.dict
    }

    pub fn index(&self) -> Arc<UserIndex> {
        self.lock().index.clone()
    }

    /// Rereads the file if it has changed. Lines that cannot be used are skipped and reported once.
    pub fn refresh(&self) -> Result<(), Error> {
        self.refresh_locked(&mut self.lock())
    }

    /// Replaces words with the same reading and surface, whatever their class.
    /// The word is usable even when saving it fails.
    pub fn add(&self, word: UserWord) -> Result<(), Error> {
        if word.conjugate().is_none() || format_line(&word).is_none() {
            return Err(Error::Format(format!("cannot register {word:?}")));
        }
        let state = &mut *self.lock();
        let saved = match &self.path {
            Some(path) => save(path, &word),
            None => Ok(()),
        };
        state.words.retain(|w| !w.is_same_entry(&word));
        state.unsaved.retain(|w| !w.is_same_entry(&word));
        if saved.is_ok() && self.path.is_some() {
            return self.refresh_locked(state);
        }
        state.unsaved.push(word);
        self.rebuild(state);
        saved
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    fn refresh_locked(&self, state: &mut State) -> Result<(), Error> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let stamp = match fs::metadata(path) {
            Ok(m) => Some((m.modified()?, m.len())),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if stamp == state.stamp {
            return Ok(());
        }
        state.stamp = stamp;
        let text = match stamp {
            Some(_) => fs::read_to_string(path)?,
            None => String::new(),
        };
        let mut bad = Vec::new();
        state.words.clear();
        for (i, line) in text.lines().enumerate() {
            if line.is_empty() || is_comment(line) {
                continue;
            }
            match parse_line(line) {
                Some(word) => state.words.push(word),
                None => bad.push((i + 1).to_string()),
            }
        }
        self.rebuild(state);
        if bad.is_empty() {
            Ok(())
        } else {
            Err(Error::Format(format!(
                "{}: skipped line {}",
                path.display(),
                bad.join(", ")
            )))
        }
    }

    fn rebuild(&self, state: &mut State) {
        let mut index = UserIndex::new();
        for word in state.words.iter().chain(&state.unsaved).rev() {
            for form in word.conjugate().into_iter().flatten() {
                let Some(pos) = self.dict.pos_id(&form.feature) else {
                    continue;
                };
                let entry = UserEntry {
                    surface: form.surface,
                    pos,
                    is_dictionary_form: form.is_dictionary_form,
                };
                let entries = index.entry(form.reading).or_default();
                if !entries.contains(&entry) {
                    entries.push(entry);
                }
            }
        }
        state.index = Arc::new(index);
    }
}

impl UserWord {
    fn is_same_entry(&self, other: &UserWord) -> bool {
        self.reading == other.reading && self.surface == other.surface
    }
}

fn is_comment(line: &str) -> bool {
    line.starts_with("# ")
}

fn parse_line(line: &str) -> Option<UserWord> {
    let fields: Vec<&str> = line.split('\t').collect();
    let [reading, surface, class] = fields[..] else {
        return None;
    };
    let word = UserWord {
        reading: reading.to_owned(),
        surface: surface.to_owned(),
        class: WordClass::from_name(class.trim_end())?,
    };
    word.conjugate().is_some().then_some(word)
}

fn format_line(word: &UserWord) -> Option<String> {
    let line = format!("{}\t{}\t{}", word.reading, word.surface, word.class.name());
    (!line.contains(['\n', '\r']) && parse_line(&line).as_ref() == Some(word)).then_some(line)
}

fn save(path: &Path, word: &UserWord) -> Result<(), Error> {
    let old = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let is_replaced = |line: &str| {
        !is_comment(line)
            && parse_line(line.trim_end_matches(['\r', '\n']))
                .is_some_and(|w| w.is_same_entry(word))
    };
    let mut text: String = old
        .split_inclusive('\n')
        .filter(|line| !is_replaced(line))
        .collect();
    if old.is_empty() {
        text.push_str(HEADER);
    } else if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format_line(word).unwrap_or_default());
    text.push('\n');

    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Renaming keeps the old words if writing is interrupted, but would replace a symbolic link.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let temporary = target.with_extension("tmp");
    fs::write(&temporary, text)?;
    if let Ok(metadata) = fs::metadata(&target) {
        fs::set_permissions(&temporary, metadata.permissions())?;
    }
    fs::rename(&temporary, &target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MozcSources;

    fn dict() -> Arc<Dictionary> {
        let src = MozcSources {
            id_def: "0 BOS/EOS,*,*,*,*,*,*\n1 名詞,一般,*,*,*,*,*\n2 動詞,自立,*,*,五段動詞,連用タ接続,*\n3 動詞,自立,*,*,五段動詞,基本形,*\n".into(),
            connection: format!("4\n{}", "0\n".repeat(16)),
            segmenter: "* * true\n".into(),
            dictionaries: vec!["か\t1\t1\t1\t蚊\n".into()],
        };
        Arc::new(Dictionary::from_mozc(&src).unwrap())
    }

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kizuki-user-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("sub").join("user-dictionary.tsv")
    }

    fn word(reading: &str, surface: &str, class: WordClass) -> UserWord {
        UserWord {
            reading: reading.into(),
            surface: surface.into(),
            class,
        }
    }

    fn surfaces(user: &UserDictionary, reading: &str) -> Vec<String> {
        let index = user.index();
        let entries = index.get(reading).into_iter().flatten();
        entries.map(|e| e.surface.clone()).collect()
    }

    #[test]
    fn added_words_are_saved_and_conjugated() {
        let path = temp_path("add");
        let user = UserDictionary::at(dict(), &path);
        user.refresh().unwrap();
        user.add(word("ぐぐる", "ググる", WordClass::GodanRa))
            .unwrap();
        user.add(word("きづき", "気付", WordClass::Noun)).unwrap();
        user.add(word("きづき", "築", WordClass::Noun)).unwrap();
        assert_eq!(surfaces(&user, "ぐぐっ"), ["ググっ"]);
        assert_eq!(surfaces(&user, "きづき"), ["築", "気付"]);

        let reopened = UserDictionary::at(dict(), &path);
        reopened.refresh().unwrap();
        assert_eq!(reopened.index(), user.index());
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn hand_edits_are_picked_up_and_bad_lines_skipped() {
        let path = temp_path("edit");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "きづき\t気付\t名詞").unwrap();
        let user = UserDictionary::at(dict(), &path);
        user.refresh().unwrap();
        user.add(word("か", "科", WordClass::Noun)).unwrap();
        assert_eq!(surfaces(&user, "きづき"), ["気付"]);
        assert_eq!(surfaces(&user, "か"), ["科"]);

        fs::write(
            &path,
            "# c\nかか\t可\n\nぐぐ\tググ\t五段ラ行\nかか\t花華\t名詞\n",
        )
        .unwrap();
        let error = user.refresh().unwrap_err().to_string();
        assert!(error.ends_with("skipped line 2, 4"), "{error}");
        assert_eq!(surfaces(&user, "かか"), ["花華"]);
        assert!(surfaces(&user, "きづき").is_empty());
        user.refresh().unwrap();

        fs::remove_file(&path).unwrap();
        user.refresh().unwrap();
        assert!(user.index().is_empty());
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn adding_a_word_again_replaces_it() {
        let path = temp_path("again");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let kept = "# きづき\t気付\t名詞\nbroken\n\nきづき\t築\t名詞\n";
        let old = "おくる\t送る\t名詞\r\nおくる\t送る\t一段\n";
        fs::write(&path, format!("{old}{kept}おくる\t送る\t五段ラ行")).unwrap();
        let user = UserDictionary::at(dict(), &path);
        let _ = user.refresh();
        let _ = user.add(word("おくる", "送る", WordClass::GodanRa));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{kept}おくる\t送る\t五段ラ行\n")
        );

        let _ = user.add(word("きづき", "気付", WordClass::Noun));
        let _ = user.add(word("きづき", "築", WordClass::Noun));
        assert_eq!(surfaces(&user, "きづき"), ["築", "気付"]);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_linked() {
        let path = temp_path("link");
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        let real = dir.join("real.tsv");
        fs::write(&real, "").unwrap();
        std::os::unix::fs::symlink(&real, &path).unwrap();
        let user = UserDictionary::at(dict(), &path);
        user.add(word("きづき", "気付", WordClass::Noun)).unwrap();
        assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
        assert!(fs::read_to_string(&real).unwrap().contains("気付"));
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn words_stay_usable_when_saving_fails() {
        let path = temp_path("fail");
        fs::create_dir_all(&path).unwrap();
        let user = UserDictionary::at(dict(), &path);
        assert!(user.add(word("きづき", "気付", WordClass::Noun)).is_err());
        assert!(user.add(word("きづき", "気付", WordClass::Noun)).is_err());
        assert_eq!(surfaces(&user, "きづき"), ["気付"]);
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn words_that_would_corrupt_the_file_are_rejected() {
        let user = UserDictionary::in_memory(dict());
        assert!(user.add(word("あ", "a\tb", WordClass::Noun)).is_err());
        assert!(user.add(word("あ", "a\nb", WordClass::Noun)).is_err());
        assert!(user.add(word("あ", "", WordClass::Noun)).is_err());
        assert!(user.index().is_empty());
    }
}
