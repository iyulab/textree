//! Where a hierarchy may want tidying: what is wide, deep, long, or said more than once.
//!
//! Only counts are given, largest first. Nothing says what to do about them, and no value is
//! called too large unless the request says from where.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::prepare::{blocks, comparable};
use super::size::Room;
use super::{check_room, folder_path, is_under, sections, too_small, LookError};
use crate::path::{dir_of, fold, name_of, stem_of};
use crate::{NodeKind, Snapshot};

/// The measures, in the order they are answered.
pub const MEASURES: [&str; 4] = ["wide", "deep", "long", "repeated"];

/// The most documents named for one repeated text.
const NAMED: usize = 5;

/// What to measure. Each `over_…` leaves out what is not above it.
#[derive(Clone, Debug, Default)]
pub struct ReviewRequest {
    /// Only this folder and what is under it.
    pub path: Option<String>,
    /// Only this one of [`MEASURES`].
    pub measure: Option<String>,
    /// Documents and folders directly in a folder.
    pub over_children: Option<usize>,
    /// Pieces of a document's path.
    pub over_depth: Option<usize>,
    /// Characters of a document.
    pub over_chars: Option<usize>,
    /// Characters that are there again.
    pub over_repeated: Option<usize>,
    /// Leave out this many of the largest; needs `measure`.
    pub skip: usize,
    pub max_tokens: usize,
}

/// A folder by what is directly in it: documents and folders, its own document not counted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Wide {
    pub path: String,
    pub children: usize,
}

/// A folder by how deep its documents are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Deep {
    pub path: String,
    /// Pieces of the path of a document directly in it: 1 at the root.
    pub depth: usize,
    pub documents: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Long {
    pub path: String,
    pub chars: usize,
    pub sections: usize,
}

/// Paragraphs that the same documents all have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Repeated {
    pub documents: Vec<String>,
    /// How many more documents have them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<usize>,
    pub paragraphs: usize,
    /// Characters beyond the first time they are said.
    pub chars: usize,
    /// Where the first of them is in the first document.
    pub line: usize,
}

/// How many there are of each measure after the ones shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Left {
    #[serde(skip_serializing_if = "is_zero")]
    pub wide: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub deep: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub long: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub repeated: usize,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // what serde calls
fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Each measure largest first. One that was not asked for is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Review {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wide: Option<Vec<Wide>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deep: Option<Vec<Deep>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long: Option<Vec<Long>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeated: Option<Vec<Repeated>>,
    /// What did not fit: ask for one measure, with `skip`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Left>,
    /// Documents that could not be read, so their text is not measured.
    #[serde(skip_serializing_if = "is_zero")]
    pub unreadable: usize,
}

pub fn review(snapshot: &Snapshot, request: &ReviewRequest) -> Result<Review, LookError> {
    check_room(request.max_tokens)?;
    let one = request.measure.as_deref();
    if let Some(m) = one.filter(|m| !MEASURES.contains(m)) {
        return Err(LookError::Usage(format!(
            "measure: {m:?} is not one of {}",
            MEASURES.join(", ")
        )));
    }
    if request.skip > 0 && one.is_none() {
        return Err(LookError::Usage("skip: needs a measure".to_string()));
    }
    let folder = folder_path(snapshot, request.path.as_deref())?;
    let asked = |m: &str| one.map_or(true, |o| o == m);

    let mut out = Review {
        unreadable: snapshot
            .unreadable
            .iter()
            .filter(|u| is_under(&u.path, &folder))
            .count(),
        ..Review::default()
    };
    let mut room = Room::new(request.max_tokens);
    let all = snapshot.nodes.len();
    room.take(&Review {
        wide: Some(Vec::new()),
        deep: Some(Vec::new()),
        long: Some(Vec::new()),
        repeated: Some(Vec::new()),
        left: Some(Left {
            wide: all,
            deep: all,
            long: all,
            repeated: all,
        }),
        unreadable: out.unreadable,
    });
    let mut left = Left::default();
    // The largest of a measure, as many as its part of the room takes; what one does not use
    // goes to the ones after it.
    let mut parts = one.map_or(MEASURES.len(), |_| 1);
    if asked("wide") {
        let items = wide(snapshot, &folder, request.over_children);
        out.wide = Some(fit(
            items,
            request.skip,
            &mut room,
            &mut parts,
            &mut left.wide,
        ));
    }
    if asked("deep") {
        let items = deep(snapshot, &folder, request.over_depth);
        out.deep = Some(fit(
            items,
            request.skip,
            &mut room,
            &mut parts,
            &mut left.deep,
        ));
    }
    if asked("long") {
        let items = long(snapshot, &folder, request.over_chars);
        out.long = Some(fit(
            items,
            request.skip,
            &mut room,
            &mut parts,
            &mut left.long,
        ));
    }
    if asked("repeated") {
        let items = repeated(snapshot, &folder, request.over_repeated);
        let shown = fit(
            items,
            request.skip,
            &mut room,
            &mut parts,
            &mut left.repeated,
        );
        out.repeated = Some(shown);
    }
    if left != Left::default() {
        let nothing = [
            out.wide.as_ref().map_or(true, Vec::is_empty),
            out.deep.as_ref().map_or(true, Vec::is_empty),
            out.long.as_ref().map_or(true, Vec::is_empty),
            out.repeated.as_ref().map_or(true, Vec::is_empty),
        ];
        if nothing.iter().all(|empty| *empty) {
            return Err(too_small());
        }
        out.left = Some(left);
    }
    Ok(out)
}

fn fit<T: Serialize>(
    items: Vec<T>,
    skip: usize,
    room: &mut Room,
    parts: &mut usize,
    left: &mut usize,
) -> Vec<T> {
    let mut part = room.share(*parts);
    *parts = parts.saturating_sub(1).max(1);
    let count = items.len().saturating_sub(skip);
    let mut shown = Vec::new();
    for item in items.into_iter().skip(skip) {
        if !part.take(&item) {
            break;
        }
        room.take(&item);
        shown.push(item);
    }
    *left = count - shown.len();
    shown
}

fn above(value: usize, over: Option<usize>) -> bool {
    over.map_or(true, |over| value > over)
}

/// Whether the folder itself or something under it.
fn is_in(path: &str, folder: &str) -> bool {
    path == folder || is_under(path, folder)
}

/// The document a folder has for itself: `name/name.md`.
fn is_own_document(path: &str) -> bool {
    let folder = dir_of(path);
    !folder.is_empty() && fold(stem_of(name_of(path))) == fold(name_of(folder))
}

fn wide(snapshot: &Snapshot, folder: &str, over: Option<usize>) -> Vec<Wide> {
    let mut children: BTreeMap<&str, usize> = BTreeMap::new();
    for node in &snapshot.nodes {
        let counts = match node.kind {
            NodeKind::Collection => true,
            NodeKind::Document => !is_own_document(&node.path),
            NodeKind::Asset => false,
        };
        if counts {
            *children.entry(dir_of(&node.path)).or_default() += 1;
        }
    }
    let mut out: Vec<Wide> = children
        .into_iter()
        .filter(|(path, n)| is_in(path, folder) && above(*n, over))
        .map(|(path, children)| Wide {
            path: path.to_string(),
            children,
        })
        .collect();
    out.sort_by(|a, b| {
        b.children
            .cmp(&a.children)
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

fn deep(snapshot: &Snapshot, folder: &str, over: Option<usize>) -> Vec<Deep> {
    let mut documents: BTreeMap<&str, usize> = BTreeMap::new();
    for node in &snapshot.nodes {
        if node.kind == NodeKind::Document {
            *documents.entry(dir_of(&node.path)).or_default() += 1;
        }
    }
    let mut out: Vec<Deep> = documents
        .into_iter()
        .map(|(path, documents)| Deep {
            path: path.to_string(),
            depth: 1 + path.split('/').filter(|p| !p.is_empty()).count(),
            documents,
        })
        .filter(|d| is_in(&d.path, folder) && above(d.depth, over))
        .collect();
    out.sort_by(|a, b| b.depth.cmp(&a.depth).then_with(|| a.path.cmp(&b.path)));
    out
}

fn long(snapshot: &Snapshot, folder: &str, over: Option<usize>) -> Vec<Long> {
    let mut out: Vec<Long> = snapshot
        .documents()
        .filter(|(path, ..)| is_under(path, folder))
        .map(|(path, text, offset, reading)| Long {
            path: path.to_string(),
            chars: text.chars().count(),
            sections: sections::all(text, offset, &reading.headings).len(),
        })
        .filter(|l| above(l.chars, over))
        .collect();
    out.sort_by(|a, b| b.chars.cmp(&a.chars).then_with(|| a.path.cmp(&b.path)));
    out
}

/// Texts that several documents have, grouped by which documents those are — so a text in very
/// many documents is one entry, not one for every two of them. Front matter and headings are not
/// compared, and a text a document has twice counts once.
fn repeated(snapshot: &Snapshot, folder: &str, over: Option<usize>) -> Vec<Repeated> {
    struct Text<'a> {
        chars: usize,
        /// The documents that have it, in path order, with the first line it is on.
        at: Vec<(&'a str, usize)>,
    }
    let mut texts: BTreeMap<String, Text> = BTreeMap::new();
    for (path, text, offset, reading) in snapshot.documents() {
        let body = reading.front_matter.as_ref().map_or(0, |r| r.end - offset);
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for block in blocks(&text[body..]).iter().filter(|b| !b.heading) {
            let same = comparable(block.text);
            if seen.contains(&same) {
                continue;
            }
            let entry = texts.entry(same.clone()).or_insert_with(|| Text {
                chars: same.chars().count(),
                at: Vec::new(),
            });
            entry.at.push((path, body + block.start));
            seen.insert(same);
        }
    }
    let mut groups: BTreeMap<Vec<&str>, (usize, usize, usize)> = BTreeMap::new();
    for text in texts.into_values().filter(|t| t.at.len() > 1) {
        let start = text.at[0].1;
        let documents: Vec<&str> = text.at.iter().map(|(path, _)| *path).collect();
        if !documents.iter().any(|d| is_under(d, folder)) {
            continue;
        }
        let again = text.chars * (documents.len() - 1);
        let (paragraphs, chars, first) = groups.entry(documents).or_insert((0, 0, start));
        *paragraphs += 1;
        *chars += again;
        *first = start.min(*first);
    }
    let mut out: Vec<Repeated> = groups
        .into_iter()
        .filter(|(_, (_, chars, _))| above(*chars, over))
        .map(|(documents, (paragraphs, chars, start))| {
            let text = snapshot.document(documents[0]).map_or("", |d| d.1);
            Repeated {
                more: (documents.len() > NAMED).then(|| documents.len() - NAMED),
                paragraphs,
                chars,
                line: text[..start].matches('\n').count() + 1,
                documents: documents
                    .into_iter()
                    .take(NAMED)
                    .map(String::from)
                    .collect(),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.chars
            .cmp(&a.chars)
            .then_with(|| a.documents.cmp(&b.documents))
    });
    out
}
