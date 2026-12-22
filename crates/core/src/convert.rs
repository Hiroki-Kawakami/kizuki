/*
 * SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Hiroki Kawakami
 */

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use kizuki_dict::{Dictionary, UserDictionary, UserIndex};

use crate::kana;

const MAX_WORD_LEN: usize = 16;
const UNKNOWN_COST: i32 = 20000;
/// User words cost this much less than the cheapest dictionary word of the same reading, or than
/// `USER_COST` when there is none.
const USER_BONUS: i32 = 1000;
const USER_COST: i32 = 5000;
const MAX_CANDIDATES: usize = 64;
const MAX_POPS: usize = 20000;
const BOS_EOS: u16 = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub surface: String,
    /// Number of reading characters this candidate covers, counted from the start.
    pub len: usize,
    pub cost: i32,
    pub words: Vec<Word>,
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
    noun: Vec<bool>,
    unknown_pos: u16,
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
        Converter::with_user_dictionary(Arc::new(UserDictionary::in_memory(dict)))
    }

    pub fn with_user_dictionary(user: Arc<UserDictionary>) -> Converter {
        let dict = user.dictionary().clone();
        let noun = (0..dict.pos_count())
            .map(|i| dict.pos_feature(i as u16).starts_with("名詞"))
            .collect();
        let unknown_pos = dict.pos_id("名詞,一般,*,*,*,*,*").unwrap_or(BOS_EOS);
        Converter {
            dict,
            user,
            noun,
            unknown_pos,
        }
    }

    pub fn dictionary(&self) -> &Dictionary {
        &self.dict
    }

    pub fn user_dictionary(&self) -> &UserDictionary {
        &self.user
    }

    /// Candidates for the first phrase of `reading`, best first. When the phrase is a run of nouns, only
    /// the first candidate covers the whole run and the rest cover its leading noun.
    /// User words read exactly as `reading` in their dictionary form come before everything else.
    /// Each position in `hints` is where the kanji of a word must end and its okurigana begin.
    pub fn convert(&self, reading: &[char], hints: &[usize]) -> Vec<Candidate> {
        let n = reading.len();
        if n == 0 {
            return Vec::new();
        }
        let user = self.user.index();
        let lat = self.build_lattice(reading, hints, &user);
        let mut candidates = self.exact_user_words(&lat, reading, &user);
        let mut seen: HashSet<(String, usize)> = HashSet::new();
        candidates.retain(|c| seen.insert((c.surface.clone(), c.len)));
        let Some((best, _)) = self.paths(&lat, n, BOS_EOS, |_, _| true).next() else {
            let surface: String = reading.iter().collect();
            if seen.insert((surface.clone(), n)) {
                candidates.push(Candidate {
                    surface,
                    len: n,
                    cost: 0,
                    words: Vec::new(),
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
                let cost = self.path_cost(&lat, compound, right_lid);
                let c = self.candidate(&lat, reading, compound, cost);
                if seen.insert((c.surface.clone(), c.len)) {
                    candidates.push(c);
                }
                self.collect(
                    &lat,
                    reading,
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
                    node(phrase_last).end,
                    right_lid,
                    &mut seen,
                    &mut candidates,
                );
            }
        }
        candidates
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
                let cost = self.path_cost(lat, &[id], BOS_EOS);
                Some(self.candidate(lat, reading, &[id], cost))
            })
            .collect()
    }

    fn collect(
        &self,
        lat: &Lattice,
        reading: &[char],
        end: usize,
        right_lid: u16,
        seen: &mut HashSet<(String, usize)>,
        out: &mut Vec<Candidate>,
    ) {
        let strict = |a: &Node, b: &Node| !self.dict.is_boundary(a.rid, b.lid);
        for (path, cost) in self.paths(lat, end, right_lid, strict) {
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
                    let node = Node {
                        start,
                        end,
                        lid: w.lid,
                        rid: w.rid,
                        cost: w.cost as i32,
                        surface: w.surface.to_owned(),
                    };
                    if satisfies_hints(reading, &node, hints) {
                        add(&mut lat, node);
                    }
                }
            }
            let unknown = Node {
                start,
                end: start + 1,
                lid: self.unknown_pos,
                rid: self.unknown_pos,
                cost: UNKNOWN_COST,
                surface: reading[start].to_string(),
            };
            if satisfies_hints(reading, &unknown, hints) {
                add(&mut lat, unknown);
            }
        }
        lat
    }

    fn paths<'a>(
        &'a self,
        lat: &'a Lattice,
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
                    Some(self.dict.connection_cost(BOS_EOS, node.lid))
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

    fn path_cost(&self, lat: &Lattice, path: &[usize], right_lid: u16) -> i32 {
        let mut prev_rid = BOS_EOS;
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
        }
    }
}

fn satisfies_hints(reading: &[char], node: &Node, hints: &[usize]) -> bool {
    hints.iter().all(|&p| {
        if !(node.start < p && p <= node.end) {
            return true;
        }
        let r = &reading[node.start..node.end];
        let s: Vec<char> = node.surface.chars().map(kana::to_hiragana).collect();
        let shared = r
            .iter()
            .rev()
            .zip(s.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        node.end - shared == p
    })
}
