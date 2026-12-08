//! A hierarchy that its owner reads out of a store of its own (a database, say) and hands over, and
//! a plan turned into what that owner commits.
//!
//! The engine never calls the store. The owner gives every document and asset with the version its
//! store has for it ([`StoredHierarchy`]), and gets back [`StoreChanges`]: what has to still be so,
//! and what to write, node by node, with no rules left to work out.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::request::same_links;
use crate::{build_graph, is_document_path, Listing, Node, NodeKind, Plan, ReadPort, ReadVersion};

/// A document as the store holds it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredText {
    pub path: String,
    pub version: String,
    /// The whole text, a byte order mark included; none when the bytes are not UTF-8.
    pub text: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    documents: Vec<StoredText>,
    #[serde(default)]
    assets: Vec<ReadVersion>,
}

/// Documents and assets with the versions their store gave them. Folders follow from the paths.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "Given")]
pub struct StoredHierarchy {
    nodes: Vec<Node>,
    /// The text of every document; none when its bytes are not UTF-8.
    texts: BTreeMap<String, Option<String>>,
}

impl TryFrom<Given> for StoredHierarchy {
    type Error = String;

    fn try_from(given: Given) -> Result<Self, String> {
        StoredHierarchy::new(given.documents, given.assets)
    }
}

impl StoredHierarchy {
    /// Says no to what a folder could not hold either: a path that leaves the root, a hidden name,
    /// the same path twice, a node inside a document or an asset — and to a document that is not
    /// named `.md`, or an asset that is.
    pub fn new(documents: Vec<StoredText>, assets: Vec<ReadVersion>) -> Result<Self, String> {
        let mut nodes = Vec::with_capacity(documents.len() + assets.len());
        let mut texts = BTreeMap::new();
        for d in documents {
            if !is_document_path(&d.path) {
                return Err(format!("{:?}: a document has to end in .md", d.path));
            }
            nodes.push(Node {
                path: d.path.clone(),
                kind: NodeKind::Document,
                version: d.version,
            });
            texts.insert(d.path, d.text);
        }
        for a in assets {
            if is_document_path(&a.path) {
                return Err(format!(
                    "{:?}: ends in .md, so it is not an asset but a document",
                    a.path
                ));
            }
            nodes.push(Node {
                path: a.path,
                kind: NodeKind::Asset,
                version: a.version,
            });
        }
        let mut seen = BTreeSet::new();
        let mut folders = BTreeSet::new();
        for node in &nodes {
            crate::path::check_inside_root(&node.path)
                .map_err(|why| format!("{:?}: {why}", node.path))?;
            if node.path.split('/').any(|piece| piece.starts_with('.')) {
                return Err(format!(
                    "{:?}: has a hidden piece (starts with a dot)",
                    node.path
                ));
            }
            if !seen.insert(node.path.as_str()) {
                return Err(format!("{:?}: given twice", node.path));
            }
            let mut dir = crate::path::dir_of(&node.path);
            while !dir.is_empty() && folders.insert(dir.to_string()) {
                dir = crate::path::dir_of(dir);
            }
        }
        if let Some(both) = folders.iter().find(|f| seen.contains(f.as_str())) {
            return Err(format!("{both:?}: is not a folder, but something is in it"));
        }
        nodes.extend(folders.into_iter().map(|path| Node {
            path,
            kind: NodeKind::Collection,
            version: String::new(),
        }));
        Ok(StoredHierarchy { nodes, texts })
    }

    /// What the owner of the store commits for a plan made on this hierarchy. The changes are first
    /// made in memory: the result has to have the links the plan said it would have.
    pub fn changes(&self, plan: &Plan) -> Result<StoreChanges, String> {
        let changes = self.node_by_node(plan)?;
        if same_links(&plan.expected, &build_graph(&self.with(&changes)?)) {
            Ok(changes)
        } else {
            Err("the documents after the change would not match the plan".to_string())
        }
    }

    fn node_by_node(&self, plan: &Plan) -> Result<StoreChanges, String> {
        let plan = &plan.changes;
        // Where each node is, by where it was. Moves apply in order, each on what the ones before
        // it left, and the move of a folder takes along everything in it.
        let mut now: BTreeMap<&str, String> = self
            .nodes
            .iter()
            .filter(|n| n.kind != NodeKind::Collection)
            .map(|n| (n.path.as_str(), n.path.clone()))
            .collect();
        for m in &plan.moves {
            for path in now.values_mut() {
                if let Some(rest) = path.strip_prefix(m.from.as_str()) {
                    if rest.is_empty() || rest.starts_with('/') {
                        *path = format!("{}{rest}", m.to);
                    }
                }
            }
        }
        let mut deletes = Vec::new();
        for d in &plan.deletes {
            let was = now
                .iter()
                .find(|(_, path)| **path == d.path)
                .map(|(was, _)| *was)
                .ok_or_else(|| format!("{}: not there to delete", d.path))?;
            now.remove(was);
            deletes.push(was.to_string());
        }
        let read: BTreeMap<&str, &str> = plan
            .reads
            .iter()
            .map(|r| (r.path.as_str(), r.version.as_str()))
            .collect();
        let mut expected: Vec<Expected> = self
            .nodes
            .iter()
            .filter(|n| n.kind != NodeKind::Collection)
            .map(|n| Expected {
                path: n.path.clone(),
                version: (n.kind == NodeKind::Document || read.contains_key(n.path.as_str()))
                    .then(|| n.version.clone()),
            })
            .collect();
        expected.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(StoreChanges {
            expected,
            renames: now
                .into_iter()
                .filter(|(was, path)| was != path)
                .map(|(was, path)| Rename {
                    from: was.to_string(),
                    to: path,
                })
                .collect(),
            puts: plan
                .creates
                .iter()
                .chain(&plan.writes)
                .map(|w| Put {
                    path: w.path.clone(),
                    content: w.content.clone(),
                })
                .collect(),
            deletes,
        })
    }

    /// This hierarchy after the changes. Versions are not kept up: nothing reads them afterwards.
    fn with(&self, changes: &StoreChanges) -> Result<StoredHierarchy, String> {
        let renamed: BTreeMap<&str, &str> = changes
            .renames
            .iter()
            .map(|r| (r.from.as_str(), r.to.as_str()))
            .collect();
        let deleted: BTreeSet<&str> = changes.deletes.iter().map(String::as_str).collect();
        let mut documents: BTreeMap<String, Option<String>> = BTreeMap::new();
        let mut assets = Vec::new();
        for node in &self.nodes {
            let was = node.path.as_str();
            if deleted.contains(was) {
                continue;
            }
            let path = renamed.get(was).copied().unwrap_or(was).to_string();
            match node.kind {
                NodeKind::Collection => {}
                NodeKind::Asset => assets.push(ReadVersion {
                    path,
                    version: String::new(),
                }),
                NodeKind::Document => {
                    if documents.contains_key(&path) {
                        return Err(format!("{path}: two documents would have this path"));
                    }
                    documents.insert(path, self.texts[was].clone());
                }
            }
        }
        for put in &changes.puts {
            documents.insert(put.path.clone(), Some(put.content.clone()));
        }
        let documents = documents
            .into_iter()
            .map(|(path, text)| StoredText {
                path,
                version: String::new(),
                text,
            })
            .collect();
        StoredHierarchy::new(documents, assets)
    }
}

impl ReadPort for StoredHierarchy {
    fn list(&self) -> Listing {
        Listing {
            nodes: self.nodes.clone(),
            issues: Vec::new(),
        }
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        match self.texts.get(path) {
            Some(Some(text)) => Ok(text.clone().into_bytes()),
            // Not UTF-8: a byte that never is stands for it, and reading says so.
            Some(None) => Ok(vec![0xFF]),
            None => Err("no such document".to_string()),
        }
    }
}

/// A node that has to be there for a change to be made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Expected {
    pub path: String,
    /// The version it has to have; none when it only has to be there.
    pub version: Option<String>,
}

/// A node that goes on under another path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

/// The whole text of a document, new or not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Put {
    pub path: String,
    pub content: String,
}

/// What a store commits: all of it, in one transaction that first finds its nodes to be exactly
/// `expected`, or none of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StoreChanges {
    /// Every document and asset there is. One more, one fewer, or another version: stale.
    pub expected: Vec<Expected>,
    /// All at once: a path can be left by one node and taken by another.
    pub renames: Vec<Rename>,
    /// At their paths after the renames.
    pub puts: Vec<Put>,
    /// At their paths before the renames.
    pub deletes: Vec<String>,
}
