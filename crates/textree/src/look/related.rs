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

    let names = Names::of(snapshot);
    for m in names.in_text(text, offset, reading) {
        if m.path != path && within(&m.range) {
            let said = line_text(text, m.range.start - offset);
            note(&mut items, &m.path, "mentions", m.line, said);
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

/// The names documents go by: titles and file names that only one document carries, and the other
/// names a document gives itself (`aliases` in its front matter) that no other one has.
pub(super) struct Names {
    /// Folded name → the document.
    names: BTreeMap<String, String>,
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
    pub path: String,
    /// As it is written there.
    pub name: String,
    pub range: Range,
    pub line: usize,
}

impl Names {
    pub fn of(snapshot: &Snapshot) -> Names {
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
        Names {
            names: owners
                .into_iter()
                .filter(|(_, paths)| paths.len() == 1)
                .filter_map(|(name, paths)| Some((name, paths.first()?.to_string())))
                .collect(),
        }
    }

    fn only(&self, path: &str) -> Names {
        Names {
            names: self
                .names
                .iter()
                .filter(|(_, p)| *p == path)
                .map(|(n, p)| (n.clone(), p.clone()))
                .collect(),
        }
    }

    /// Where the names are written in a document's running text, outside links. Where one name
    /// holds another (`soil test` and `soil`), the longer is meant.
    pub fn in_text(&self, text: &str, offset: usize, reading: &Reading) -> Vec<Mention> {
        let mut out: Vec<Mention> = Vec::new();
        if self.names.is_empty() {
            return out;
        }
        let mut by_first: HashMap<char, Vec<(&String, &String)>> = HashMap::new();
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
                let mut here: Vec<(&String, &String, usize)> = Vec::new();
                for (i, first) in folded.char_indices() {
                    for (name, path) in by_first.get(&first).into_iter().flatten() {
                        if folded[i..].starts_with(name.as_str())
                            && stands_alone(&folded, i, i + name.len(), name)
                        {
                            here.push((name, path, i));
                        }
                    }
                }
                here.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.2.cmp(&b.2)));
                for (name, path, i) in here {
                    let span = (i, i + name.len());
                    if taken.iter().any(|t| span.0 < t.1 && t.0 < span.1) {
                        continue;
                    }
                    taken.push(span);
                    // Folding keeps the order of the text but not its lengths: the place is found
                    // again in the text as written.
                    let position = at + unfolded(piece, i);
                    let end = at + unfolded(piece, i + name.len());
                    let in_link = reading.links.iter().chain(&reading.anchors).any(|l| {
                        l.range.start <= position + offset && position + offset < l.range.end
                    });
                    if in_link {
                        continue;
                    }
                    line += text[counted..at].matches('\n').count();
                    counted = at;
                    out.push(Mention {
                        path: path.clone(),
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

/// Whether a name says which document is meant: not a word every folder has a file for, and not
/// so short that it turns up by chance.
fn tells(name: &str) -> bool {
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    let paired = name.chars().filter(|c| words::is_paired(*c)).count();
    !matches!(name, "readme" | "index") && (paired >= 2 || letters >= 4)
}

/// Whether a name at a place is a word of its own there. Hangul may have a particle joined to it.
fn stands_alone(text: &str, start: usize, end: usize, name: &str) -> bool {
    let joined = |a: Option<char>, b: Option<char>| match (a, b) {
        (Some(a), Some(b)) => {
            a.is_alphanumeric() && b.is_alphanumeric() && words::is_paired(a) == words::is_paired(b)
        }
        _ => false,
    };
    if joined(text[..start].chars().next_back(), name.chars().next()) {
        return false;
    }
    let last = name.chars().next_back();
    if last.is_some_and(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)) {
        let tail: String = text[end..]
            .chars()
            .take_while(|c| ('\u{AC00}'..='\u{D7A3}').contains(c))
            .collect();
        return tail.is_empty() || PARTICLES.contains(&tail.as_str());
    }
    if last.is_some_and(words::is_paired) {
        return true;
    }
    !joined(last, text[end..].chars().next())
}

const PARTICLES: &[&str] = &[
    "은",
    "는",
    "이",
    "가",
    "을",
    "를",
    "의",
    "에",
    "와",
    "과",
    "로",
    "도",
    "만",
    "나",
    "랑",
    "으로",
    "에서",
    "에게",
    "까지",
    "부터",
    "보다",
    "처럼",
    "마다",
    "이나",
    "이란",
    "이라",
    "라는",
    "에는",
    "에도",
    "와는",
    "과는",
    "에서는",
    "에서도",
    "으로는",
    "이라는",
    "로는",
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
