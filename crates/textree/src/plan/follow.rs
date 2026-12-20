//! Where a link that comes from outside the hierarchy has to point after a change.
//!
//! A change rewrites the links of the documents in the hierarchy. Links elsewhere — in documents
//! kept in another place, bookmarks, addresses that were published — are their owner's to change,
//! and this says to what.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::restructure::heading_for;
use super::{in_subtree, plan, Plan, Snapshot};
use crate::anchors::anchors_of;
use crate::change::{ChangeSet, Op, PlanError, Policy};
use crate::graph::Graph;
use crate::path::{encode_destination, fold, percent_decode, resolve_relative, stored_spelling};
use crate::port::{content_version, Node, NodeKind};
use crate::read::read_document;

/// What a link names: a document, an asset or a folder by its path in the hierarchy, and perhaps a
/// heading of a document — its text, or the anchor a rendered page has for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
}

/// What a change does to a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fate {
    /// It can stay as it is.
    Same,
    /// It has to be written as `to`.
    Moved,
    /// The document is there, at `to`, without the heading.
    HeadingGone,
    /// What it named is not there any more.
    Gone,
    /// It named nothing before the change either.
    Unknown,
}

/// A link and what a change does to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Followed {
    pub link: Place,
    pub fate: Fate,
    /// Where it has to point after the change; none when there is no such place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Place>,
}

/// Where each link has to point once `planned` is written, in the order they were given.
/// `snapshot` is the hierarchy the plan was made on. A heading that the document did not have
/// before the change stays with the document as it was written.
pub fn follow(
    snapshot: &Snapshot,
    planned: &Plan,
    links: &[Place],
) -> Result<Vec<Followed>, PlanError> {
    let kinds: HashMap<&str, NodeKind> = super::kinds_of(snapshot);
    let before: Vec<Option<Named>> = links
        .iter()
        .map(|link| {
            let given = link.path.trim_end_matches('/');
            let path = if kinds.contains_key(given) {
                given.to_string()
            } else {
                stored_spelling(kinds.keys().copied(), given)
            };
            let kind = *kinds.get(path.as_str())?;
            let anchor = link.heading.as_deref().and_then(|heading| {
                let anchors = anchors_in(snapshot, &path);
                heading_for(heading, &anchors).map(|i| anchors[i].clone())
            });
            Some(Named { path, kind, anchor })
        })
        .collect();

    let changes = &planned.changes;
    let restructured = matches!(changes.ops[..], [Op::Split { .. } | Op::Merge { .. }]);
    let mut after: Vec<Option<At>> = before
        .iter()
        .map(|b| {
            let b = b.as_ref()?;
            Some((after_moves(changes, &b.path)?, b.anchor.clone()))
        })
        .collect();
    if restructured {
        // Sections went to other documents. The engine knows where links to them go: ask it.
        let asked: Vec<usize> = (0..links.len())
            .filter(|i| matches!(&before[*i], Some(b) if b.kind == NodeKind::Document))
            .collect();
        let named: Vec<&Named> = asked.iter().filter_map(|i| before[*i].as_ref()).collect();
        let there = |path: &str| planned.expected.documents.iter().any(|d| d.path == path);
        for (n, place) in rewritten(snapshot, &changes.ops[0], &named)? {
            if there(&place.0) {
                after[asked[n]] = Some(place);
            }
        }
    }

    Ok(links
        .iter()
        .zip(before)
        .zip(after)
        .map(|((link, before), after)| settle(link, before, after, &planned.expected))
        .collect())
}

/// A path and the anchor of a heading there.
type At = (String, Option<String>);

/// What a link names now.
struct Named {
    path: String,
    kind: NodeKind,
    /// The anchor of the heading; none when it names no heading of the document.
    anchor: Option<String>,
}

fn settle(link: &Place, before: Option<Named>, after: Option<At>, expected: &Graph) -> Followed {
    let say = |fate, to| Followed {
        link: link.clone(),
        fate,
        to,
    };
    let Some(before) = before else {
        return say(Fate::Unknown, None);
    };
    let Some((path, anchor)) = after else {
        return say(Fate::Gone, None);
    };
    if let (NodeKind::Document, Some(anchor)) = (before.kind, &anchor) {
        if heading_for(anchor, &anchors_after(expected, &path)).is_none() {
            return say(
                Fate::HeadingGone,
                Some(Place {
                    path,
                    heading: None,
                }),
            );
        }
    }
    let same = path == before.path && anchor == before.anchor;
    // The heading stays as it was written as long as it names the same one.
    let heading = if anchor == before.anchor {
        link.heading.clone()
    } else {
        anchor
    };
    let path = if same { link.path.clone() } else { path };
    say(
        if same { Fate::Same } else { Fate::Moved },
        Some(Place { path, heading }),
    )
}

/// Where a node is after the moves, deletions and removed folders of a change.
fn after_moves(changes: &ChangeSet, path: &str) -> Option<String> {
    let mut now = path.to_string();
    for m in &changes.moves {
        if in_subtree(&now, &m.from) {
            now = format!("{}{}", m.to, &now[m.from.len()..]);
        }
    }
    let gone =
        changes.deletes.iter().any(|d| d.path == now) || changes.remove_folders.contains(&now);
    (!gone).then_some(now)
}

/// Where the engine points the links of a document in the root that names each of these, when a
/// document is split or documents are merged; with which one it is.
fn rewritten(
    snapshot: &Snapshot,
    op: &Op,
    named: &[&Named],
) -> Result<Vec<(usize, At)>, PlanError> {
    // One link on every second line, so the line tells which one it is.
    let mut text = String::new();
    for n in named {
        text.push_str("[link](");
        text.push_str(&encode_destination(&n.path, false));
        if let Some(anchor) = &n.anchor {
            text.push('#');
            text.push_str(anchor);
        }
        text.push_str(")\n\n");
    }
    let probe = unused_name(snapshot);
    let with_probe = with_document(snapshot, &probe, &text);
    let planned = plan(&with_probe, op, &Policy::default())?;
    let written = planned.changes.writes.iter().find(|w| w.path == probe);
    let reading = read_document(written.map_or(&text, |w| &w.content), 0);
    Ok(reading
        .links
        .iter()
        .map(|link| {
            let path = resolve_relative("", &percent_decode(&link.target)).unwrap_or_default();
            ((link.line - 1) / 2, (path, link.heading.clone()))
        })
        .collect())
}

fn unused_name(snapshot: &Snapshot) -> String {
    let taken = |stem: &str| {
        snapshot.nodes.iter().any(|n| {
            let path = fold(&n.path);
            path == stem || path == format!("{stem}.md")
        })
    };
    (0..)
        .map(|n| format!("links-from-outside-{n}"))
        .find(|stem| !taken(stem))
        .map(|stem| format!("{stem}.md"))
        .expect("a hierarchy has finitely many names")
}

fn with_document(snapshot: &Snapshot, path: &str, text: &str) -> Snapshot {
    let mut nodes = snapshot.nodes.clone();
    nodes.push(Node {
        path: path.to_string(),
        kind: NodeKind::Document,
        version: content_version(text.as_bytes()),
    });
    let mut files = snapshot.files.clone();
    files.insert(path.to_string(), text.as_bytes().to_vec());
    let mut readings = snapshot.readings.clone();
    readings.insert(path.to_string(), (0, read_document(text, 0)));
    Snapshot {
        nodes,
        files,
        readings,
        unreadable: snapshot.unreadable.clone(),
    }
}

fn anchors_in(snapshot: &Snapshot, path: &str) -> Vec<String> {
    snapshot.readings.get(path).map_or_else(Vec::new, |(_, r)| {
        let titles: Vec<&str> = r.headings.iter().map(|h| h.text.as_str()).collect();
        anchors_of(&titles)
    })
}

fn anchors_after(expected: &Graph, path: &str) -> Vec<String> {
    let document = expected.documents.iter().find(|d| d.path == path);
    document.map_or_else(Vec::new, |d| {
        let titles: Vec<&str> = d.headings.iter().map(|h| h.text.as_str()).collect();
        anchors_of(&titles)
    })
}
