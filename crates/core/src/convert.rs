/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use kizuki_dict::{Dictionary, History, UserDictionary, UserIndex};

use crate::kana;
use crate::ranking::Context;

const MAX_WORD_LEN: usize = 16;
pub(crate) const UNKNOWN_COST: i32 = 20000;
/// User words cost this much less than the cheapest dictionary word of the same reading, or than
/// `USER_COST` when there is none.
const USER_BONUS: i32 = 1000;
const USER_COST: i32 = 5000;
/// For a word that starts in kanji right at a hint, where okurigana was expected.
const HINT_KANJI_AFTER_COST: i32 = 10000;
/// For a word whose kanji ends before the hint rather than at it.
const HINT_EARLY_KANJI_COST: i32 = 3000;
/// Keeps candidates with kanji after a hint below the others unless the user chose otherwise.
const KANJI_AFTER_HINT_SCORE: i32 = 30000;
/// Costs of nouns tell nothing about how common they are together, so a single word of the same reading
/// is preferred unless it is worse by this much.
const COMPOUND_SCORE: i32 = 1000;
/// The same for compounds with a number, which are usually typed with digits instead.
const NUMBER_COMPOUND_SCORE: i32 = 10000;
/// For the whole reading in hiragana or katakana, which can be committed without converting. Most words in
/// kanji come before it and most senseless combinations after it.
const KANA_SCORE: i32 = 3000;
/// Words worse than a compound by more than this are not listed next to it.
const MAX_WORD_BEHIND_COMPOUND: i32 = 6000;
const MAX_CANDIDATES: usize = 64;
const MAX_POPS: usize = 20000;
pub(crate) const BOS_EOS: u16 = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub surface: String,
    /// Number of reading characters this candidate covers, counted from the start.
    pub len: usize,
    pub cost: i32,
    pub words: Vec<Word>,
    /// Orders candidates before what the user chose earlier is considered; lower is better.
    pub(crate) score: i32,
    /// Always listed first, as the user registered it for this very reading.
    pub(crate) registered: bool,
    /// Symbols of one reading share a score.
    pub(crate) symbol: bool,
    /// Consists of several nouns in a row.
    pub(crate) compound: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub reading: String,
    pub surface: String,
    pub lid: u16,
    pub rid: u16,
    pub cost: i32,
}

pub struct Converter {
    dict: Arc<Dictionary>,
    user: Arc<UserDictionary>,
    history: Arc<History>,
    noun: Vec<bool>,
    number: Vec<bool>,
    unknown_pos: u16,
    symbol_pos: u16,
}

struct Node {
    start: usize,
    end: usize,
    lid: u16,
    rid: u16,
    cost: i32,
    surface: String,
}

struct Lattice {
    nodes: Vec<Node>,
    starting_at: Vec<Vec<usize>>,
    ending_at: Vec<Vec<usize>>,
}

struct Link {
    node: usize,
    next: Option<Rc<Link>>,
}

struct State {
    priority: i32,
    g: i32,
    node: usize,
    next: Option<Rc<Link>>,
}

impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == std::cmp::Ordering::Equal
    }
}

impl Eq for State {}

impl PartialOrd for State {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for State {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.priority, self.g, self.node).cmp(&(other.priority, other.g, other.node))
    }
}

impl Converter {
    pub fn new(dict: Arc<Dictionary>) -> Converter {
        let user = UserDictionary::in_memory(dict);
        Converter::with_user_data(Arc::new(user), Arc::new(History::in_memory()))
    }

    pub fn with_user_data(user: Arc<UserDictionary>, history: Arc<History>) -> Converter {
        let dict = user.dictionary().clone();
        let pos_starting_with = |prefixes: &[&str]| -> Vec<bool> {
            (0..dict.pos_count())
                .map(|i| dict.pos_feature(i as u16))
                .map(|feature| prefixes.iter().any(|p| feature.starts_with(p)))
                .collect()
        };
        let noun = pos_starting_with(&["名詞"]);
        let number = pos_starting_with(&["名詞,数"]);
        let unknown_pos = dict.pos_id("名詞,一般,*,*,*,*,*").unwrap_or(BOS_EOS);
        let symbol_pos = dict.pos_id("記号,一般,*,*,*,*,*").unwrap_or(BOS_EOS);
        Converter {
            symbol_pos,
            dict,
            user,
            history,
            noun,
            number,
            unknown_pos,
        }
    }

    pub fn dictionary(&self) -> &Dictionary {
        &self.dict
    }

    pub fn user_dictionary(&self) -> &UserDictionary {
        &self.user
    }

    pub fn history(&self) -> &Arc<History> {
        &self.history
    }

    /// Candidates for the first phrase of `reading`, best first. When the phrase is a run of nouns, the
    /// first candidates convert the whole run, together or as a single word, and the rest cover its
    /// leading noun.
    /// User words read exactly as `reading` in their dictionary form come before everything else.
    /// Each position in `hints` is where okurigana begins, less than the length of `reading`. Candidates
    /// with only kana after it come first, and among them kanji ending right there is preferred.
    /// `is_rest` tells that the phrases before `reading` were converted, so that it may well be kana.
    pub fn convert(
        &self,
        reading: &[char],
        hints: &[usize],
        is_rest: bool,
        context: &Context,
    ) -> Vec<Candidate> {
        let n = reading.len();
        if n == 0 {
            return Vec::new();
        }
        let left_rid = self.left_rid(context);
        let user = self.user.index();
        let lat = self.build_lattice(reading, hints, &user);
        let mut candidates = self.exact_user_words(&lat, reading, &user);
        let mut seen: HashSet<(String, usize)> = HashSet::new();
        candidates.retain(|c| seen.insert((c.surface.clone(), c.len)));
        let registered = candidates.len();
        let best = self.paths(&lat, left_rid, n, BOS_EOS, |_, _| true).next();
        let Some((best, _)) = best else {
            let surface: String = reading.iter().collect();
            if seen.insert((surface.clone(), n)) {
                candidates.push(Candidate {
                    surface,
                    len: n,
                    cost: 0,
                    words: Vec::new(),
                    score: 0,
                    registered: false,
                    symbol: false,
                    compound: false,
                });
            }
            return candidates;
        };

        let node = |i: usize| &lat.nodes[best[i]];
        let phrase_last = (0..best.len() - 1)
            .find(|&i| self.is_hard_boundary(node(i), node(i + 1)))
            .unwrap_or(best.len() - 1);
        let junction =
            (0..phrase_last).find(|&i| self.dict.is_boundary(node(i).rid, node(i + 1).lid));

        match junction {
            Some(i) => {
                let compound = &best[..=phrase_last];
                let right_lid = best
                    .get(phrase_last + 1)
                    .map_or(BOS_EOS, |&b| lat.nodes[b].lid);
                let cost = self.path_cost(&lat, compound, left_rid, right_lid);
                let mut c = self.candidate(&lat, reading, compound, cost);
                c.compound = true;
                c.score += if compound
                    .iter()
                    .any(|&id| self.number[lat.nodes[id].lid as usize])
                {
                    NUMBER_COMPOUND_SCORE
                } else {
                    COMPOUND_SCORE
                };
                if seen.insert((c.surface.clone(), c.len)) {
                    candidates.push(c);
                }
                let end = node(phrase_last).end;
                let nodes = compound.iter().map(|&id| &lat.nodes[id]);
                let nouns_end = nodes
                    .rev()
                    .find(|node| self.noun[node.lid as usize])
                    .map(|node| node.end);
                let strict = |a: &Node, b: &Node| !self.dict.is_boundary(a.rid, b.lid);
                let words = self
                    .paths(&lat, left_rid, end, right_lid, strict)
                    .take_while(|(_, c)| *c <= cost + MAX_WORD_BEHIND_COMPOUND)
                    .filter(|(path, _)| Some(lat.nodes[path[0]].end) == nouns_end);
                for (path, cost) in words {
                    let c = self.candidate(&lat, reading, &path, cost);
                    if seen.insert((c.surface.clone(), c.len)) {
                        candidates.push(c);
                    }
                }
                self.collect(
                    &lat,
                    reading,
                    left_rid,
                    node(i).end,
                    node(i + 1).lid,
                    &mut seen,
                    &mut candidates,
                );
            }
            None => {
                let right_lid = best
                    .get(phrase_last + 1)
                    .map_or(BOS_EOS, |&b| lat.nodes[b].lid);
                self.collect(
                    &lat,
                    reading,
                    left_rid,
                    node(phrase_last).end,
                    right_lid,
                    &mut seen,
                    &mut candidates,
                );
            }
        }
        let mut others = candidates.split_off(registered);
        let hiragana: String = reading.iter().collect();
        let katakana = kana::to_katakana(&hiragana);
        for c in others.iter_mut() {
            if !is_rest && (c.surface == hiragana || c.surface == katakana) {
                c.score += KANA_SCORE;
            }
            if has_kanji_after_hint(c, hints) {
                c.score += KANJI_AFTER_HINT_SCORE;
            }
        }
        others.sort_by_key(|c| has_kanji_after_hint(c, hints));
        // Conversions of a whole run of nouns are not ranked against its leading noun.
        let len = others.first().map_or(n, |c| c.len);
        let mut shorter = others.split_off(others.iter().take_while(|c| c.len == len).count());
        if hints.is_empty() && len == n {
            let words = others.iter().filter(|c| c.words.len() == 1);
            let after_words = words.map(|c| c.score).max();
            let score = after_words.unwrap_or(others.first().map_or(0, |c| c.score));
            for symbol in self.symbol_candidates(&hiragana) {
                if seen.insert((symbol.surface.clone(), n)) {
                    others.push(Candidate { score, ..symbol });
                }
            }
        }
        self.rank(&mut others, context);
        self.rank(&mut shorter, context);
        candidates.append(&mut others);
        candidates.append(&mut shorter);
        candidates
    }

    /// Candidates for `reading` typed in ASCII, best first. There is always one.
    pub fn convert_ascii(&self, reading: &str, context: &Context) -> Vec<Candidate> {
        let word = |surface: &str, lid: u16, rid: u16| Candidate {
            surface: surface.to_owned(),
            len: reading.chars().count(),
            cost: 0,
            words: vec![Word {
                reading: reading.to_owned(),
                surface: surface.to_owned(),
                lid,
                rid,
                cost: 0,
            }],
            score: 0,
            registered: false,
            symbol: false,
            compound: false,
        };
        let user = self.user.index();
        let mut candidates: Vec<Candidate> = user
            .get(reading)
            .into_iter()
            .flatten()
            .filter(|e| e.is_dictionary_form)
            .map(|e| Candidate {
                registered: true,
                ..word(&e.surface, e.pos, e.pos)
            })
            .collect();
        let dict_words = self.dict.lookup(reading);
        candidates.extend(dict_words.map(|w| word(w.surface, w.lid, w.rid)));
        candidates.extend(self.symbol_candidates(reading));
        for text in [kana::to_fullwidth(reading), reading.to_owned()] {
            candidates.push(word(&text, self.unknown_pos, self.unknown_pos));
        }
        let mut seen = HashSet::new();
        candidates.retain(|c| seen.insert(c.surface.clone()));
        let registered = candidates.iter().filter(|c| c.registered).count();
        let first_symbol = candidates.iter().position(|c| c.symbol);
        for (i, c) in candidates.iter_mut().enumerate() {
            c.score = first_symbol.filter(|_| c.symbol).unwrap_or(i) as i32;
        }
        self.rank(&mut candidates[registered..], context);
        candidates
    }

    fn symbol_candidates(&self, reading: &str) -> impl Iterator<Item = Candidate> {
        self.dict.symbols_for(reading).map(move |s| Candidate {
            surface: s.surface.clone(),
            len: reading.chars().count(),
            cost: 0,
            words: vec![Word {
                reading: reading.to_owned(),
                surface: s.surface.clone(),
                lid: self.symbol_pos,
                rid: self.symbol_pos,
                cost: 0,
            }],
            score: 0,
            registered: false,
            symbol: true,
            compound: false,
        })
    }

    fn exact_user_words(
        &self,
        lat: &Lattice,
        reading: &[char],
        user: &UserIndex,
    ) -> Vec<Candidate> {
        let key: String = reading.iter().collect();
        user.get(&key)
            .into_iter()
            .flatten()
            .filter(|e| e.is_dictionary_form)
            .filter_map(|e| {
                let id = lat.starting_at[0].iter().copied().find(|&id| {
                    let node = &lat.nodes[id];
                    node.end == reading.len() && node.lid == e.pos && node.surface == e.surface
                })?;
                let cost = self.path_cost(lat, &[id], BOS_EOS, BOS_EOS);
                Some(Candidate {
                    registered: true,
                    ..self.candidate(lat, reading, &[id], cost)
                })
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn collect(
        &self,
        lat: &Lattice,
        reading: &[char],
        left_rid: u16,
        end: usize,
        right_lid: u16,
        seen: &mut HashSet<(String, usize)>,
        out: &mut Vec<Candidate>,
    ) {
        let strict = |a: &Node, b: &Node| !self.dict.is_boundary(a.rid, b.lid);
        for (path, cost) in self.paths(lat, left_rid, end, right_lid, strict) {
            let c = self.candidate(lat, reading, &path, cost);
            if seen.insert((c.surface.clone(), c.len)) {
                out.push(c);
                if out.len() >= MAX_CANDIDATES {
                    break;
                }
            }
        }
    }

    fn is_hard_boundary(&self, a: &Node, b: &Node) -> bool {
        self.dict.is_boundary(a.rid, b.lid)
            && !(self.noun[a.rid as usize] && self.noun[b.lid as usize])
    }

    fn build_lattice(&self, reading: &[char], hints: &[usize], user: &UserIndex) -> Lattice {
        let n = reading.len();
        let mut lat = Lattice {
            nodes: Vec::new(),
            starting_at: vec![Vec::new(); n + 1],
            ending_at: vec![Vec::new(); n + 1],
        };
        let add = |lat: &mut Lattice, node: Node| {
            let id = lat.nodes.len();
            lat.starting_at[node.start].push(id);
            lat.ending_at[node.end].push(id);
            lat.nodes.push(node);
        };
        for start in 0..n {
            let mut key = String::new();
            // User words may be longer than any dictionary word.
            let limit = if user.is_empty() {
                n.min(start + MAX_WORD_LEN)
            } else {
                n
            };
            for end in start + 1..=limit {
                key.push(reading[end - 1]);
                if let Some(entries) = user.get(&key) {
                    let cheapest = self.dict.lookup(&key).map(|w| w.cost as i32).min();
                    let cost = cheapest.unwrap_or(USER_COST).min(USER_COST) - USER_BONUS;
                    for (i, e) in entries.iter().enumerate() {
                        // Hints are not checked: a registered word must come up however it is typed.
                        let node = Node {
                            start,
                            end,
                            lid: e.pos,
                            rid: e.pos,
                            cost: cost + i as i32,
                            surface: e.surface.clone(),
                        };
                        add(&mut lat, node);
                    }
                }
                if end - start > MAX_WORD_LEN {
                    continue;
                }
                for w in self.dict.lookup(&key) {
                    let mut node = Node {
                        start,
                        end,
                        lid: w.lid,
                        rid: w.rid,
                        cost: w.cost as i32,
                        surface: w.surface.to_owned(),
                    };
                    if let Some(extra) = hint_cost(reading, &node, hints) {
                        node.cost += extra;
                        add(&mut lat, node);
                    }
                }
            }
            let mut unknown = Node {
                start,
                end: start + 1,
                lid: self.unknown_pos,
                rid: self.unknown_pos,
                cost: UNKNOWN_COST,
                surface: reading[start].to_string(),
            };
            if let Some(extra) = hint_cost(reading, &unknown, hints) {
                unknown.cost += extra;
                add(&mut lat, unknown);
            }
        }
        lat
    }

    fn paths<'a>(
        &'a self,
        lat: &'a Lattice,
        left_rid: u16,
        end: usize,
        right_lid: u16,
        edge_ok: impl Fn(&Node, &Node) -> bool + 'a,
    ) -> impl Iterator<Item = (Vec<usize>, i32)> + 'a {
        let mut forward = vec![i32::MAX; lat.nodes.len()];
        for pos in 0..end {
            for &id in &lat.starting_at[pos] {
                let node = &lat.nodes[id];
                if node.end > end {
                    continue;
                }
                let best_prev = if pos == 0 {
                    Some(self.dict.connection_cost(left_rid, node.lid))
                } else {
                    lat.ending_at[pos]
                        .iter()
                        .filter(|&&p| forward[p] != i32::MAX && edge_ok(&lat.nodes[p], node))
                        .map(|&p| {
                            forward[p] + self.dict.connection_cost(lat.nodes[p].rid, node.lid)
                        })
                        .min()
                };
                if let Some(c) = best_prev {
                    forward[id] = c + node.cost;
                }
            }
        }

        let mut heap: BinaryHeap<Reverse<State>> = BinaryHeap::new();
        for &id in &lat.ending_at[end] {
            if forward[id] != i32::MAX {
                let g = self.dict.connection_cost(lat.nodes[id].rid, right_lid);
                heap.push(Reverse(State {
                    priority: forward[id] + g,
                    g,
                    node: id,
                    next: None,
                }));
            }
        }

        let mut pops = 0;
        std::iter::from_fn(move || {
            while let Some(Reverse(State {
                priority,
                g,
                node: id,
                next,
            })) = heap.pop()
            {
                pops += 1;
                if pops > MAX_POPS {
                    return None;
                }
                let node = &lat.nodes[id];
                let link = Rc::new(Link { node: id, next });
                if node.start == 0 {
                    let mut path = Vec::new();
                    let mut cur = Some(link);
                    while let Some(l) = cur {
                        path.push(l.node);
                        cur = l.next.clone();
                    }
                    return Some((path, priority));
                }
                for &p in &lat.ending_at[node.start] {
                    let prev = &lat.nodes[p];
                    if forward[p] == i32::MAX || !edge_ok(prev, node) {
                        continue;
                    }
                    let g2 = g + node.cost + self.dict.connection_cost(prev.rid, node.lid);
                    heap.push(Reverse(State {
                        priority: forward[p] + g2,
                        g: g2,
                        node: p,
                        next: Some(link.clone()),
                    }));
                }
            }
            None
        })
    }

    fn path_cost(&self, lat: &Lattice, path: &[usize], left_rid: u16, right_lid: u16) -> i32 {
        let mut prev_rid = left_rid;
        let mut cost = 0;
        for &id in path {
            let node = &lat.nodes[id];
            cost += self.dict.connection_cost(prev_rid, node.lid) + node.cost;
            prev_rid = node.rid;
        }
        cost + self.dict.connection_cost(prev_rid, right_lid)
    }

    fn candidate(&self, lat: &Lattice, reading: &[char], path: &[usize], cost: i32) -> Candidate {
        let words: Vec<Word> = path
            .iter()
            .map(|&id| {
                let n = &lat.nodes[id];
                Word {
                    reading: reading[n.start..n.end].iter().collect(),
                    surface: n.surface.clone(),
                    lid: n.lid,
                    rid: n.rid,
                    cost: n.cost,
                }
            })
            .collect();
        Candidate {
            surface: words.iter().map(|w| w.surface.as_str()).collect(),
            len: path.last().map_or(0, |&id| lat.nodes[id].end),
            cost,
            words,
            score: cost,
            registered: false,
            symbol: false,
            compound: false,
        }
    }
}

/// The extra cost of using `node` under `hints`, or None if it cannot be used.
fn hint_cost(reading: &[char], node: &Node, hints: &[usize]) -> Option<i32> {
    let mut cost = 0;
    for &p in hints {
        let has_own_hint = hints.iter().any(|&q| node.start < q && q <= node.end);
        if node.start == p && !has_own_hint && !is_kana_as_read(reading, node) {
            cost += HINT_KANJI_AFTER_COST;
        }
        if !(node.start < p && p <= node.end) {
            continue;
        }
        let word = &reading[node.start..node.end];
        let kanji_end = node.start + kanji_len(word, &node.surface);
        // Kana leading up to the hint needs kanji before it, and katakana is not okurigana.
        if kanji_end == 0 || (kanji_end == node.start && !is_kana_as_read(reading, node)) {
            return None;
        }
        if kanji_end > p {
            // No extra cost, which would split 話し合う in two. Sorting puts it below 話しあう.
            if !has_kana_after_kanji(&node.surface, reading[p]) {
                return None;
            }
        } else if kanji_end < p {
            cost += HINT_EARLY_KANJI_COST;
        }
    }
    Some(cost)
}

/// The length of `reading` without the kana that `surface` ends in.
pub(crate) fn kanji_len(reading: &[char], surface: &str) -> usize {
    let surface: Vec<char> = surface.chars().map(kana::to_hiragana).collect();
    let shared = reading
        .iter()
        .rev()
        .zip(surface.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    reading.len() - shared
}

/// Whether `kana` comes right after kanji, as り does in 取り出す.
fn has_kana_after_kanji(surface: &str, kana: char) -> bool {
    let is_hiragana = |c: char| ('ぁ'..='ん').contains(&c);
    surface
        .chars()
        .zip(surface.chars().skip(1))
        .any(|(a, b)| !is_hiragana(a) && b == kana)
}

fn is_kana_as_read(reading: &[char], node: &Node) -> bool {
    node.surface
        .chars()
        .eq(reading[node.start..node.end].iter().copied())
}

/// Whether anything but kana follows a hint without a hint of its own.
fn has_kanji_after_hint(candidate: &Candidate, hints: &[usize]) -> bool {
    let Some(&first) = hints.iter().min() else {
        return false;
    };
    let mut start = 0;
    candidate.words.iter().any(|w| {
        let reading: Vec<char> = w.reading.chars().collect();
        let word_start = start;
        start += reading.len();
        let hint = hints
            .iter()
            .filter(|&&p| word_start < p && p <= start)
            .max();
        match hint {
            Some(&p) => word_start + kanji_len(&reading, &w.surface) > p,
            None => word_start >= first && w.surface != w.reading,
        }
    })
}
