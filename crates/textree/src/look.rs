//! Looking things up in a hierarchy, for a reader with little room: find the sections that use
//! some words, read a document a page at a time, see what is related to it, see the hierarchy
//! with its large parts folded, see what is already there about a new text, and see what is
//! wide, deep, long or said more than once.
//!
//! Nothing here uses a model, a network or a stored index: every answer is worked out from the
//! documents as they are, and the same documents and the same question give the same answer.
//!
//! **Room.** Every answer takes `max_tokens` and stays within it, counted on the answer's compact
//! JSON with [`size::tokens`]. Language models count tokens each in their own way, so this is an
//! estimate that mostly comes out high. What did not fit is never dropped in silence: the answer says how
//! much is left and how to ask for it.

mod answer;
mod broken;
mod compare;
mod find;
mod page;
mod prepare;
mod related;
mod review;
pub(crate) mod sections;
mod shown;
pub mod size;
mod tree;
mod words;

pub use answer::{answer, OPS};
pub use broken::{broken, Broken, BrokenAt, BrokenRequest};
pub use compare::{
    compare, Added, Again, Altered, Compared, Gone, LeftOut, Missing, Placed, Unlinked,
};
pub use find::{find, Found, Hit, Query};
pub use page::{read, OutlineEntry, Page, PageRequest};
pub use prepare::{prepare, Named, Paragraph, Place, Prepared, Similar, Standing, Where};
pub use related::{related, Reason, Related, RelatedItem, RelatedRequest};
pub use review::{review, Deep, Left, Long, Repeated, Review, ReviewRequest, Wide, MEASURES};
pub use shown::shown;
pub use tree::{tree, TreeNode, TreeRequest};

/// Why a look-up gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookError {
    /// The request is wrong; the text says how.
    Usage(String),
    /// The document changed since the page this one continues.
    Stale(String),
}

/// The least room an answer can be asked to fit in.
pub const MIN_TOKENS: usize = 200;

fn check_room(max_tokens: usize) -> Result<(), LookError> {
    if max_tokens < MIN_TOKENS {
        return Err(LookError::Usage(format!(
            "max_tokens: at least {MIN_TOKENS}"
        )));
    }
    Ok(())
}

fn too_small() -> LookError {
    LookError::Usage("max_tokens is too small for one result; give more".to_string())
}

/// The path of a document as the hierarchy spells it.
fn document_path(snapshot: &crate::Snapshot, given: &str) -> Result<String, LookError> {
    match node_path(snapshot, given)? {
        (path, crate::NodeKind::Document) if snapshot.document(&path).is_some() => Ok(path),
        (path, crate::NodeKind::Document) => Err(LookError::Usage(format!("{path}: cannot read"))),
        _ => Err(LookError::Usage(format!("not a document: {given}"))),
    }
}

/// The path of a folder as the hierarchy spells it; `""` is the root.
fn folder_path(snapshot: &crate::Snapshot, given: Option<&str>) -> Result<String, LookError> {
    let given = given.unwrap_or("").trim_end_matches('/');
    if given.is_empty() {
        return Ok(String::new());
    }
    match node_path(snapshot, given)? {
        (path, crate::NodeKind::Collection) => Ok(path),
        _ => Err(LookError::Usage(format!("not a folder: {given}"))),
    }
}

fn node_path(
    snapshot: &crate::Snapshot,
    given: &str,
) -> Result<(String, crate::NodeKind), LookError> {
    crate::path::check_inside_root(given)
        .map_err(|why| LookError::Usage(format!("path {given:?} {why}")))?;
    let stored =
        crate::path::stored_spelling(snapshot.nodes.iter().map(|n| n.path.as_str()), given);
    snapshot
        .nodes
        .iter()
        .find(|n| n.path == stored)
        .map(|n| (stored.clone(), n.kind))
        .ok_or_else(|| LookError::Usage(format!("no such document or folder: {given}")))
}

fn is_under(path: &str, folder: &str) -> bool {
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// A document's title: its first top-level heading, else its file name without `.md`.
fn title_of(path: &str, reading: &crate::Reading) -> String {
    reading
        .headings
        .iter()
        .find(|h| h.level == 1 && !h.text.trim().is_empty())
        .map(|h| h.text.trim().to_string())
        .unwrap_or_else(|| crate::path::stem_of(crate::path::name_of(path)).to_string())
}

/// Whether a tag is `wanted` or lies under it (`food/fresh` is under `food`).
fn tag_is_under(tag: &str, wanted: &str) -> bool {
    let (tag, wanted) = (crate::path::fold(tag), crate::path::fold(wanted));
    tag == wanted
        || tag
            .strip_prefix(&wanted)
            .is_some_and(|rest| rest.starts_with('/'))
}
