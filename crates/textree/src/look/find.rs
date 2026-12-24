//! Finding the sections that use the words of a question.
//!
//! Sections are ranked with BM25 over the terms of [`super::words`]. A section counts with the
//! names that lead to it — the path of its document, the document's aliases and the headings above
//! it — so a short section is found by what it is filed under.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use super::sections::{self, Section};
use super::size::{self, Room};
use super::words::{self, Term};
use super::{check_room, folder_path, is_under, tag_is_under, too_small, LookError};
use crate::Snapshot;

/// What to find.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub text: String,
    /// Only documents in this folder.
    pub path: Option<String>,
    /// Only documents that carry this tag, or one under it (`food` also takes `food/fresh`).
    pub tag: Option<String>,
    /// Leave out this many of the best hits: the `next` of an earlier answer.
    pub skip: usize,
    pub max_tokens: usize,
}

/// A section that uses words of the question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub path: String,
    /// The headings that lead to the section, outermost first.
    pub section: Vec<String>,
    /// The line of its heading: what to give `read` to read it.
    pub line: usize,
    /// Estimated tokens of the whole section, with the sections under it.
    pub size: usize,
    /// The part of the section that uses most of the words; `…` where text was left out.
    pub excerpt: String,
}

/// The best hits that fit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// How many sections use any of the words.
    pub total: usize,
    /// The `skip` that gives the hits after these.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
}

const K1: f64 = 1.2;
const B: f64 = 0.75;
/// Estimated tokens an excerpt may take.
const EXCERPT: usize = 120;

/// A section with its score, best first in [`rank`].
pub(super) struct Ranked<'a> {
    pub path: &'a str,
    pub text: &'a str,
    pub section: Section,
    pub score: f64,
}

/// Every section in scope that uses any of the wanted terms, best first, with how much each term
/// weighs. Equal scores go by path and then by line.
pub(super) fn rank<'a>(
    snapshot: &'a Snapshot,
    wanted: &BTreeSet<String>,
    in_scope: &dyn Fn(&str, &crate::Reading) -> bool,
) -> (Vec<Ranked<'a>>, HashMap<String, f64>) {
    struct Counted<'a> {
        path: &'a str,
        text: &'a str,
        section: Section,
        length: usize,
        counts: Vec<(usize, usize)>,
        in_scope: bool,
    }
    let order: HashMap<&str, usize> = wanted
        .iter()
        .enumerate()
        .map(|(i, t)| (t.as_str(), i))
        .collect();
    let mut with_term = vec![0usize; wanted.len()];
    let mut all: Vec<Counted> = Vec::new();
    for (path, text, offset, reading) in snapshot.documents() {
        let scoped = in_scope(path, reading);
        let mut names = words::terms(path.strip_suffix(".md").unwrap_or(path));
        names.extend(reading.aliases.iter().flat_map(|a| words::terms(a)));
        let sections = sections::all(text, offset, &reading.headings);
        for (i, section) in sections.iter().enumerate() {
            // A heading with nothing of its own under it is found through its subsections.
            let has_subsection = sections.get(i + 1).is_some_and(|n| n.start < section.end);
            if has_subsection && text[section.body..section.own_end].trim().is_empty() {
                continue;
            }
            let mut counts: HashMap<usize, usize> = HashMap::new();
            let mut length = 0;
            let mut count = |terms: &[Term]| {
                for t in terms {
                    length += usize::from(!t.opening);
                    if let Some(i) = order.get(t.term.as_str()) {
                        *counts.entry(*i).or_insert(0) += 1;
                    }
                }
            };
            count(&names);
            for heading in &section.trail {
                count(&words::terms(heading));
            }
            count(&words::terms(&text[section.body..section.own_end]));
            for i in counts.keys() {
                with_term[*i] += 1;
            }
            let mut counts: Vec<(usize, usize)> = counts.into_iter().collect();
            counts.sort_unstable();
            all.push(Counted {
                path,
                text,
                section: section.clone(),
                length,
                counts,
                in_scope: scoped,
            });
        }
    }
    let n = all.len() as f64;
    let average = (all.iter().map(|s| s.length).sum::<usize>() as f64 / n.max(1.0)).max(1.0);
    let weights: Vec<f64> = with_term
        .iter()
        .map(|&df| (1.0 + (n - df as f64 + 0.5) / (df as f64 + 0.5)).ln())
        .collect();
    let mut ranked: Vec<Ranked> = all
        .into_iter()
        .filter(|s| s.in_scope && !s.counts.is_empty())
        .map(|s| {
            let norm = K1 * (1.0 - B + B * s.length as f64 / average);
            let score = s
                .counts
                .iter()
                .map(|&(i, tf)| weights[i] * tf as f64 * (K1 + 1.0) / (tf as f64 + norm))
                .sum();
            Ranked {
                path: s.path,
                text: s.text,
                section: s.section,
                score,
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.path.cmp(b.path))
            .then_with(|| a.section.start.cmp(&b.section.start))
    });
    let weights = wanted.iter().cloned().zip(weights).collect();
    (ranked, weights)
}

/// Finds the sections that use the words of a question, best first.
pub fn find(snapshot: &Snapshot, query: &Query) -> Result<Found, LookError> {
    check_room(query.max_tokens)?;
    let wanted = words::wanted(&query.text);
    if wanted.is_empty() {
        return Err(LookError::Usage("query: no words to look for".to_string()));
    }
    let folder = folder_path(snapshot, query.path.as_deref())?;
    let tag = query
        .tag
        .as_deref()
        .map(|t| t.trim().trim_start_matches('#'))
        .filter(|t| !t.is_empty());
    let (ranked, weights) = rank(snapshot, &wanted, &|path, reading| {
        is_under(path, &folder)
            && tag.map_or(true, |w| {
                reading.tags.iter().any(|t| tag_is_under(&t.tag, w))
            })
    });
    let mut found = Found {
        hits: Vec::new(),
        total: ranked.len(),
        next: None,
    };
    let mut room = Room::new(query.max_tokens);
    // What goes around the hits, with the largest numbers it can carry.
    room.take(&Found {
        next: Some(found.total),
        ..found.clone()
    });
    for r in ranked.iter().skip(query.skip) {
        let hit = Hit {
            path: r.path.to_string(),
            section: r.section.trail.clone(),
            line: r.section.line,
            size: size::tokens(&r.text[r.section.start..r.section.end]),
            excerpt: excerpt(&r.text[r.section.body..r.section.own_end], &weights),
        };
        if !room.take(&hit) {
            if found.hits.is_empty() {
                return Err(too_small());
            }
            found.next = Some(query.skip + found.hits.len());
            break;
        }
        found.hits.push(hit);
    }
    Ok(found)
}

/// The stretch of a text that carries the most weight in wanted terms, within [`EXCERPT`], cut at
/// spaces; the whole text when it fits.
pub(super) fn excerpt(text: &str, weights: &HashMap<String, f64>) -> String {
    let text = text.trim();
    if size::tokens(text) <= EXCERPT {
        return text.to_string();
    }
    let hits: Vec<(Term, f64)> = words::terms(text)
        .into_iter()
        .filter_map(|t| weights.get(&t.term).map(|w| (t.clone(), *w)))
        .collect();
    let (mut best, mut best_weight) = ((0, 0), 0.0);
    let mut from = 0;
    for to in 0..hits.len() {
        while from < to && size::tokens(&text[hits[from].0.start..hits[to].0.end]) > EXCERPT {
            from += 1;
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let weight: f64 = hits[from..=to]
            .iter()
            .filter(|(t, _)| seen.insert(&t.term))
            .map(|(_, w)| w)
            .sum();
        if weight > best_weight {
            best_weight = weight;
            best = (hits[from].0.start, hits[to].0.end);
        }
    }
    let (start, end) = widen(text, best.0, best.1);
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.push_str(text[start..end].trim());
    if end < text.len() {
        out.push('…');
    }
    out
}

/// Grows a stretch a word at a time, after it and before it in turn, while it fits. A stretch
/// with no space near it grows by characters.
fn widen(text: &str, mut start: usize, mut end: usize) -> (usize, usize) {
    const STEP: usize = 40;
    let fits = |s: usize, e: usize| size::tokens(&text[s..e]) <= EXCERPT;
    loop {
        let mut grew = false;
        if end < text.len() {
            let next = text[end..]
                .char_indices()
                .skip(1)
                .enumerate()
                .find(|(n, (_, c))| c.is_whitespace() || (*n >= STEP && !words::continues(*c)))
                .map_or(text.len(), |(_, (i, _))| end + i);
            if fits(start, next) {
                end = next;
                grew = true;
            }
        }
        if start > 0 {
            let previous = text[..start]
                .char_indices()
                .rev()
                .skip(1)
                .enumerate()
                .find(|(n, (_, c))| c.is_whitespace() || (*n >= STEP && !words::continues(*c)))
                .map_or(0, |(_, (i, _))| i);
            if fits(previous, end) {
                start = previous;
                grew = true;
            }
        }
        if !grew {
            return (start, end);
        }
    }
}
