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
/// For a particle or an auxiliary verb where the user marked the beginning of a word. Those starting in
/// kanji are exempt, but not the ない that only follows verbs.
const PARTICLE_COST: i32 = 10000;
/// For okurigana the user did not mark, where the same reading is also a word without any.
const OKURIGANA_SCORE: i32 = 3000;
/// For converting only a part of a reading that is a single word.
const SPLIT_WORD_SCORE: i32 = 2000;
const MAX_CANDIDATES: usize = 64;
const MAX_POPS: usize = 20000;
pub(crate) const BOS_EOS: u16 = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub surface: String,
    /// Number of reading characters this candidate covers, counted from the start.
    pub len: usize,
    /// Includes the best conversion of the reading after it, except when it is a leading noun.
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
    /// Covers only the first of several nouns in a row. Not ranked against the others.
    pub(crate) leading_noun: bool,
}

/// How the reading to convert began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    /// The user marked it as the beginning of a word.
    #[default]
    Marked,
    /// Typed or selected without marking, so that it may begin with a particle.
    Unmarked,
    /// Left by the conversion of the phrases before it, so that it may well be kana.
    Rest,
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
    particle: Vec<bool>,
    negation: Vec<bool>,
    inflected: Vec<bool>,
    inflecting: Vec<bool>,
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
        let particle = pos_starting_with(&["助詞", "助動詞"]);
        let negation = pos_starting_with(&["助動詞,*,*,*,形容詞・イ段"]);
        let inflected = pos_starting_with(&["動詞", "形容詞"]);
        let inflecting = pos_starting_with(&["助動詞", "助詞,接続助詞"]);
        let unknown_pos = dict.pos_id("名詞,一般,*,*,*,*,*").unwrap_or(BOS_EOS);
        let symbol_pos = dict.pos_id("記号,一般,*,*,*,*,*").unwrap_or(BOS_EOS);
        Converter {
            symbol_pos,
            dict,
            user,
            history,
            noun,
            number,
            particle,
            negation,
            inflected,
            inflecting,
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

    /// Candidates for the first phrase of `reading`, best first, wherever that phrase may end. When it is a
    /// run of nouns, those for its leading noun come last.
    /// User words read exactly as `reading` in their dictionary form come before everything else.
    /// Each position in `hints` is where okurigana begins, less than the length of `reading`. Candidates
    /// with only kana after it come first, and among them kanji ending right there is preferred.
    pub fn convert(
        &self,
        reading: &[char],
        hints: &[usize],
        start: Start,
        context: &Context,
    ) -> Vec<Candidate> {
        let n = reading.len();
        if n == 0 {
            return Vec::new();
        }
        let left_rid = self.left_rid(context);
        let user = self.user.index();
        let mut lat = self.build_lattice(reading, hints, &user);
        if start == Start::Marked {
            for &id in &lat.starting_at[0] {
                let node = &mut lat.nodes[id];
                let pos = node.lid as usize;
                if self.negation[pos] || (self.particle[pos] && starts_in_kana(&node.surface)) {
                    node.cost += PARTICLE_COST;
                }
            }
        }
        let mut candidates = self.exact_user_words(&lat, reading, &user);
        let mut seen: HashSet<(String, usize)> = HashSet::new();
        candidates.retain(|c| seen.insert((c.surface.clone(), c.len)));
        let registered = candidates.len();
        let after_all = |id: usize| {
            let node = &lat.nodes[id];
            (node.end == n).then(|| self.dict.connection_cost(node.rid, BOS_EOS))
        };
        let best = self.paths(&lat, left_rid, after_all, |_, _| true).next();
        let Some((best, best_cost)) = best else {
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
                    leading_noun: false,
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

        // Kana after okurigana is committed as it is, so that ending a phrase earlier changes nothing.
        let may_end_anywhere = hints.is_empty();
        let phrase_end = node(phrase_last).end;
        let after_phrase = self.costs_after_phrase(&lat);
        let phrases = self.phrases(&lat, left_rid, |id| {
            after_phrase[id].filter(|_| may_end_anywhere || lat.nodes[id].end == phrase_end)
        });
        let mut add = |c: Candidate| {
            if seen.insert((c.surface.clone(), c.len)) {
                candidates.push(c);
            }
            candidates.len()
        };
        match junction {
            Some(i) => {
                let compound = &best[..=phrase_last];
                let mut c = self.candidate(&lat, reading, compound, best_cost);
                c.compound = true;
                c.score += if compound
                    .iter()
                    .any(|&id| self.number[lat.nodes[id].lid as usize])
                {
                    NUMBER_COMPOUND_SCORE
                } else {
                    COMPOUND_SCORE
                };
                add(c);
                let nodes = compound.iter().map(|&id| &lat.nodes[id]);
                let nouns_end = nodes
                    .rev()
                    .find(|node| self.noun[node.lid as usize])
                    .map(|node| node.end);
                let phrases = phrases
                    .take_while(|(_, cost)| *cost <= best_cost + MAX_WORD_BEHIND_COMPOUND)
                    .filter(|(path, _)| {
                        let last = path[path.len() - 1];
                        lat.nodes[last].end != phrase_end
                            || Some(lat.nodes[path[0]].end) == nouns_end
                    });
                for (path, cost) in phrases {
                    if add(self.candidate(&lat, reading, &path, cost)) >= MAX_CANDIDATES / 2 {
                        break;
                    }
                }
                let (noun_end, next_lid) = (node(i).end, node(i + 1).lid);
                let after_noun = |id: usize| {
                    let node = &lat.nodes[id];
                    (node.end == noun_end).then(|| self.dict.connection_cost(node.rid, next_lid))
                };
                for (path, cost) in self.phrases(&lat, left_rid, after_noun) {
                    let c = Candidate {
                        leading_noun: true,
                        ..self.candidate(&lat, reading, &path, cost)
                    };
                    if add(c) >= MAX_CANDIDATES {
                        break;
                    }
                }
            }
            None => {
                for (path, cost) in phrases {
                    if add(self.candidate(&lat, reading, &path, cost)) >= MAX_CANDIDATES {
                        break;
                    }
                }
            }
        }
        if may_end_anywhere
            && !candidates.iter().any(|c| c.len == n)
            && let Some((path, cost)) = self.phrases(&lat, left_rid, after_all).next()
        {
            let c = self.candidate(&lat, reading, &path, cost);
            if seen.insert((c.surface.clone(), c.len)) {
                candidates.push(c);
            }
        }
        let mut others = candidates.split_off(registered);
        let hiragana: String = reading.iter().collect();
        let katakana = kana::to_katakana(&hiragana);
        let is_kana = |surface: &str| surface == hiragana || surface == katakana;
        let is_word = lat.starting_at[0].iter().any(|&id| {
            let node = &lat.nodes[id];
            node.end == n && !is_kana(&node.surface)
        });
        for c in others.iter_mut() {
            if start != Start::Rest && is_kana(&c.surface) {
                c.score += KANA_SCORE;
            }
            if start == Start::Marked
                && hints.is_empty()
                && let Some(end) = self.okurigana_end(c)
                && has_kanji_word(&lat, end)
            {
                c.score += OKURIGANA_SCORE;
            }
            if is_word && c.len < n {
                c.score += SPLIT_WORD_SCORE;
            }
            if has_kanji_after_hint(c, hints) {
                c.score += KANJI_AFTER_HINT_SCORE;
            }
        }
        // A run of nouns would otherwise lose its first place whenever its leading noun is used often.
        let (mut leading_nouns, mut others): (Vec<_>, Vec<_>) =
            others.into_iter().partition(|c| c.leading_noun);
        if hints.is_empty() {
            let whole = others.iter().filter(|c| c.len == n);
            let words = whole.clone().filter(|c| c.words.len() == 1);
            let after_words = words.map(|c| c.score).max();
            let score = after_words.or_else(|| whole.map(|c| c.score).min());
            for symbol in self.symbol_candidates(&hiragana) {
                if let Some(score) = score
                    && seen.insert((symbol.surface.clone(), n))
                {
                    others.push(Candidate { score, ..symbol });
                }
            }
        }
        self.rank(&mut others, context);
        self.rank(&mut leading_nouns, context);
        candidates.append(&mut others);
        candidates.append(&mut leading_nouns);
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
            leading_noun: false,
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
            leading_noun: false,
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

    /// Where the okurigana of the first word in kanji ends, along with whatever inflects the word further,
    /// or None if it has none.
    fn okurigana_end(&self, candidate: &Candidate) -> Option<usize> {
        let words = &candidate.words;
        let i = words.iter().position(|w| w.surface.contains(is_kanji))?;
        let mut last = i;
        if self.inflected[words[i].lid as usize] {
            let following = words[i + 1..].iter();
            last += following
                .take_while(|w| self.inflected[w.lid as usize] || self.inflecting[w.lid as usize])
                .count();
        }
        let reading: Vec<char> = words[i].reading.chars().collect();
        let ends_in_kana = kanji_len(&reading, &words[i].surface) < reading.len();
        let end = words[..=last].iter().map(|w| w.reading.chars().count());
        (ends_in_kana || last > i).then(|| end.sum())
    }

    /// Paths without a phrase boundary in them.
    fn phrases<'a>(
        &'a self,
        lat: &'a Lattice,
        left_rid: u16,
        after: impl Fn(usize) -> Option<i32>,
    ) -> impl Iterator<Item = (Vec<usize>, i32)> + 'a {
        self.paths(lat, left_rid, after, |a, b| {
            !self.dict.is_boundary(a.rid, b.lid)
        })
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

    /// For each node, the cost of everything after a phrase that ends with it, or None if none can.
    fn costs_after_phrase(&self, lat: &Lattice) -> Vec<Option<i32>> {
        let end = lat.ending_at.len() - 1;
        let mut after_word: Vec<Option<i32>> = vec![None; lat.nodes.len()];
        let mut after_phrase = after_word.clone();
        for &id in &lat.ending_at[end] {
            let cost = self.dict.connection_cost(lat.nodes[id].rid, BOS_EOS);
            after_word[id] = Some(cost);
            after_phrase[id] = Some(cost);
        }
        for pos in (1..end).rev() {
            for &id in &lat.ending_at[pos] {
                let node = &lat.nodes[id];
                for &next_id in &lat.starting_at[pos] {
                    let next = &lat.nodes[next_id];
                    let Some(after_next) = after_word[next_id] else {
                        continue;
                    };
                    let cost =
                        self.dict.connection_cost(node.rid, next.lid) + next.cost + after_next;
                    let lower = |old: Option<i32>| Some(old.map_or(cost, |old| old.min(cost)));
                    after_word[id] = lower(after_word[id]);
                    if self.is_hard_boundary(node, next) {
                        after_phrase[id] = lower(after_phrase[id]);
                    }
                }
            }
        }
        after_phrase
    }

    /// Paths from the start in order of cost. `after` is what ending with a node costs, None where a path
    /// must not end.
    fn paths<'a>(
        &'a self,
        lat: &'a Lattice,
        left_rid: u16,
        after: impl Fn(usize) -> Option<i32>,
        edge_ok: impl Fn(&Node, &Node) -> bool + 'a,
    ) -> impl Iterator<Item = (Vec<usize>, i32)> + 'a {
        let mut forward = vec![i32::MAX; lat.nodes.len()];
        for (pos, ids) in lat.starting_at.iter().enumerate() {
            for &id in ids {
                let node = &lat.nodes[id];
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
        for (id, &cost) in forward.iter().enumerate() {
            if cost != i32::MAX
                && let Some(g) = after(id)
            {
                heap.push(Reverse(State {
                    priority: cost + g,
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
            leading_noun: false,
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

/// Whether the reading up to `end` is a word written only in kanji.
fn has_kanji_word(lat: &Lattice, end: usize) -> bool {
    lat.starting_at[0].iter().any(|&id| {
        let node = &lat.nodes[id];
        node.end == end && node.surface.chars().all(is_kanji)
    })
}

fn is_kanji(c: char) -> bool {
    matches!(c, '々' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

fn starts_in_kana(surface: &str) -> bool {
    let first = surface.chars().next().map(kana::to_hiragana);
    first.is_some_and(|c| ('ぁ'..='ゖ').contains(&c))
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
