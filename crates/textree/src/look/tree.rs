//! The hierarchy, with what does not fit folded to counts.

use std::collections::{BTreeMap, VecDeque};

use serde::Serialize;

use super::size::Room;
use super::{check_room, folder_path, is_under, too_small, LookError};
use crate::path::dir_of;
use crate::{NodeKind, Snapshot};

/// What part of the hierarchy to see. Without `depth` and `max_tokens` it is all of it.
#[derive(Clone, Debug, Default)]
pub struct TreeRequest {
    /// Start at this folder; the root when left out.
    pub path: Option<String>,
    /// How many levels of folders to open (1: what is directly in the folder).
    pub depth: Option<usize>,
    /// Leave out this many of what is directly in the folder: the `next` of an earlier answer.
    pub skip: usize,
    pub max_tokens: Option<usize>,
}

/// A node. A folder that is not opened has `folded` in place of `children`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TreeNode {
    pub path: String,
    pub kind: NodeKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub children: Option<Vec<TreeNode>>,
    /// How many documents lie under a folder that is not opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folded: Option<usize>,
    /// On the folder asked for: the `skip` that gives what comes after these.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
    /// On the folder asked for, with `next`: how many things are left in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<usize>,
}

/// The hierarchy from a folder. Folders open level by level, in path order, each whole or not at
/// all; only the folder that was asked for can be shown in part.
pub fn tree(snapshot: &Snapshot, request: &TreeRequest) -> Result<TreeNode, LookError> {
    if let Some(max) = request.max_tokens {
        check_room(max)?;
    }
    if request.depth == Some(0) {
        return Err(LookError::Usage("depth: at least 1".to_string()));
    }
    let root = folder_path(snapshot, request.path.as_deref())?;
    let mut nodes: Vec<(&str, NodeKind)> = snapshot
        .nodes
        .iter()
        .map(|n| (n.path.as_str(), n.kind))
        .collect();
    nodes.sort_by(|a, b| a.0.cmp(b.0));
    let mut inside: BTreeMap<&str, Vec<(&str, NodeKind)>> = BTreeMap::new();
    for (path, kind) in &nodes {
        inside.entry(dir_of(path)).or_default().push((path, *kind));
    }
    let documents_under = |folder: &str| {
        nodes
            .iter()
            .filter(|(p, k)| *k == NodeKind::Document && is_under(p, folder))
            .count()
    };
    let leaf = |path: &str, kind: NodeKind| TreeNode {
        path: path.to_string(),
        kind,
        title: (kind == NodeKind::Document)
            .then(|| snapshot.document(path))
            .flatten()
            .and_then(|(_, _, _, reading)| {
                let heading = reading.headings.iter().find(|h| h.level == 1)?;
                Some(heading.text.clone())
            }),
        children: None,
        folded: (kind == NodeKind::Collection).then(|| documents_under(path)),
        next: None,
        left: None,
    };
    let children_of = |folder: &str| -> Vec<TreeNode> {
        inside
            .get(folder)
            .into_iter()
            .flatten()
            .map(|(p, k)| leaf(p, *k))
            .collect()
    };

    let mut room = Room::new(request.max_tokens.unwrap_or(usize::MAX));
    let mut top = leaf(&root, NodeKind::Collection);
    top.folded = None;
    room.take(&TreeNode {
        children: Some(Vec::new()),
        next: Some(nodes.len()),
        left: Some(nodes.len()),
        ..top.clone()
    });
    // Opened folders by path; put together at the end.
    let mut opened: BTreeMap<String, Vec<TreeNode>> = BTreeMap::new();
    let mut queue: VecDeque<(String, usize)> = VecDeque::new();

    let direct = children_of(&root);
    let count = direct.len();
    let mut shown = Vec::new();
    for child in direct.into_iter().skip(request.skip) {
        if !room.take(&child) {
            if shown.is_empty() {
                return Err(too_small());
            }
            let next = request.skip + shown.len();
            top.next = Some(next);
            top.left = Some(count - next);
            break;
        }
        shown.push(child);
    }
    let deeper = |children: &[TreeNode], depth: usize, queue: &mut VecDeque<(String, usize)>| {
        for c in children.iter().filter(|c| c.kind == NodeKind::Collection) {
            queue.push_back((c.path.clone(), depth));
        }
    };
    deeper(&shown, 2, &mut queue);
    opened.insert(root.clone(), shown);
    while let Some((folder, depth)) = queue.pop_front() {
        if request.depth.is_some_and(|max| depth > max) {
            continue;
        }
        let children = children_of(&folder);
        // `"children":[]` takes about the room of the `"folded":n` it replaces.
        let cost: usize = children.iter().map(Room::units_of).sum::<usize>() + 12;
        if !room.take_units(cost) {
            continue;
        }
        deeper(&children, depth + 1, &mut queue);
        opened.insert(folder, children);
    }
    fn assemble(node: &mut TreeNode, opened: &mut BTreeMap<String, Vec<TreeNode>>) {
        if let Some(mut children) = opened.remove(&node.path) {
            for child in children
                .iter_mut()
                .filter(|c| c.kind == NodeKind::Collection)
            {
                assemble(child, opened);
            }
            node.children = Some(children);
            node.folded = None;
        }
    }
    assemble(&mut top, &mut opened);
    Ok(top)
}
