//! Planning a change: from an operation and a snapshot of the hierarchy to a checked
//! [`ChangeSet`].
//!
//! Planning is pure. It reads a [`Snapshot`], works out where every node ends up, re-resolves
//! every link of every document against the hierarchy as it would be, and rewrites exactly the
//! links whose meaning would otherwise change — nothing else in a document is touched. The
//! result is then checked by rebuilding the relation graph of the planned state and comparing
//! it with the graph of the current state.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range as StdRange;

use crate::change::{
    nodes_fingerprint, BrokenRef, ChangeSet, Delete, Move, Op, Permissions, PlanError, Policy,
    ReadVersion, Rewrite, Violation, Write,
};
use crate::graph::{build_graph, Graph};
use crate::path::{
    dir_of, encode_destination, is_external, name_of, outside_location, percent_decode,
    relative_between, relative_to_outside, stem_of,
};
use crate::port::{Issue, Listing, Node, NodeKind, ReadPort};
use crate::read::{read_document, RawLink, Reading, Syntax};
use crate::resolve::{Index, Resolution};

pub(crate) mod follow;
mod keep;
pub(crate) mod restructure;

use keep::Keep;

/// What planning needs to know about a hierarchy: its nodes and every readable document.
pub struct Snapshot {
    pub nodes: Vec<Node>,
    files: BTreeMap<String, Vec<u8>>,
    readings: BTreeMap<String, (usize, Reading)>,
    /// Documents that could not be read, with why.
    pub unreadable: Vec<Issue>,
}

impl Snapshot {
    /// Reads every document of the hierarchy.
    pub fn read(port: &dyn ReadPort) -> Snapshot {
        let listing = port.list();
        let mut files = BTreeMap::new();
        let mut readings = BTreeMap::new();
        let mut unreadable = listing.issues.clone();
        for node in listing
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Document)
        {
            let bytes = match port.read(&node.path) {
                Ok(bytes) => bytes,
                Err(message) => {
                    unreadable.push(Issue {
                        path: node.path.clone(),
                        message: format!("cannot read: {message}"),
                    });
                    continue;
                }
            };
            let (offset, body) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
                Some(rest) => (3, rest),
                None => (0, &bytes[..]),
            };
            match std::str::from_utf8(body) {
                Ok(text) => {
                    readings.insert(node.path.clone(), (offset, read_document(text, offset)));
                    files.insert(node.path.clone(), bytes);
                }
                Err(_) => unreadable.push(Issue {
                    path: node.path.clone(),
                    message: "cannot read: not valid UTF-8".to_string(),
                }),
            }
        }
        Snapshot {
            nodes: listing.nodes,
            files,
            readings,
            unreadable,
        }
    }

    /// The paths of [`Snapshot::documents`].
    pub(crate) fn paths(&self) -> impl Iterator<Item = &str> {
        self.readings.keys().map(String::as_str)
    }

    /// The documents that could be read, in path order: path, text without a byte order mark,
    /// the length of that mark (what positions in the reading are offset by), and the reading.
    pub(crate) fn documents(&self) -> impl Iterator<Item = (&str, &str, usize, &Reading)> {
        self.readings.keys().filter_map(|path| self.document(path))
    }

    /// One document of [`Snapshot::documents`].
    pub(crate) fn document(&self, path: &str) -> Option<(&str, &str, usize, &Reading)> {
        let (path, (offset, reading)) = self.readings.get_key_value(path)?;
        let text = std::str::from_utf8(&self.files[path][*offset..]).ok()?;
        Some((path, text, *offset, reading))
    }

    /// The relation graph of this state.
    pub fn graph(&self) -> Graph {
        build_graph(&SnapshotStore {
            nodes: &self.nodes,
            files: &self.files,
        })
    }
}

/// A read port over nodes and document bytes held in memory.
struct SnapshotStore<'a> {
    nodes: &'a [Node],
    files: &'a BTreeMap<String, Vec<u8>>,
}

impl ReadPort for SnapshotStore<'_> {
    fn list(&self) -> Listing {
        Listing {
            nodes: self.nodes.to_vec(),
            issues: Vec::new(),
        }
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| "not read".to_string())
    }
}

/// A planned change together with the graph the hierarchy will have after it.
#[derive(Clone, Debug)]
pub struct Plan {
    pub changes: ChangeSet,
    pub expected: Graph,
    /// Bytes of link text an operation on one document's text rewrites, to count several together.
    link_bytes: usize,
}

/// One edit to a document: replace a byte range.
#[derive(Clone, Debug)]
struct Edit {
    span: StdRange<usize>,
    replacement: String,
    /// For a link: the link as written and its range; for a definition: the definition.
    unit: StdRange<usize>,
    line: usize,
    reason: Option<String>,
    /// Whether the plan lists it as a rewritten link (heading markers and the like are not).
    show: bool,
}

/// Plans one operation.
pub fn plan(snapshot: &Snapshot, op: &Op, policy: &Policy) -> Result<Plan, PlanError> {
    let mut v = Vec::new();
    for issue in &snapshot.unreadable {
        v.push(Violation {
            invariant: "I2",
            path: issue.path.clone(),
            line: None,
            message: format!("{} — links in it cannot be checked", issue.message),
        });
    }
    if !v.is_empty() {
        return Err(PlanError::Refused(v));
    }
    // Paths name nodes as the store spells them, whichever normalization form they were typed in.
    let op = &stored_op(snapshot, op);
    // First what is to be left alone: no other way of making the change would do.
    let keep = Keep::new(&policy.keep)?;
    refuse(keep.against(snapshot, std::slice::from_ref(op)))?;
    let mut planned = plan_op(snapshot, op, policy)?;
    refuse(keep.against_changes(&planned.changes))?;
    // The plan records the permission it relies on: `break_links` only when it does leave a
    // link broken, so a plan cannot be made to claim a permission it never needed.
    let break_links = policy.break_links && {
        let strict = Policy {
            break_links: false,
            ..policy.clone()
        };
        plan_op(snapshot, op, &strict).is_err()
    };
    planned.changes.ops = vec![op.clone()];
    planned.changes.policy = Permissions { break_links };
    Ok(planned)
}

fn refuse(violations: Vec<Violation>) -> Result<(), PlanError> {
    if violations.is_empty() {
        Ok(())
    } else {
        Err(PlanError::Refused(violations))
    }
}

/// The operation with each path in the spelling the hierarchy stores it in.
fn stored_op(snapshot: &Snapshot, op: &Op) -> Op {
    let spell = |p: &String| {
        crate::path::stored_spelling(snapshot.nodes.iter().map(|n| n.path.as_str()), p)
    };
    match op {
        Op::Move { from, to } => Op::Move {
            from: spell(from),
            to: spell(to),
        },
        Op::Delete { path } => Op::Delete { path: spell(path) },
        Op::Split { path, level } => Op::Split {
            path: spell(path),
            level: *level,
        },
        Op::Merge { into, from } => Op::Merge {
            into: spell(into),
            from: from.iter().map(spell).collect(),
        },
        Op::Add { path, content } => Op::Add {
            path: spell(path),
            content: content.clone(),
        },
        Op::Replace { path, content } => Op::Replace {
            path: spell(path),
            content: content.clone(),
        },
        Op::Append { path, content } => Op::Append {
            path: spell(path),
            content: content.clone(),
        },
        Op::EditSection {
            path,
            heading,
            content,
        } => Op::EditSection {
            path: spell(path),
            heading: heading.clone(),
            content: content.clone(),
        },
    }
}

fn plan_op(snapshot: &Snapshot, op: &Op, policy: &Policy) -> Result<Plan, PlanError> {
    match op {
        Op::Move { from, to } => plan_move(snapshot, from, to, policy),
        Op::Delete { path } => plan_delete(snapshot, path, policy),
        Op::Split { .. } | Op::Merge { .. } => restructure::plan(snapshot, op, policy),
        Op::Add { path, content } => plan_add(snapshot, path, content, policy),
        Op::Replace { path, content } => plan_replace(snapshot, path, content, policy),
        Op::Append { path, content } => {
            let old = existing_text(snapshot, path)?;
            let mut text = old;
            if !text.is_empty() {
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push('\n');
            }
            text.push_str(content.trim_start_matches('\n'));
            plan_replace(snapshot, path, &text, policy)
        }
        Op::EditSection {
            path,
            heading,
            content,
        } => {
            let text = edit_section_text(snapshot, path, heading, content)?;
            plan_replace(snapshot, path, &text, policy)
        }
    }
}

/// The text of an existing document (without a byte order mark).
fn existing_text(snap: &Snapshot, path: &str) -> Result<String, PlanError> {
    usage_path(path, "path")?;
    let Some(bytes) = snap.files.get(path) else {
        return Err(PlanError::Usage(format!("no such document: {path}")));
    };
    let body = bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(&bytes[..]);
    Ok(String::from_utf8_lossy(body).into_owned())
}

/// The document's text with the body of the section under `heading` replaced by `content`.
fn edit_section_text(
    snap: &Snapshot,
    path: &str,
    heading: &str,
    content: &str,
) -> Result<String, PlanError> {
    let text = existing_text(snap, path)?;
    let (offset, reading) = &snap.readings[path];
    let section = crate::look::sections::named(&text, *offset, &reading.headings, heading)
        .map_err(|why| PlanError::Usage(why.in_document(path, heading)))?;
    let (start, end) = (section.body, section.end);
    let mut body = content.trim_matches('\n').to_string();
    if !body.is_empty() {
        body.insert(0, '\n');
        body.push('\n');
    }
    if end < text.len() {
        body.push('\n');
    }
    let mut out = String::with_capacity(text.len() + content.len());
    out.push_str(&text[..start]);
    out.push_str(&body);
    out.push_str(&text[end..]);
    Ok(out)
}

/// Plans several operations as one change, one after another: each is planned on the hierarchy
/// as the ones before it leave it. Only operations that write the text of documents (add,
/// replace, append, edit_section) can be planned together, each on a different document.
pub fn plan_many(snapshot: &Snapshot, ops: &[Op], policy: &Policy) -> Result<Plan, PlanError> {
    match ops {
        [] => return Err(PlanError::Usage("no operations".to_string())),
        [op] => return plan(snapshot, op, policy),
        _ => {}
    }
    let mut targets = BTreeSet::new();
    for op in ops {
        let path = match op {
            Op::Add { path, .. }
            | Op::Replace { path, .. }
            | Op::Append { path, .. }
            | Op::EditSection { path, .. } => path,
            _ => return Err(PlanError::Usage(
                "a plan with several operations takes only add, replace, append and edit_section"
                    .to_string(),
            )),
        };
        if !targets.insert(crate::path::fold(path)) {
            return Err(PlanError::Usage(format!(
                "a plan with several operations writes each document once: {path}"
            )));
        }
    }
    let strict = Policy {
        break_links: false,
        ..policy.clone()
    };
    let mut current: Option<Snapshot> = None;
    let mut link_bytes = 0;
    let mut combined: Option<ChangeSet> = None;
    let mut expected = None;
    let mut stored = Vec::new();
    for op in ops {
        let snap = current.as_ref().unwrap_or(snapshot);
        let one = plan(snap, op, &strict)?;
        stored.extend(one.changes.ops.iter().cloned());
        let next = materialize(snap, &one.changes);
        link_bytes += one.link_bytes;
        combined = Some(match combined {
            None => one.changes,
            Some(mut all) => {
                for c in one.changes.creates {
                    all.creates.retain(|w| w.path != c.path);
                    all.creates.push(c);
                }
                for w in one.changes.writes {
                    if let Some(created) = all.creates.iter_mut().find(|c| c.path == w.path) {
                        created.content = w.content;
                    } else {
                        all.writes.retain(|x| x.path != w.path);
                        all.writes.push(w);
                    }
                }
                all.rewrites.extend(one.changes.rewrites);
                for b in one.changes.new_broken {
                    if !all.new_broken.contains(&b) {
                        all.new_broken.push(b);
                    }
                }
                for o in one.changes.orphaned {
                    if !all.orphaned.contains(&o) {
                        all.orphaned.push(o);
                    }
                }
                all
            }
        });
        expected = Some(one.expected);
        current = Some(next);
    }
    let mut changes = combined.expect("at least two operations");
    changes.ops = stored;
    changes.policy = Permissions { break_links: false };
    let expected = expected.expect("at least two operations");
    // What one operation left broken a later one may have mended.
    changes.new_broken.retain(|b| {
        expected
            .broken
            .iter()
            .any(|e| e.from == b.path && e.line == b.line && e.link == b.link)
    });
    // Each operation is within the limits by now; the change is all of them.
    let over = [
        (
            policy.max_touched,
            changes.creates.len() + changes.writes.len(),
            "touch",
            "nodes",
        ),
        (
            policy.max_changed_bytes,
            link_bytes,
            "rewrite",
            "bytes of links",
        ),
    ];
    refuse(
        over.into_iter()
            .filter_map(|(max, n, verb, what)| {
                let max = max.filter(|&max| n > max)?;
                Some(Violation {
                    invariant: "I4",
                    path: written_path(&ops[0]).to_string(),
                    line: None,
                    message: format!("would {verb} {n} {what}, the limit is {max}"),
                })
            })
            .collect(),
    )?;
    changes.creates.sort_by(|a, b| a.path.cmp(&b.path));
    changes.writes.sort_by(|a, b| a.path.cmp(&b.path));
    changes
        .rewrites
        .sort_by(|a, b| (&a.path, a.line, &a.before).cmp(&(&b.path, b.line, &b.before)));
    Ok(Plan {
        changes,
        expected,
        link_bytes,
    })
}

/// The document an operation that writes text is on.
fn written_path(op: &Op) -> &str {
    match op {
        Op::Add { path, .. }
        | Op::Replace { path, .. }
        | Op::Append { path, .. }
        | Op::EditSection { path, .. }
        | Op::Delete { path }
        | Op::Split { path, .. } => path,
        Op::Move { from, .. } => from,
        Op::Merge { into, .. } => into,
    }
}

/// The hierarchy as a change set of written texts (no moves or deletions) leaves it.
fn materialize(snap: &Snapshot, changes: &ChangeSet) -> Snapshot {
    let mut nodes = snap.nodes.clone();
    let mut files = snap.files.clone();
    for w in changes.creates.iter().chain(changes.writes.iter()) {
        let bytes = w.content.clone().into_bytes();
        let version = crate::port::content_version(&bytes);
        match nodes.iter_mut().find(|n| n.path == w.path) {
            Some(n) => n.version = version,
            None => {
                nodes.push(Node {
                    path: w.path.clone(),
                    kind: NodeKind::Document,
                    version,
                });
                let mut dir = dir_of(&w.path).to_string();
                while !dir.is_empty() {
                    if !nodes.iter().any(|n| n.path == dir) {
                        nodes.push(Node {
                            path: dir.clone(),
                            kind: NodeKind::Collection,
                            version: String::new(),
                        });
                    }
                    dir = dir_of(&dir).to_string();
                }
            }
        }
        files.insert(w.path.clone(), bytes);
    }
    Snapshot::read(&SnapshotStore {
        nodes: &nodes,
        files: &files,
    })
}

/// Why a plan that came from outside is not applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecheckError {
    /// What the plan was made against has changed (the paths that did).
    Stale(Vec<String>),
    /// A plan without operations (saved by an older version).
    NoOperations,
    /// The plan is not what its operations give on this hierarchy.
    NotMatching,
    /// The plan would change something that is to be left as it is, or more than the limits allow.
    NotAllowed(Vec<Violation>),
    /// A path to keep is not a path inside the root.
    Usage(String),
}

impl std::fmt::Display for RecheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecheckError::Stale(paths) => write!(f, "stale: {}", paths.join(", ")),
            RecheckError::NoOperations => write!(
                f,
                "refused [plan]: this plan was saved by an older version and has no operations; make it again"
            ),
            RecheckError::NotMatching => write!(
                f,
                "refused [plan]: the plan does not match what its operations produce on this folder"
            ),
            RecheckError::NotAllowed(violations) => {
                let lines: Vec<String> = violations.iter().map(ToString::to_string).collect();
                f.write_str(&lines.join("\n"))
            }
            RecheckError::Usage(message) => f.write_str(message),
        }
    }
}

/// Checks a plan that came from outside (a saved file, another process) against the hierarchy
/// before it is committed: first that nothing it read has changed, then that its operations,
/// planned again here, give exactly this plan. Only a plan the engine itself would make now is
/// returned, so nothing is written that the engine did not work out from the current state.
///
/// `host` is what is allowed now, whatever it was when the plan was made: what to keep
/// ([`Policy::keep`]) and the limits. Whether links may break is read from the plan instead.
pub fn recheck(
    snapshot: &Snapshot,
    changes: &ChangeSet,
    host: &Policy,
) -> Result<Plan, RecheckError> {
    let refused = |e: PlanError| match e {
        PlanError::Usage(message) => RecheckError::Usage(message),
        PlanError::Refused(violations) => RecheckError::NotAllowed(violations),
    };
    let keep = Keep::new(&host.keep).map_err(refused)?;
    let stale = crate::change::stale_paths(&snapshot.nodes, changes);
    if !stale.is_empty() {
        return Err(RecheckError::Stale(stale));
    }
    if changes.ops.is_empty() {
        return Err(RecheckError::NoOperations);
    }
    let policy = Policy {
        break_links: changes.policy.break_links,
        ..Policy::default()
    };
    match plan_many(snapshot, &changes.ops, &policy) {
        Ok(planned) if planned.changes == *changes => {
            refuse(keep.against(snapshot, &changes.ops)).map_err(refused)?;
            refuse(keep.against_changes(changes)).map_err(refused)?;
            if host.max_touched.is_some() || host.max_changed_bytes.is_some() {
                let limited = Policy {
                    max_touched: host.max_touched,
                    max_changed_bytes: host.max_changed_bytes,
                    ..policy
                };
                plan_many(snapshot, &changes.ops, &limited).map_err(refused)?;
            }
            Ok(planned)
        }
        _ => Err(RecheckError::NotMatching),
    }
}

fn usage_path(path: &str, what: &str) -> Result<(), PlanError> {
    crate::path::check_inside_root(path)
        .map_err(|why| PlanError::Usage(format!("{what} {path:?} {why}")))
}

/// The first reason a piece of `path` that does not exist yet could not be held on every platform
/// ([`crate::path::unportable`]). Pieces that already exist are the folder's own and are left alone.
fn new_pieces_unportable(kinds: &HashMap<&str, NodeKind>, path: &str) -> Option<&'static str> {
    let mut prefix = String::new();
    for piece in path.split('/') {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(piece);
        if !kinds.contains_key(prefix.as_str()) {
            if let Some(why) = crate::path::unportable(piece) {
                return Some(why);
            }
        }
    }
    None
}

fn kinds_of(snap: &Snapshot) -> HashMap<&str, NodeKind> {
    snap.nodes
        .iter()
        .map(|n| (n.path.as_str(), n.kind))
        .collect()
}

fn in_subtree(path: &str, root: &str) -> bool {
    path == root || (path.starts_with(root) && path[root.len()..].starts_with('/'))
}

fn lower(s: &str) -> String {
    crate::path::fold(s)
}

/// The planned listing: nodes after the move, the folders the move creates, and the folders
/// that the move leaves empty (to be removed).
struct Moved {
    mapping: HashMap<String, String>,
    nodes: Vec<Node>,
    remove_folders: Vec<String>,
    moves: Vec<Move>,
}

fn plan_move(snap: &Snapshot, from: &str, to: &str, policy: &Policy) -> Result<Plan, PlanError> {
    usage_path(from, "source")?;
    usage_path(to, "destination")?;
    let kinds: HashMap<&str, NodeKind> = snap
        .nodes
        .iter()
        .map(|n| (n.path.as_str(), n.kind))
        .collect();
    let Some(&from_kind) = kinds.get(from) else {
        return Err(PlanError::Usage(format!(
            "no such document or folder: {from}"
        )));
    };
    if from == to {
        return Ok(Plan {
            changes: empty_changes(snap),
            expected: snap.graph(),
            link_bytes: 0,
        });
    }

    let mut violations = Vec::new();
    let mut refuse = |path: &str, message: &str| {
        violations.push(Violation {
            invariant: "I5",
            path: path.to_string(),
            line: None,
            message: message.to_string(),
        })
    };
    if from_kind == NodeKind::Collection && in_subtree(to, from) {
        refuse(to, "cannot move a folder into itself");
    }
    if to.split('/').any(|piece| piece.starts_with('.')) {
        refuse(
            to,
            "a name that starts with a dot is hidden and is never read",
        );
    }
    if let Some(why) = new_pieces_unportable(&kinds, to) {
        refuse(to, why);
    }
    match from_kind {
        NodeKind::Document if !crate::port::is_document_path(to) => {
            refuse(to, "a document must keep the .md extension")
        }
        NodeKind::Asset if crate::port::is_document_path(to) => {
            refuse(to, "an asset cannot take the name of a document")
        }
        _ => {}
    }
    // A piece of the destination path that is a document or an asset is not a folder.
    let mut prefix = String::new();
    let pieces: Vec<&str> = to.split('/').collect();
    for piece in &pieces[..pieces.len() - 1] {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(piece);
        if let Some(kind) = kinds.get(prefix.as_str()) {
            if *kind != NodeKind::Collection && !in_subtree(&prefix, from) {
                refuse(&prefix, "is not a folder");
            }
        }
    }
    if !violations.is_empty() {
        return Err(PlanError::Refused(violations));
    }

    let moved = apply_move(snap, from, to, from_kind);

    // I5: no two nodes may share a name in one folder, case aside.
    let moved_paths: std::collections::HashSet<&str> =
        moved.mapping.values().map(String::as_str).collect();
    let mut taken: HashMap<(String, String), &str> = HashMap::new();
    let mut clashes: Vec<Violation> = Vec::new();
    for node in &moved.nodes {
        let key = (lower(dir_of(&node.path)), lower(name_of(&node.path)));
        if let Some(other) = taken.insert(key, node.path.as_str()) {
            let (culprit, existing) = if moved_paths.contains(node.path.as_str()) {
                (node.path.as_str(), other)
            } else {
                (other, node.path.as_str())
            };
            clashes.push(Violation {
                invariant: "I5",
                path: culprit.to_string(),
                line: None,
                message: if existing != culprit {
                    format!("clashes with {existing} (names that differ only in case)")
                } else {
                    "already exists".to_string()
                },
            });
        }
    }
    if !clashes.is_empty() {
        clashes.sort_by(|a, b| a.path.cmp(&b.path));
        clashes.dedup_by(|a, b| a.path == b.path);
        return Err(PlanError::Refused(clashes));
    }

    finish(
        snap,
        &moved,
        MoveKind::Moving { to: to.to_string() },
        policy,
    )
}

/// Works out where every node goes.
fn apply_move(snap: &Snapshot, from: &str, to: &str, from_kind: NodeKind) -> Moved {
    let mut mapping: HashMap<String, String> = HashMap::new();
    for node in &snap.nodes {
        if in_subtree(&node.path, from) {
            mapping.insert(
                node.path.clone(),
                format!("{to}{}", &node.path[from.len()..]),
            );
        }
    }
    let mut moves = vec![Move {
        from: from.to_string(),
        to: to.to_string(),
    }];
    // A folder that is renamed takes its folder document (`name/name.md`) along.
    if from_kind == NodeKind::Collection && name_of(from) != name_of(to) {
        let old_doc = format!("{from}/{}.md", name_of(from));
        if let std::collections::hash_map::Entry::Occupied(mut e) = mapping.entry(old_doc) {
            let new_doc = format!("{to}/{}.md", name_of(to));
            e.insert(new_doc.clone());
            moves.push(Move {
                from: format!("{to}/{}.md", name_of(from)),
                to: new_doc,
            });
        }
    }
    let mut nodes: Vec<Node> = snap
        .nodes
        .iter()
        .map(|n| Node {
            path: mapping
                .get(&n.path)
                .cloned()
                .unwrap_or_else(|| n.path.clone()),
            kind: n.kind,
            version: n.version.clone(),
        })
        .collect();
    let (nodes, remove_folders) = settle_folders(snap, &mut nodes, &mapping, Some(to));
    Moved {
        mapping,
        nodes,
        remove_folders,
        moves,
    }
}

/// Adds the folders a destination needs and takes out the ones that the change leaves empty.
fn settle_folders(
    snap: &Snapshot,
    nodes: &mut Vec<Node>,
    mapping: &HashMap<String, String>,
    to: Option<&str>,
) -> (Vec<Node>, Vec<String>) {
    let mut have: BTreeSet<String> = nodes.iter().map(|n| n.path.clone()).collect();
    let mapped_targets: std::collections::HashSet<&str> =
        mapping.values().map(String::as_str).collect();
    // Folders on the way to the destination.
    let mut dir = to.map(|t| dir_of(t).to_string()).unwrap_or_default();
    while !dir.is_empty() {
        if have.insert(dir.clone()) {
            nodes.push(Node {
                path: dir.clone(),
                kind: NodeKind::Collection,
                version: String::new(),
            });
        }
        dir = dir_of(&dir).to_string();
    }
    // Folders that had something in them before and have nothing now.
    let had_children: BTreeSet<String> = snap
        .nodes
        .iter()
        .filter(|n| !dir_of(&n.path).is_empty())
        .map(|n| dir_of(&n.path).to_string())
        .collect();
    let mut remove = Vec::new();
    loop {
        let with_children: BTreeSet<String> = nodes
            .iter()
            .filter(|n| !dir_of(&n.path).is_empty())
            .map(|n| dir_of(&n.path).to_string())
            .collect();
        let empty: Vec<String> = nodes
            .iter()
            .filter(|n| {
                n.kind == NodeKind::Collection
                    && !with_children.contains(&n.path)
                    && had_children.contains(&n.path)
                    && !mapped_targets.contains(n.path.as_str())
            })
            .map(|n| n.path.clone())
            .collect();
        if empty.is_empty() {
            break;
        }
        remove.extend(empty.iter().cloned());
        nodes.retain(|n| !empty.contains(&n.path));
    }
    remove.sort_by(|a, b| {
        b.matches('/')
            .count()
            .cmp(&a.matches('/').count())
            .then_with(|| a.cmp(b))
    });
    (nodes.clone(), remove)
}

enum MoveKind {
    Moving { to: String },
    Deleting { removed: BTreeSet<String> },
    Adding { path: String, bytes: Vec<u8> },
    Replacing { path: String, bytes: Vec<u8> },
}

fn empty_changes(snap: &Snapshot) -> ChangeSet {
    ChangeSet {
        version: 2,
        ops: Vec::new(),
        policy: Permissions::default(),
        nodes_fingerprint: nodes_fingerprint(&snap.nodes),
        reads: Vec::new(),
        moves: Vec::new(),
        creates: Vec::new(),
        writes: Vec::new(),
        deletes: Vec::new(),
        remove_folders: Vec::new(),
        rewrites: Vec::new(),
        new_broken: Vec::new(),
        orphaned: Vec::new(),
    }
}

/// The rewriting, the checks and the change set for a planned listing.
fn finish(
    snap: &Snapshot,
    moved: &Moved,
    kind: MoveKind,
    policy: &Policy,
) -> Result<Plan, PlanError> {
    let old_index = Index::new(&snap.nodes);
    let new_index = Index::new(&moved.nodes);
    let removed: BTreeSet<String> = match &kind {
        MoveKind::Deleting { removed } => removed.clone(),
        _ => BTreeSet::new(),
    };
    let replaced: Option<&str> = match &kind {
        MoveKind::Replacing { path, .. } => Some(path.as_str()),
        _ => None,
    };
    let map = |p: &str| -> String {
        moved
            .mapping
            .get(p)
            .cloned()
            .unwrap_or_else(|| p.to_string())
    };

    let mut new_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut writes = Vec::new();
    let mut rewrites = Vec::new();
    let mut changed_bytes = 0usize;
    let mut delete_violations = Vec::new();

    for (path, bytes) in &snap.files {
        if removed.contains(path) {
            continue;
        }
        if let MoveKind::Replacing {
            path: target,
            bytes: text,
        } = &kind
        {
            if path == target {
                writes.push(Write {
                    path: path.clone(),
                    content: String::from_utf8_lossy(text).into_owned(),
                    note: Some(format!(
                        "new text, {} replacing {}",
                        plural_lines(count_lines(text)),
                        plural_lines(count_lines(bytes))
                    )),
                });
                new_files.insert(path.clone(), text.clone());
                continue;
            }
        }
        let (_, reading) = &snap.readings[path];
        let new_path = map(path);
        let mut edits: Vec<Edit> = Vec::new();
        let mut seen_defs: BTreeSet<String> = BTreeSet::new();

        for link in &reading.links {
            let old = old_index.resolve(path, link);
            // Links to something being deleted.
            if let (MoveKind::Deleting { .. }, Resolution::Target { path: t, .. }) = (&kind, &old) {
                if removed.contains(t) {
                    if !policy.break_links {
                        delete_violations.push(Violation {
                            invariant: "I2",
                            path: path.clone(),
                            line: Some(link.line),
                            message: format!("{} would break", link.text),
                        });
                    }
                    continue;
                }
            }
            let edit = plan_link_edit(
                path,
                &new_path,
                link,
                &old,
                &new_index,
                &map,
                bytes,
                reading,
                &mut seen_defs,
            );
            if let Some(e) = edit {
                edits.push(e);
            }
        }

        if edits.is_empty() {
            new_files.insert(new_path, bytes.clone());
            continue;
        }
        edits.sort_by_key(|e| e.span.start);
        edits.dedup_by(|b, a| a.span == b.span);
        let (content, spans) = apply_edits(bytes, &mut edits);
        if !content_preserved(bytes, &content, &edits, &spans) {
            return Err(PlanError::Refused(vec![Violation {
                invariant: "I1",
                path: path.clone(),
                line: None,
                message: "rewriting would change text outside the links".to_string(),
            }]));
        }
        for e in &edits {
            changed_bytes += e.span.len().max(e.replacement.len());
            let unit_start = e.unit.start;
            let before = String::from_utf8_lossy(&bytes[e.unit.clone()]).into_owned();
            let rel = e.span.start - unit_start..e.span.end - unit_start;
            let mut after = before.clone();
            after.replace_range(rel, &e.replacement);
            rewrites.push(Rewrite {
                path: new_path.clone(),
                line: e.line,
                before,
                after,
                reason: e.reason.clone(),
            });
        }
        writes.push(Write {
            path: new_path.clone(),
            content: String::from_utf8_lossy(&content).into_owned(),
            note: None,
        });
        new_files.insert(new_path, content);
    }
    if !delete_violations.is_empty() {
        delete_violations.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
        return Err(PlanError::Refused(delete_violations));
    }
    let mut creates = Vec::new();
    if let MoveKind::Adding { path, bytes } = &kind {
        creates.push(Write {
            path: path.clone(),
            content: String::from_utf8_lossy(bytes).into_owned(),
            note: Some(format!(
                "new document, {}",
                plural_lines(count_lines(bytes))
            )),
        });
        new_files.insert(path.clone(), bytes.clone());
    }
    writes.sort_by(|a, b| a.path.cmp(&b.path));
    rewrites.sort_by(|a, b| (&a.path, a.line, &a.before).cmp(&(&b.path, b.line, &b.before)));

    // The deletions.
    let mut deletes = Vec::new();
    if let MoveKind::Deleting { removed } = &kind {
        for node in &snap.nodes {
            if removed.contains(&node.path) && node.kind != NodeKind::Collection {
                let lines = (node.kind == NodeKind::Document)
                    .then(|| snap.files.get(&node.path))
                    .flatten()
                    .map(|b| count_lines(b));
                deletes.push(Delete {
                    path: node.path.clone(),
                    kind: if node.kind == NodeKind::Document {
                        "document".to_string()
                    } else {
                        "asset".to_string()
                    },
                    lines,
                });
            }
        }
        deletes.sort_by(|a, b| a.path.cmp(&b.path));
    }

    // The checks: rebuild the graph of the planned state and compare.
    let expected = build_graph(&SnapshotStore {
        nodes: &moved.nodes,
        files: &new_files,
    });
    let old_graph = snap.graph();
    let mut violations = Vec::new();
    let mut orphaned = Vec::new();
    check_links(
        &old_graph,
        &expected,
        &map,
        &removed,
        replaced,
        match &kind {
            MoveKind::Adding { path, .. } => Some(path.as_str()),
            _ => None,
        },
        policy,
        &mut violations,
        &mut orphaned,
    );
    if let Some(target) = replaced {
        check_headings_kept(&old_graph, &expected, target, &mut violations);
    }
    // Links in the new text that do not resolve are allowed and reported.
    let written = match &kind {
        MoveKind::Adding { path, .. } | MoveKind::Replacing { path, .. } => Some(path.as_str()),
        _ => None,
    };
    let new_broken: Vec<BrokenRef> = expected
        .broken
        .iter()
        .filter(|b| Some(b.from.as_str()) == written)
        .map(|b| BrokenRef {
            path: b.from.clone(),
            line: b.line,
            link: b.link.clone(),
        })
        .collect();

    // I4: budget.
    let root_path = match &kind {
        MoveKind::Moving { to } => to.clone(),
        MoveKind::Deleting { removed } => removed.iter().next().cloned().unwrap_or_default(),
        MoveKind::Adding { path, .. } | MoveKind::Replacing { path, .. } => path.clone(),
    };
    let mut touched: BTreeSet<&str> = writes.iter().map(|w| w.path.as_str()).collect();
    touched.insert(root_path.as_str());
    if let Some(max) = policy.max_touched {
        if touched.len() > max {
            violations.push(Violation {
                invariant: "I4",
                path: root_path.clone(),
                line: None,
                message: format!("would touch {} nodes, the limit is {max}", touched.len()),
            });
        }
    }
    if let Some(max) = policy.max_changed_bytes {
        if changed_bytes > max {
            violations.push(Violation {
                invariant: "I4",
                path: root_path,
                line: None,
                message: format!(
                    "would rewrite {changed_bytes} bytes of links, the limit is {max}"
                ),
            });
        }
    }
    if !violations.is_empty() {
        return Err(PlanError::Refused(violations));
    }

    let mut reads: Vec<ReadVersion> = snap
        .nodes
        .iter()
        .filter(|n| {
            n.kind == NodeKind::Document
                || (n.kind == NodeKind::Asset
                    && (moved.mapping.contains_key(&n.path) || removed.contains(&n.path)))
        })
        .map(|n| ReadVersion {
            path: n.path.clone(),
            version: n.version.clone(),
        })
        .collect();
    reads.sort_by(|a, b| a.path.cmp(&b.path));
    let mut remove_folders = moved.remove_folders.clone();
    if let MoveKind::Deleting { removed } = &kind {
        for node in &snap.nodes {
            if node.kind == NodeKind::Collection && removed.contains(&node.path) {
                remove_folders.push(node.path.clone());
            }
        }
        remove_folders.sort_by(|a, b| {
            b.matches('/')
                .count()
                .cmp(&a.matches('/').count())
                .then_with(|| a.cmp(b))
        });
        remove_folders.dedup();
    }
    let changes = ChangeSet {
        version: 2,
        ops: Vec::new(),
        policy: Permissions::default(),
        nodes_fingerprint: nodes_fingerprint(&snap.nodes),
        reads,
        moves: match &kind {
            MoveKind::Moving { .. } => moved.moves.clone(),
            _ => Vec::new(),
        },
        creates,
        writes,
        deletes,
        remove_folders,
        rewrites,
        new_broken,
        orphaned,
    };
    Ok(Plan {
        changes,
        expected,
        link_bytes: changed_bytes,
    })
}

fn plural_lines(n: usize) -> String {
    format!("{n} {}", if n == 1 { "line" } else { "lines" })
}

fn count_lines(bytes: &[u8]) -> usize {
    if bytes.is_empty() {
        return 0;
    }
    let n = bytes.iter().filter(|&&b| b == b'\n').count();
    if bytes.ends_with(b"\n") {
        n
    } else {
        n + 1
    }
}

/// What a link needs, if anything: the edit that keeps it meaning what it meant.
#[allow(clippy::too_many_arguments)]
fn plan_link_edit(
    old_path: &str,
    new_path: &str,
    link: &RawLink,
    old: &Resolution,
    new_index: &Index,
    map: &dyn Fn(&str) -> String,
    bytes: &[u8],
    reading: &Reading,
    seen_defs: &mut BTreeSet<String>,
) -> Option<Edit> {
    let to_text = |r: &crate::read::Range| r.start..r.end;
    match old {
        Resolution::Broken => None,
        Resolution::Outside => {
            // A relative link that leaves the root keeps pointing at the same place.
            if link.syntax != Syntax::Path || dir_of(old_path) == dir_of(new_path) {
                return None;
            }
            let dest = link
                .target
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>');
            let dest = dest.replace('\\', "/");
            if is_external(&dest) {
                return None;
            }
            let dest = dest.split('?').next().unwrap_or("");
            if dest.is_empty() {
                return None;
            }
            let (ups, pieces) = outside_location(dir_of(old_path), &percent_decode(dest))?;
            let new_dest = relative_to_outside(dir_of(new_path), ups, &pieces);
            path_edit(link, reading, &new_dest, None, bytes, seen_defs)
        }
        Resolution::Target {
            path: target, kind, ..
        } => {
            let expected = map(target);
            let now = new_index.resolve(new_path, link);
            if matches!(&now, Resolution::Target { path, .. } if *path == expected) {
                return None;
            }
            match link.syntax {
                Syntax::Path => {
                    let mut new_dest = relative_between(dir_of(new_path), &expected);
                    if *kind == NodeKind::Collection && link.target.ends_with('/') {
                        new_dest.push('/');
                    }
                    path_edit(link, reading, &new_dest, None, bytes, seen_defs)
                }
                Syntax::Wiki | Syntax::Embed => {
                    let span = link.target_span.as_ref().map(to_text)?;
                    let path_form = link.target.contains('/');
                    let with_ext = link.target.to_lowercase().ends_with(".md");
                    let new_name =
                        wiki_name(new_path, &expected, *kind, path_form, with_ext, new_index);
                    let reason = match (&now, path_form) {
                        (Resolution::Target { path, .. }, _) => {
                            format!("the name alone would now mean {path}")
                        }
                        (_, false) => "the name would no longer resolve".to_string(),
                        (_, true) => "the path no longer exists".to_string(),
                    };
                    Some(Edit {
                        span: span.clone(),
                        replacement: link.written(&new_name),
                        unit: to_text(&link.range),
                        line: link.line,
                        reason: Some(reason),
                        show: true,
                    })
                }
            }
        }
    }
}

/// The edit of a path link's destination (in the link itself, or in its definition).
fn path_edit(
    link: &RawLink,
    reading: &Reading,
    new_dest: &str,
    reason: Option<String>,
    bytes: &[u8],
    seen_defs: &mut BTreeSet<String>,
) -> Option<Edit> {
    let to_text = |r: &crate::read::Range| r.start..r.end;
    let (span, angle, unit, line) = match &link.label {
        None => (
            link.target_span.as_ref().map(to_text)?,
            link.angle,
            to_text(&link.range),
            link.line,
        ),
        Some(label) => {
            let def = reading.defs.iter().find(|d| &d.label == label)?;
            if !seen_defs.insert(label.clone()) {
                return None;
            }
            (
                def.target_span.as_ref().map(to_text)?,
                def.angle,
                to_text(&def.range),
                def.line,
            )
        }
    };
    // A query (`?x=1`) is not part of the path and is kept.
    let raw = std::str::from_utf8(&bytes[span.clone()]).unwrap_or("");
    let end = raw.find('?').map_or(span.end, |q| span.start + q);
    Some(Edit {
        span: span.start..end,
        replacement: encode_destination(new_dest, angle),
        unit,
        line,
        reason,
        show: true,
    })
}

/// The shortest way to write a wiki link name that resolves to `target`.
fn wiki_name(
    from: &str,
    target: &str,
    kind: NodeKind,
    path_form: bool,
    with_ext: bool,
    index: &Index,
) -> String {
    let probe = |name: &str| -> bool {
        let link = RawLink {
            syntax: Syntax::Wiki,
            text: String::new(),
            target: name.to_string(),
            heading: None,
            alias: None,
            range: crate::read::Range { start: 0, end: 0 },
            line: 0,
            heading_span: None,
            target_span: None,
            angle: false,
            label: None,
            quoting: None,
        };
        matches!(index.resolve(from, &link), Resolution::Target { path, .. } if path == target)
    };
    let keep_ext = kind != NodeKind::Document || with_ext;
    let full = if keep_ext {
        target.to_string()
    } else {
        target.strip_suffix(".md").unwrap_or(target).to_string()
    };
    if !path_form {
        let short = if keep_ext {
            name_of(target).to_string()
        } else {
            stem_of(name_of(target)).to_string()
        };
        if probe(&short) {
            return short;
        }
    }
    // A document in the root has no `/` in its path; a leading `/` makes the name a path.
    if full.contains('/') {
        full
    } else {
        format!("/{full}")
    }
}

/// Applies edits (sorted, non-overlapping) to the original bytes. Returns the new bytes and,
/// for each edit, where its replacement sits in them.
///
/// A replacement is written in the Unicode normalization form of the text it replaces, so a
/// rewritten link keeps the form its writer used even when the file name on disk is in the other.
fn apply_edits(bytes: &[u8], edits: &mut [Edit]) -> (Vec<u8>, Vec<StdRange<usize>>) {
    for e in edits.iter_mut() {
        let was = String::from_utf8_lossy(&bytes[e.span.clone()]);
        e.replacement = crate::path::in_form_of(&was, &e.replacement);
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut spans = Vec::new();
    let mut pos = 0;
    for e in edits {
        // The offset is already part of every span (it is added when a document is read).
        out.extend_from_slice(&bytes[pos..e.span.start]);
        let at = out.len();
        out.extend_from_slice(e.replacement.as_bytes());
        spans.push(at..out.len());
        pos = e.span.end;
    }
    out.extend_from_slice(&bytes[pos..]);
    (out, spans)
}

/// The text outside the edited spans is the same before and after.
fn content_preserved(old: &[u8], new: &[u8], edits: &[Edit], spans: &[StdRange<usize>]) -> bool {
    let mut old_pos = 0;
    let mut new_pos = 0;
    for (e, s) in edits.iter().zip(spans) {
        if old[old_pos..e.span.start] != new[new_pos..s.start] {
            return false;
        }
        old_pos = e.span.end;
        new_pos = s.end;
    }
    old[old_pos..] == new[new_pos..]
}

/// I2 and I3: every link that resolved still resolves to the same document, every link that was
/// broken is untouched, and nothing that was linked to loses all its links.
#[allow(clippy::too_many_arguments)]
fn check_links(
    old: &Graph,
    new: &Graph,
    map: &dyn Fn(&str) -> String,
    removed: &BTreeSet<String>,
    replaced: Option<&str>,
    added: Option<&str>,
    policy: &Policy,
    out: &mut Vec<Violation>,
    orphaned: &mut Vec<String>,
) {
    let mut old_by_doc: BTreeMap<&str, Vec<&crate::graph::Link>> = BTreeMap::new();
    for l in &old.links {
        old_by_doc.entry(l.from.as_str()).or_default().push(l);
    }
    let mut new_by_doc: BTreeMap<&str, Vec<&crate::graph::Link>> = BTreeMap::new();
    for l in &new.links {
        new_by_doc.entry(l.from.as_str()).or_default().push(l);
    }
    for (doc, links) in &old_by_doc {
        // The links of a document whose text is replaced go with its old text.
        if removed.contains(*doc) || Some(*doc) == replaced {
            continue;
        }
        let new_doc = map(doc);
        let Some(after) = new_by_doc.get(new_doc.as_str()) else {
            out.push(Violation {
                invariant: "I2",
                path: new_doc,
                line: None,
                message: "lost its links".to_string(),
            });
            continue;
        };
        if after.len() != links.len() {
            out.push(Violation {
                invariant: "I2",
                path: new_doc,
                line: None,
                message: format!("had {} links, would have {}", links.len(), after.len()),
            });
            continue;
        }
        for (b, a) in links.iter().zip(after.iter()) {
            match (&b.to, &a.to) {
                (Some(t), _) if removed.contains(t) => {
                    if !policy.break_links {
                        out.push(Violation {
                            invariant: "I2",
                            path: (*doc).to_string(),
                            line: Some(b.line),
                            message: format!("{} would break", b.link),
                        });
                    }
                }
                (Some(t), Some(t2)) if map(t) == *t2 => {}
                (Some(_), _) => out.push(Violation {
                    invariant: "I2",
                    path: new_doc.clone(),
                    line: Some(a.line),
                    message: format!("{} would no longer reach the same document", a.link),
                }),
                (None, None) if b.link == a.link => {}
                // A link that waited for the document just added now finds it.
                (None, Some(t2)) if Some(t2.as_str()) == added && b.link == a.link => {}
                (None, _) => out.push(Violation {
                    invariant: "I2",
                    path: new_doc.clone(),
                    line: Some(a.line),
                    message: format!("{} was broken and must stay as it was", b.link),
                }),
            }
        }
    }
    // I3: a document that others linked to is still linked to by the same documents.
    for (target, sources) in &old.backlinks {
        if removed.contains(target) {
            continue;
        }
        let new_target = map(target);
        let still: BTreeSet<&str> = new
            .backlinks
            .get(&new_target)
            .map(|v| v.iter().map(String::as_str).collect())
            .unwrap_or_default();
        for s in sources {
            if removed.contains(s) {
                continue;
            }
            if Some(s.as_str()) == replaced {
                if still.is_empty() && !orphaned.contains(&new_target) {
                    orphaned.push(new_target.clone());
                }
                continue;
            }
            if !still.contains(map(s).as_str()) {
                out.push(Violation {
                    invariant: "I3",
                    path: new_target.clone(),
                    line: None,
                    message: format!("would no longer be linked from {}", map(s)),
                });
            }
        }
    }
}

/// I2 for a replaced text: every link from another document that named one of its headings still
/// names a heading of the new text.
fn check_headings_kept(old: &Graph, new: &Graph, target: &str, out: &mut Vec<Violation>) {
    let anchors = |g: &Graph| -> Vec<String> {
        g.documents
            .iter()
            .find(|d| d.path == target)
            .map(|d| {
                let titles: Vec<&str> = d.headings.iter().map(|h| h.text.as_str()).collect();
                crate::anchors::anchors_of(&titles)
            })
            .unwrap_or_default()
    };
    let (before, after) = (anchors(old), anchors(new));
    for l in &old.links {
        if l.from == target || l.to.as_deref() != Some(target) {
            continue;
        }
        let Some(fragment) = &l.heading else { continue };
        if restructure::heading_for(fragment, &before).is_some()
            && restructure::heading_for(fragment, &after).is_none()
        {
            out.push(Violation {
                invariant: "I2",
                path: l.from.clone(),
                line: Some(l.line),
                message: format!("{} names a heading the new text does not have", l.link),
            });
        }
    }
}

/// A text as a document keeps it: ending with a line break.
fn with_final_newline(content: &str) -> Vec<u8> {
    let mut text = content.to_string();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.into_bytes()
}

fn plan_add(
    snap: &Snapshot,
    path: &str,
    content: &str,
    policy: &Policy,
) -> Result<Plan, PlanError> {
    usage_path(path, "path")?;
    let mut violations = Vec::new();
    let mut refuse = |at: &str, message: String| {
        violations.push(Violation {
            invariant: "I5",
            path: at.to_string(),
            line: None,
            message,
        })
    };
    if path.split('/').any(|piece| piece.starts_with('.')) {
        refuse(
            path,
            "a name that starts with a dot is hidden and is never read".to_string(),
        );
    }
    if let Some(why) = new_pieces_unportable(&kinds_of(snap), path) {
        refuse(path, why.to_string());
    }
    if !crate::port::is_document_path(path) {
        refuse(path, "a document must have the .md extension".to_string());
    }
    let kinds: HashMap<&str, NodeKind> = snap
        .nodes
        .iter()
        .map(|n| (n.path.as_str(), n.kind))
        .collect();
    let mut prefix = String::new();
    let pieces: Vec<&str> = path.split('/').collect();
    for piece in &pieces[..pieces.len() - 1] {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(piece);
        if matches!(kinds.get(prefix.as_str()), Some(k) if *k != NodeKind::Collection) {
            refuse(&prefix, "is not a folder".to_string());
        }
    }
    for n in &snap.nodes {
        if lower(dir_of(&n.path)) == lower(dir_of(path))
            && lower(name_of(&n.path)) == lower(name_of(path))
        {
            if n.path == path {
                refuse(path, "already exists".to_string());
            } else {
                refuse(
                    path,
                    format!(
                        "clashes with {} (names that differ only in case or form)",
                        n.path
                    ),
                );
            }
        }
    }
    if !violations.is_empty() {
        return Err(PlanError::Refused(violations));
    }
    let bytes = with_final_newline(content);
    let mut nodes = snap.nodes.clone();
    nodes.push(Node {
        path: path.to_string(),
        kind: NodeKind::Document,
        version: crate::port::content_version(&bytes),
    });
    let (nodes, remove_folders) = settle_folders(snap, &mut nodes, &HashMap::new(), Some(path));
    let moved = Moved {
        mapping: HashMap::new(),
        nodes,
        remove_folders,
        moves: Vec::new(),
    };
    finish(
        snap,
        &moved,
        MoveKind::Adding {
            path: path.to_string(),
            bytes,
        },
        policy,
    )
}

fn plan_replace(
    snap: &Snapshot,
    path: &str,
    content: &str,
    policy: &Policy,
) -> Result<Plan, PlanError> {
    usage_path(path, "path")?;
    let Some(old) = snap.files.get(path) else {
        return Err(PlanError::Usage(format!("no such document: {path}")));
    };
    let bytes = with_final_newline(content);
    if bytes == *old {
        return Ok(Plan {
            changes: empty_changes(snap),
            expected: snap.graph(),
            link_bytes: 0,
        });
    }
    let nodes: Vec<Node> = snap
        .nodes
        .iter()
        .map(|n| Node {
            version: if n.path == path {
                crate::port::content_version(&bytes)
            } else {
                n.version.clone()
            },
            ..n.clone()
        })
        .collect();
    let moved = Moved {
        mapping: HashMap::new(),
        nodes,
        remove_folders: Vec::new(),
        moves: Vec::new(),
    };
    finish(
        snap,
        &moved,
        MoveKind::Replacing {
            path: path.to_string(),
            bytes,
        },
        policy,
    )
}

fn plan_delete(snap: &Snapshot, path: &str, policy: &Policy) -> Result<Plan, PlanError> {
    usage_path(path, "path")?;
    if !snap.nodes.iter().any(|n| n.path == path) {
        return Err(PlanError::Usage(format!(
            "no such document or folder: {path}"
        )));
    }
    let removed: BTreeSet<String> = snap
        .nodes
        .iter()
        .filter(|n| in_subtree(&n.path, path))
        .map(|n| n.path.clone())
        .collect();
    let remaining: Vec<Node> = snap
        .nodes
        .iter()
        .filter(|n| !removed.contains(&n.path))
        .cloned()
        .collect();
    let mut nodes = remaining;
    let (nodes, remove_folders) = settle_folders(snap, &mut nodes, &HashMap::new(), None);
    let moved = Moved {
        mapping: HashMap::new(),
        nodes,
        remove_folders,
        moves: Vec::new(),
    };
    finish(snap, &moved, MoveKind::Deleting { removed }, policy)
}
