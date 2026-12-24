//! What is related to a document, and why.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;

use super::sections::{self, Section};
use super::size::Room;
use super::{check_room, document_path, find, title_of, too_small, words, LookError};
use crate::path::{dir_of, fold, name_of, nfc, stem_of};
use crate::plan::restructure::heading_for;
use crate::read::{Range, Reading};
use crate::Snapshot;

/// Whose relations to see.
#[derive(Clone, Debug, Default)]
pub struct RelatedRequest {
    pub path: String,
    /// Only the section under this heading: the links in it, and the links that name it or a
    /// section under it.
    pub section: Option<String>,
    /// Leave out this many of the closest: the `next` of an earlier answer.
    pub skip: usize,
    pub max_tokens: usize,
}

/// One way two documents are related.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reason {
    /// `links_to`, `linked_from`, `mentions`, `mentioned_in` (the name is written without a
    /// link), `shares_tags` or `same_folder`.
    pub how: &'static str,
    /// Where it is written: a line of this document for `links_to` and `mentions`, of the other
    /// one for `linked_from` and `mentioned_in`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// What is written there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// How often, when it is more than once; `line` and `text` are the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RelatedItem {
    pub path: String,
    pub title: String,
    pub why: Vec<Reason>,
}

/// The closest that fit: linked documents first, then those named without a link, then those that
/// share tags (a rare tag counts for more), then the rest of the folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Related {
    pub path: String,
    pub related: Vec<RelatedItem>,
    pub total: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
}

pub fn related(snapshot: &Snapshot, request: &RelatedRequest) -> Result<Related, LookError> {
    check_room(request.max_tokens)?;
    let path = document_path(snapshot, &request.path)?;
    let (path, text, offset, reading) = snapshot.document(&path).ok_or_else(too_small)?;
    let section = match &request.section {
        Some(heading) => Some(
            sections::named(text, offset, &reading.headings, heading)
                .map_err(|why| LookError::Usage(why.in_document(path, heading)))?,
        ),
        None => None,
    };
    let within = |r: &Range| {
        section.as_ref().map_or(true, |s| {
            r.start >= s.start + offset && r.start < s.end + offset
        })
    };

    let mut items: BTreeMap<String, Vec<Reason>> = BTreeMap::new();
    let graph = snapshot.graph();
    let anchors = section.as_ref().map(|s| anchors_in(s, reading, offset));
    for link in &graph.links {
        let Some(to) = link.to.as_deref() else {
            continue;
        };
        if link.from == path && to != path && within(&link.range) {
            if snapshot.document(to).is_some() {
                let said = line_text(text, link.range.start - offset);
                note(&mut items, to, "links_to", link.line, said);
            }
        } else if to == path && link.from != path {
            let names_it = match (&anchors, &link.heading) {
                (None, _) => true,
                (Some((all, inside)), Some(h)) => {
                    heading_for(h, all).is_some_and(|i| inside.contains(&i))
                }
                (Some(_), None) => false,
            };
            if let (true, Some((from, other, o, _))) = (names_it, snapshot.document(&link.from)) {
                let said = line_text(other, link.range.start - o);
                note(&mut items, from, "linked_from", link.line, said);
            }
        }
    }

    let names = Names::of(snapshot, false);
    for m in names.in_text(text, offset, reading) {
        for to in m.paths.iter().filter(|p| *p != path) {
            if within(&m.range) {
                let said = line_text(text, m.range.start - offset);
                note(&mut items, to, "mentions", m.line, said);
            }
        }
    }
    if section.is_none() {
        let own = names.only(path);
        for (other, other_text, o, other_reading) in snapshot.documents() {
            if other == path {
                continue;
            }
            for m in own.in_text(other_text, o, other_reading) {
                let said = line_text(other_text, m.range.start - o);
                note(&mut items, other, "mentioned_in", m.line, said);
            }
        }
    }

    // Tags: how many documents carry each decides how much sharing it says.
    let documents = snapshot.paths().count() as f64;
    let own: BTreeSet<String> = reading
        .tags
        .iter()
        .filter(|t| within(&t.range))
        .map(|t| fold(&t.tag))
        .collect();
    let mut closeness: HashMap<String, f64> = HashMap::new();
    for (tag, users) in &graph.tags {
        if !own.contains(&fold(tag)) {
            continue;
        }
        for other in users.iter().filter(|u| *u != path) {
            *closeness.entry(other.clone()).or_insert(0.0) +=
                (1.0 + documents / users.len() as f64).ln();
            let why = items.entry(other.clone()).or_default();
            match why.iter_mut().find(|r| r.how == "shares_tags") {
                Some(reason) => reason.tags.push(tag.clone()),
                None => why.push(Reason {
                    how: "shares_tags",
                    line: None,
                    text: None,
                    times: None,
                    tags: vec![tag.clone()],
                }),
            }
        }
    }
    if section.is_none() {
        for other in snapshot.paths() {
            if other != path && dir_of(other) == dir_of(path) {
                items.entry(other.to_string()).or_default().push(Reason {
                    how: "same_folder",
                    line: None,
                    text: None,
                    times: None,
                    tags: Vec::new(),
                });
            }
        }
    }

    let strength = |path: &str, why: &[Reason]| {
        let has = |how: &str| why.iter().any(|r| r.how == how);
        let direct = 4 * u8::from(has("links_to") || has("linked_from"))
            + 2 * u8::from(has("mentions") || has("mentioned_in"))
            + u8::from(has("shares_tags"));
        (
            direct,
            u8::from(has("links_to")) + u8::from(has("linked_from")),
            closeness.get(path).copied().unwrap_or(0.0),
            has("same_folder"),
        )
    };
    let mut order: Vec<(&String, &Vec<Reason>)> = items.iter().collect();
    order.sort_by(|a, b| {
        let (x, y) = (strength(a.0, a.1), strength(b.0, b.1));
        y.0.cmp(&x.0)
            .then_with(|| y.1.cmp(&x.1))
            .then_with(|| y.2.total_cmp(&x.2))
            .then_with(|| y.3.cmp(&x.3))
            .then_with(|| a.0.cmp(b.0))
    });

    let mut answer = Related {
        path: path.to_string(),
        related: Vec::new(),
        total: order.len(),
        next: None,
    };
    let mut room = Room::new(request.max_tokens);
    room.take(&Related {
        next: Some(answer.total),
        ..answer.clone()
    });
    for (other, why) in order.into_iter().skip(request.skip) {
        let title = snapshot
            .document(other)
            .map(|(p, _, _, r)| title_of(p, r))
            .unwrap_or_default();
        let item = RelatedItem {
            path: other.clone(),
            title,
            why: why.clone(),
        };
        if !room.take(&item) {
            if answer.related.is_empty() {
                return Err(too_small());
            }
            answer.next = Some(request.skip + answer.related.len());
            break;
        }
        answer.related.push(item);
    }
    Ok(answer)
}

/// Adds one more place where a relation is written.
fn note(
    items: &mut BTreeMap<String, Vec<Reason>>,
    other: &str,
    how: &'static str,
    line: usize,
    text: String,
) {
    let why = items.entry(other.to_string()).or_default();
    match why.iter_mut().find(|r| r.how == how) {
        Some(reason) => reason.times = Some(reason.times.unwrap_or(1) + 1),
        None => why.push(Reason {
            how,
            line: Some(line),
            text: Some(text),
            times: None,
            tags: Vec::new(),
        }),
    }
}

/// The anchors of a document's headings, and which of them are in a section.
fn anchors_in(section: &Section, reading: &Reading, offset: usize) -> (Vec<String>, Vec<usize>) {
    let titles: Vec<&str> = reading.headings.iter().map(|h| h.text.as_str()).collect();
    let inside = reading
        .headings
        .iter()
        .enumerate()
        .filter(|(_, h)| {
            h.range.start >= section.start + offset && h.range.start < section.end + offset
        })
        .map(|(i, _)| i)
        .collect();
    (crate::anchors::anchors_of(&titles), inside)
}

/// The line a position is on, clipped around it.
fn line_text(text: &str, at: usize) -> String {
    const AROUND: usize = 80;
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
    let from = text[start..at]
        .char_indices()
        .rev()
        .nth(AROUND)
        .map_or(start, |(i, _)| start + i);
    let to = text[at..end]
        .char_indices()
        .nth(2 * AROUND)
        .map_or(end, |(i, _)| at + i);
    format!(
        "{}{}{}",
        if from > start { "…" } else { "" },
        text[from..to].trim(),
        if to < end { "…" } else { "" }
    )
}

/// The names documents go by: titles and file names, and the other names a document gives itself
/// (`aliases` in its front matter) that are no title or file name of another.
pub(super) struct Names {
    /// Folded name → the documents that have it.
    names: BTreeMap<String, Vec<String>>,
    /// Folded path, or an end of one from a folder or the file name on, with `.md`; from a folder
    /// on also without it → the documents it can mean.
    paths: HashMap<String, Vec<String>>,
}

/// How a name link to a document is written, wherever it is written from, so that it reads as
/// `name`: `[[soil]]`, `[[tomato|Love apple]]`. `None` when a wiki link cannot hold it.
pub(super) fn link_as(snapshot: &Snapshot, path: &str, name: &str) -> Option<String> {
    let stem = stem_of(name_of(path));
    let wanted = fold(stem);
    let alone = snapshot
        .nodes
        .iter()
        .filter(|n| fold(name_of(&n.path)) == wanted || fold(stem_of(name_of(&n.path))) == wanted)
        .count()
        == 1;
    let target = if alone {
        stem.to_string()
    } else {
        // A document in the root has no `/` in its path; a leading `/` makes the name a path.
        let whole = stem_of(path);
        format!("{}{whole}", if whole.contains('/') { "" } else { "/" })
    };
    let holds = |s: &str| !s.contains(['#', '[', ']', '|', '<', '>', '`', '\n']);
    if !holds(&target) || !holds(name) {
        return None;
    }
    Some(if fold(&target) == fold(name) {
        format!("[[{name}]]")
    } else {
        format!("[[{target}|{name}]]")
    })
}

/// A name written in a text outside every link.
pub(super) struct Mention {
    /// One document, or all that share the name.
    pub paths: Vec<String>,
    /// As it is written there.
    pub name: String,
    pub range: Range,
    pub line: usize,
}

impl Names {
    /// The names of a hierarchy. Those that several documents have are left out unless `shared`.
    pub fn of(snapshot: &Snapshot, shared: bool) -> Names {
        let mut owners: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        let mut others: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for (path, _, _, reading) in snapshot.documents() {
            for alias in &reading.aliases {
                let name = fold(alias.trim());
                if tells(&name) {
                    others.entry(name).or_default().insert(path);
                }
            }
            for name in [
                title_of(path, reading),
                stem_of(name_of(path)).replace(['-', '_'], " "),
                stem_of(name_of(path)).to_string(),
            ] {
                let name = fold(name.trim());
                if tells(&name) {
                    owners.entry(name).or_default().insert(path);
                }
            }
        }
        // A title or a file name counts before what another document says it is also called.
        for (name, paths) in others {
            owners.entry(name).or_insert(paths);
        }
        let mut ends: HashMap<String, BTreeSet<&str>> = HashMap::new();
        let mut wholes: HashMap<String, &str> = HashMap::new();
        for path in snapshot.paths() {
            let whole = fold(path);
            wholes.insert(whole.clone(), path);
            let starts = whole.match_indices('/').map(|(i, _)| i + 1);
            for start in std::iter::once(0).chain(starts) {
                let end = &whole[start..];
                ends.entry(end.to_string()).or_default().insert(path);
                if end.contains('/') {
                    ends.entry(stem_of(end).to_string())
                        .or_default()
                        .insert(path);
                }
            }
        }
        let kept = |paths: &BTreeSet<&str>| paths.len() == 1 || shared;
        let owned = |paths: BTreeSet<&str>| {
            let mut paths: Vec<String> = paths.into_iter().map(str::to_string).collect();
            // The nearest to the top first.
            paths.sort_by_key(|p| p.matches('/').count());
            paths
        };
        Names {
            names: owners
                .into_iter()
                .filter(|(_, paths)| kept(paths))
                .map(|(name, paths)| (name, owned(paths)))
                .collect(),
            paths: ends
                .into_iter()
                // One is wanted: `README.md` is the one at the top, for that is its whole path.
                .map(|(end, paths)| match wholes.get(&end) {
                    Some(path) if !shared => (end, BTreeSet::from([*path])),
                    _ => (end, paths),
                })
                .filter(|(_, paths)| kept(paths))
                .map(|(end, paths)| (end, owned(paths)))
                .collect(),
        }
    }

    fn only(&self, path: &str) -> Names {
        let its = |paths: &Vec<String>| paths.len() == 1 && paths[0] == path;
        Names {
            names: self
                .names
                .iter()
                .filter(|(_, p)| its(p))
                .map(|(n, p)| (n.clone(), p.clone()))
                .collect(),
            paths: self
                .paths
                .iter()
                .filter(|(_, p)| its(p))
                .map(|(n, p)| (n.clone(), p.clone()))
                .collect(),
        }
    }

    /// The paths written in a folded line, and the folders of paths that are no document's here:
    /// `garden` in `garden/gone.md` does not name a document.
    fn paths_in<'a>(&'a self, line: &str) -> Vec<(usize, usize, Option<&'a Vec<String>>)> {
        /// A path may have spaces in it: how many words before the one with the `/` are tried.
        const WORDS: usize = 8;
        /// No path is this long; a word that is, is data.
        const LONGEST: usize = 1000;
        let mut out: Vec<(usize, usize, Option<&Vec<String>>)> = Vec::new();
        let mut words: Vec<usize> = Vec::new();
        for word in line.split_whitespace() {
            let at = word.as_ptr() as usize - line.as_ptr() as usize;
            words.push(at);
            let with_ending = word.contains(".md");
            if !with_ending && !word.contains('/') || word.len() > LONGEST {
                continue;
            }
            let mut ends: Vec<usize> = word.char_indices().map(|(i, _)| at + i).skip(1).collect();
            ends.push(at + word.len());
            let before = &words[words.len().saturating_sub(WORDS + 1)..];
            let inner = word
                .char_indices()
                .filter(|(_, c)| !c.is_alphanumeric())
                .map(|(i, c)| at + i + c.len_utf8());
            let known = out.len();
            for start in before.iter().copied().chain(inner) {
                if out.last().is_some_and(|(_, end, _)| start < *end) {
                    continue;
                }
                // After a `/` only a path from a folder on: `other/soil.md` is not `soil.md`.
                let before = &line[..start];
                let from_here = before
                    .strip_suffix("./")
                    .is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric() || c == '/'));
                let rest_of_path = before.ends_with('/') && !from_here;
                let found = ends
                    .iter()
                    .rev()
                    .filter(|end| **end > start)
                    .find_map(|end| {
                        let written = &line[start..*end];
                        let paths = self.paths.get(written)?;
                        ((!rest_of_path || written.contains('/'))
                            && stands_alone(line, start, *end, written))
                        .then_some((start, *end, Some(paths)))
                    });
                out.extend(found);
            }
            if out.len() == known && with_ending {
                if let Some(slash) = word.rfind('/') {
                    // Every folder may have a `README.md`: one elsewhere is not one here.
                    let file = &word[slash + 1..];
                    let end = match file.starts_with("readme.") || file.starts_with("index.") {
                        true => word.len(),
                        false => slash + 1,
                    };
                    out.push((at, at + end, None));
                }
            }
        }
        out
    }

    /// The documents whose paths are written as code: `` `garden/soil.md` ``.
    pub fn in_code(&self, text: &str) -> Vec<(String, &Vec<String>)> {
        let mut out = Vec::new();
        let mut fenced = false;
        for line in text.lines() {
            let start = line.trim_start();
            if start.starts_with("```") || start.starts_with("~~~") {
                fenced = !fenced;
            } else if !fenced {
                for code in line.split('`').skip(1).step_by(2) {
                    let folded = fold(code);
                    for (from, to, paths) in self.paths_in(&folded) {
                        if let Some(paths) = paths {
                            let name = &code[unfolded(code, from)..unfolded(code, to)];
                            out.push((name.to_string(), paths));
                        }
                    }
                }
            }
        }
        out
    }

    /// Where the names are written in a document's running text, outside links. Where one name
    /// holds another (`soil test` and `soil`), the longer is meant.
    pub fn in_text(&self, text: &str, offset: usize, reading: &Reading) -> Vec<Mention> {
        let mut out: Vec<Mention> = Vec::new();
        if self.names.is_empty() && self.paths.is_empty() {
            return out;
        }
        let mut by_first: HashMap<char, Vec<(&String, &Vec<String>)>> = HashMap::new();
        for (name, path) in &self.names {
            if let Some(first) = name.chars().next() {
                by_first.entry(first).or_default().push((name, path));
            }
        }
        let mut line = 1;
        let mut counted = 0;
        for segment in &reading.prose {
            let (from, to) = (segment.start - offset, segment.end - offset);
            let mut start = from;
            for piece in text[from..to].split_inclusive('\n') {
                let at = start;
                start += piece.len();
                let folded = fold(piece);
                let mut taken: Vec<(usize, usize)> = Vec::new();
                let mut here: Vec<(usize, usize, &Vec<String>)> = Vec::new();
                for (i, first) in folded.char_indices() {
                    for (name, path) in by_first.get(&first).into_iter().flatten() {
                        if folded[i..].starts_with(name.as_str())
                            && stands_alone(&folded, i, i + name.len(), name)
                        {
                            here.push((i, i + name.len(), path));
                        }
                    }
                }
                here.sort_by(|a, b| (b.1 - b.0).cmp(&(a.1 - a.0)).then_with(|| a.0.cmp(&b.0)));
                // A path is meant as a whole, whatever names are in it.
                let mut whole = Vec::new();
                for (from, to, paths) in self.paths_in(&folded) {
                    match paths {
                        Some(paths) => whole.push((from, to, paths)),
                        None => taken.push((from, to)),
                    }
                }
                for (i, to, paths) in whole.into_iter().chain(here) {
                    let span = (i, to);
                    if taken.iter().any(|t| span.0 < t.1 && t.0 < span.1) {
                        continue;
                    }
                    taken.push(span);
                    // Folding keeps the order of the text but not its lengths: the place is found
                    // again in the text as written.
                    let position = at + unfolded(piece, i);
                    let end = at + unfolded(piece, to);
                    let in_link = reading.links.iter().chain(&reading.anchors).any(|l| {
                        l.range.start <= position + offset && position + offset < l.range.end
                    });
                    if in_link {
                        continue;
                    }
                    line += text[counted..at].matches('\n').count();
                    counted = at;
                    out.push(Mention {
                        paths: paths.clone(),
                        name: text[position..end].to_string(),
                        range: Range {
                            start: position + offset,
                            end: position + offset,
                        },
                        line,
                    });
                }
            }
        }
        out.sort_by_key(|m| m.range.start);
        out
    }
}

/// The position in a text that folds to the first `folded` bytes.
fn unfolded(text: &str, folded: usize) -> usize {
    let mut length = 0;
    let mut start = 0;
    let ends = text
        .char_indices()
        .skip(1)
        .filter(|(_, c)| !words::continues(*c))
        .map(|(i, _)| i)
        .chain([text.len()]);
    for end in ends {
        if length >= folded {
            break;
        }
        length += fold(&text[start..end]).len();
        start = end;
    }
    start
}

/// Whether a name says which document is meant: not a word as common as `index`, and not so short
/// that it turns up by chance. One Hangul syllable does when it stands as a word.
fn tells(name: &str) -> bool {
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    let paired = name.chars().filter(|c| words::is_paired(*c)).count();
    name != "index" && (paired >= 2 || letters >= 4 || is_syllable(name))
}

fn is_syllable(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(is_hangul) && chars.next().is_none()
}

fn is_hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

/// Whether a name at a place is a word of its own there. Hangul may have a particle joined to it.
fn stands_alone(text: &str, start: usize, end: usize, name: &str) -> bool {
    let joined = |a: Option<char>, b: Option<char>| match (a, b) {
        (Some(a), Some(b)) => {
            a.is_alphanumeric() && b.is_alphanumeric() && words::is_paired(a) == words::is_paired(b)
        }
        _ => false,
    };
    let before = text[..start].chars().next_back();
    if joined(before, name.chars().next())
        || is_syllable(name) && before.is_some_and(char::is_alphanumeric)
    {
        return false;
    }
    let last = name.chars().next_back();
    if last.is_some_and(is_hangul) {
        let tail: String = text[end..].chars().take_while(|c| is_hangul(*c)).collect();
        return joined_to(name, &tail, &text[end + tail.len()..]);
    }
    if last.is_some_and(words::is_paired) {
        return true;
    }
    !joined(last, text[end..].chars().next())
}

/// Whether a tail of Hangul is only what is joined to the noun before it: up to three particles
/// in a row, then perhaps a form of the copula.
fn joined_to(name: &str, tail: &str, next: &str) -> bool {
    // `흙일` is a word of its own, `흙일 것이다` is not.
    if tail == "일"
        && [" 것", " 수", " 뿐", " 때"]
            .iter()
            .any(|n| next.starts_with(n))
    {
        return true;
    }
    inflected(name, tail, 3)
}

fn inflected(before: &str, tail: &str, most: usize) -> bool {
    copula(before, tail)
        || most > 0
            && PARTICLES
                .iter()
                .filter_map(|p| Some((p, tail.strip_prefix(p)?)))
                .any(|(p, rest)| inflected(&format!("{before}{p}"), rest, most - 1))
}

/// Whether a tail is nothing or the copula.
fn copula(before: &str, tail: &str) -> bool {
    if tail.is_empty() {
        return true;
    }
    let one = is_syllable(before);
    // It loses its first syllable after a vowel: `기록이다`, but `메모다`. With a name of one syllable
    // that would be another word more often than not (`차다`, `차고`).
    let open = before
        .chars()
        .next_back()
        .is_some_and(|c| is_hangul(c) && (c as u32 - 0xAC00) % 28 == 0);
    // After a vowel these make another noun: `소비자`, `청소기`.
    let suffix = tail.starts_with('자') || tail.starts_with('기');
    let ending = |rest: &str| {
        ENDINGS
            .iter()
            .filter_map(|e| rest.strip_prefix(e))
            .any(|rest| particles(rest, 2))
    };
    if tail.strip_prefix('이').is_some_and(ending) || open && !one && !suffix && ending(tail) {
        return true;
    }
    // Contracted with the ending, or in the past or future: nothing else begins like this.
    if ["이었", "이겠", "이에요", "입니", "였", "예요"]
        .iter()
        .any(|p| tail.starts_with(p))
    {
        return true;
    }
    let forms: &[&str] = if one {
        &["인", "일지", "일까", "일수록", "임", "들"]
    } else {
        &["인", "일", "일지", "일까", "일수록", "임", "들", "등"]
    };
    forms
        .iter()
        .chain(&["인데", "인지", "인가"])
        .filter_map(|f| tail.strip_prefix(f))
        .any(|rest| particles(rest, 2))
}

fn particles(tail: &str, most: usize) -> bool {
    tail.is_empty()
        || most > 0
            && PARTICLES
                .iter()
                .filter_map(|p| tail.strip_prefix(p))
                .any(|rest| particles(rest, most - 1))
}

#[rustfmt::skip]
const PARTICLES: &[&str] = &[
    "은", "는", "이", "가", "을", "를", "의", "에", "와", "과", "로", "도", "만", "나", "랑", "야", "란", "든", "뿐", "께",
    "으로", "에서", "에게", "한테", "께서", "까지", "부터", "보다", "처럼", "마다", "대로", "만큼", "마저", "조차", "밖에", "하고",
    "커녕", "같이", "로서", "로써", "라도", "라는", "라고", "이나", "이란", "이랑", "이라", "나마", "이나마", "이라도", "이라는",
    "이라고", "으로서", "으로써", "에게서", "한테서", "에다", "에다가", "쯤", "씩", "이든", "든지", "이든지", "야말로", "이야말로", "치고", "요", "이요", "끼리",
    // Run together with `는`.
    "엔", "에선", "에겐", "에게선", "한텐", "한테선", "께선", "론", "으론", "로선", "으로선", "로썬", "으로썬",
    "까진", "부턴", "보단", "하곤", "라곤", "이라곤",
];

/// What follows `이` of the copula.
#[rustfmt::skip]
const ENDINGS: &[&str] = &[
    "다", "고", "며", "면", "면서", "지", "지만", "지요", "죠", "자", "니", "니까", "냐", "네", "네요", "던", "든", "든지", "거나",
    "라", "라서", "라면", "라며", "라던", "어서", "어도", "어야", "여서", "여도", "여야", "므로", "더라도", "려면", "다만",
    "기", "기에", "긴", "구나", "군요", "야", "라니", "거든", "잖아",
];

/// A clipped start of a document's first paragraph of text, for a one-line description.
pub(super) fn lead(text: &str, offset: usize, reading: &Reading) -> String {
    let after = reading.front_matter.map_or(0, |r| r.end - offset);
    let first = text[after..]
        .split("\n\n")
        .map(str::trim)
        .find(|p| !p.is_empty() && !p.starts_with('#') && !p.starts_with("---"))
        .unwrap_or("");
    find::excerpt(&nfc(first), &HashMap::new())
}
