/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use kizuki_core::{Config, Context, Converter, Dictionary, Engine, Key, Output, Start};
use kizuki_dict::MozcSources;

const USAGE: &str = "\
usage:
  kizuki dict build [--mozc <dir>] <out>   build a dictionary from Mozc data (default dir: $KIZUKI_MOZC_DIR)
  kizuki convert <dict>                    read kana per line (`*` marks okurigana) and list candidates
  kizuki keys <dict>                       read key sequences per line and show the IME output
                                           (space is Space; <enter> <esc> <bs> <up> <down> <kana> <eisu>)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["dict", "build", "--mozc", dir, out] => build(Path::new(dir), Path::new(out)),
        ["dict", "build", out] => match std::env::var_os("KIZUKI_MOZC_DIR") {
            Some(dir) => build(&PathBuf::from(dir), Path::new(out)),
            None => Err("KIZUKI_MOZC_DIR is not set; pass --mozc <dir>".into()),
        },
        ["convert", dict] => load(dict).and_then(convert),
        ["keys", dict] => load(dict).and_then(keys),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kizuki: {e}");
            ExitCode::FAILURE
        }
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn build(dir: &Path, out: &Path) -> Result<()> {
    let start = Instant::now();
    let dict = Dictionary::from_mozc(&MozcSources::read_dir(dir)?)?;
    dict.save(out)?;
    eprintln!("built {} in {:.1?}", out.display(), start.elapsed());
    Ok(())
}

fn load(path: &str) -> Result<Arc<Dictionary>> {
    let start = Instant::now();
    let dict = Dictionary::load(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    eprintln!("loaded {path} in {:.1?}", start.elapsed());
    Ok(Arc::new(dict))
}

fn convert(dict: Arc<Dictionary>) -> Result<()> {
    let converter = Converter::new(dict);
    for line in prompt_lines() {
        let mut reading = Vec::new();
        let mut hints = Vec::new();
        for c in line?.trim().chars() {
            if c == '*' {
                hints.push(reading.len());
            } else {
                reading.push(c);
            }
        }
        let start = Instant::now();
        let candidates = converter.convert(&reading, &hints, Start::Marked, &Context::default());
        println!("{} candidates in {:.1?}", candidates.len(), start.elapsed());
        for (i, c) in candidates.iter().enumerate() {
            let words: Vec<String> = c
                .words
                .iter()
                .map(|w| {
                    let pos = converter.dictionary().pos_feature(w.lid);
                    format!("{}/{}[{} {}]", w.reading, w.surface, w.cost, pos)
                })
                .collect();
            println!(
                "{:>3} {} (len {}, cost {})  {}",
                i + 1,
                c.surface,
                c.len,
                c.cost,
                words.join(" + ")
            );
        }
    }
    Ok(())
}

fn keys(dict: Arc<Dictionary>) -> Result<()> {
    let mut engine = Engine::new(dict, Config::default());
    for line in prompt_lines() {
        let line = line?;
        let mut committed = String::new();
        let mut last = None;
        for key in parse_keys(&line)? {
            let out = engine.handle(key.into());
            committed.push_str(&out.commit);
            last = Some(out);
        }
        if let Some(out) = last {
            print_output(&committed, &out);
        }
    }
    Ok(())
}

fn parse_keys(line: &str) -> Result<Vec<Key>> {
    let mut keys = Vec::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            keys.push(match &rest[1..end] {
                "enter" => Key::Enter,
                "esc" => Key::Escape,
                "bs" => Key::Backspace,
                "up" => Key::Up,
                "down" => Key::Down,
                "left" => Key::Left,
                "right" => Key::Right,
                "kana" => Key::Kana,
                "eisu" => Key::Eisu,
                other => return Err(format!("unknown key <{other}>").into()),
            });
            rest = &rest[end + 1..];
            continue;
        }
        keys.push(if c == ' ' { Key::Space } else { Key::Char(c) });
        rest = &rest[c.len_utf8()..];
    }
    Ok(keys)
}

fn print_output(committed: &str, out: &Output) {
    let preedit: String = out.preedit.iter().map(|s| s.text.as_str()).collect();
    println!("commit: {committed}");
    println!("preedit: {preedit}");
    println!("mode: {:?}", out.mode);
    if let Some(list) = &out.candidates {
        for (i, (key, text)) in list.items.iter().enumerate() {
            let mark = if i == list.selected { '>' } else { ' ' };
            println!("{mark} {key}: {text}");
        }
        println!("  ({}/{})", list.position + 1, list.total);
    }
}

fn prompt_lines() -> impl Iterator<Item = io::Result<String>> {
    let stdin = io::stdin();
    std::iter::from_fn(move || {
        print!("> ");
        io::stdout().flush().ok();
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => Some(Ok(line.trim_end_matches('\n').to_owned())),
            Err(e) => Some(Err(e)),
        }
    })
}
