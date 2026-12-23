/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

mod convert;
mod engine;
mod kana;
mod palette;
mod ranking;
mod reading;
mod romaji;
mod undo;

#[cfg(test)]
mod tests;

pub use convert::{Candidate, Converter, Start, Word};
pub use engine::{
    CandidateList, Config, Engine, Key, KeyEvent, Mode, Modifiers, Output, PreeditSegment,
    SegmentKind,
};
pub use kizuki_dict::{ConversionLog, Dictionary, History, UserDictionary};
pub use ranking::{Context, Learned};
