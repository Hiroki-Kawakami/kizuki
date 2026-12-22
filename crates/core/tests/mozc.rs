/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::path::PathBuf;
use std::sync::Arc;

use kizuki_core::{Converter, Dictionary};
use kizuki_dict::MozcSources;

fn converter() -> Option<Converter> {
    let Some(dir) = std::env::var_os("KIZUKI_MOZC_DIR") else {
        eprintln!("KIZUKI_MOZC_DIR is not set; skipping");
        return None;
    };
    let src = MozcSources::read_dir(&PathBuf::from(dir)).unwrap();
    Some(Converter::new(Arc::new(
        Dictionary::from_mozc(&src).unwrap(),
    )))
}

fn convert(conv: &Converter, input: &str) -> Vec<(String, usize)> {
    let mut reading = Vec::new();
    let mut hints = Vec::new();
    for c in input.chars() {
        if c == '*' {
            hints.push(reading.len());
        } else {
            reading.push(c);
        }
    }
    conv.convert(&reading, &hints)
        .into_iter()
        .map(|c| (c.surface, c.len))
        .collect()
}

#[test]
fn mozc_dictionary() {
    let Some(conv) = converter() else { return };

    let c = convert(&conv, "あって");
    let top: Vec<&str> = c.iter().take(6).map(|(s, _)| s.as_str()).collect();
    assert!(
        top.contains(&"合って") && top.contains(&"会って"),
        "{top:?}"
    );
    assert!(c.iter().all(|(s, _)| s != "当って"));

    let c = convert(&conv, "あ*って");
    assert!(c.iter().all(|(s, len)| s != "あって" && *len == 3));

    assert_eq!(convert(&conv, "か*く")[0].0, "書く");
    assert_eq!(convert(&conv, "よういする")[0].0, "用意する");
    assert_eq!(
        convert(&conv, "きょうはいいてんきです")[0],
        ("今日は".into(), 4)
    );

    let c = convert(&conv, "しぜんげんごしょりそうち");
    assert_eq!(c[0], ("自然言語処理装置".into(), 12));
    assert_eq!(c[1], ("自然言語処理".into(), 9));
}
