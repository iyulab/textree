//! What a change has to leave as it is: the documents and folders a caller names in
//! [`Policy::keep`](crate::Policy::keep).

use super::Snapshot;
use crate::change::{ChangeSet, Op, PlanError, Violation};
use crate::path::{check_inside_root, fold};

/// The paths to leave as they are, ready to compare names with.
pub(super) struct Keep<'a> {
    /// As given, and by the key names are compared by.
    paths: Vec<(&'a str, String)>,
}

impl<'a> Keep<'a> {
    /// A path that could never name anything is an error: it would keep nothing and not say so.
    pub(super) fn new(paths: &'a [String]) -> Result<Keep<'a>, PlanError> {
        let paths = paths
            .iter()
            .map(|given| {
                let path = given.strip_suffix('/').unwrap_or(given);
                check_inside_root(path)
                    .map_err(|why| PlanError::Usage(format!("path to keep {given:?} {why}")))?;
                Ok((path, fold(path)))
            })
            .collect::<Result<_, _>>()?;
        Ok(Keep { paths })
    }

    /// The path to keep that `path` is, or is in.
    fn over(&self, path: &str) -> Option<&'a str> {
        let path = fold(path);
        self.paths
            .iter()
            .find(|(_, kept)| within(&path, kept))
            .map(|(given, _)| *given)
    }

    /// What the operations themselves would do to something that is kept.
    pub(super) fn against(&self, snapshot: &Snapshot, ops: &[Op]) -> Vec<Violation> {
        if self.paths.is_empty() {
            return Vec::new();
        }
        let mut found = Vec::new();
        for op in ops {
            match op {
                Op::Move { from, to } => {
                    found.extend(self.changed(snapshot, from));
                    found.extend(self.entered(to));
                }
                Op::Add { path, .. } => found.extend(self.entered(path)),
                Op::Merge { into, from } => {
                    for path in std::iter::once(into).chain(from) {
                        found.extend(self.changed(snapshot, path));
                    }
                }
                Op::Delete { path }
                | Op::Split { path, .. }
                | Op::Replace { path, .. }
                | Op::Append { path, .. }
                | Op::EditSection { path, .. } => found.extend(self.changed(snapshot, path)),
            }
        }
        found
    }

    /// What a planned change would put where everything is kept: the documents a split makes, and
    /// the own document of a folder, which takes its folder's new name.
    pub(super) fn against_changes(&self, changes: &ChangeSet) -> Vec<Violation> {
        let moved = changes.moves.iter().map(|m| m.to.as_str());
        let created = changes.creates.iter().map(|c| c.path.as_str());
        moved
            .chain(created)
            .filter_map(|path| self.entered(path))
            .collect()
    }

    /// `path`, with everything in it, would change.
    fn changed(&self, snapshot: &Snapshot, path: &str) -> Option<Violation> {
        let message = match self.over(path) {
            Some(kept) if fold(kept) == fold(path) => "is to be left as it is".to_string(),
            Some(kept) => format!("is in {kept}, which is to be left as it is"),
            None => {
                let root = fold(path);
                let inside = snapshot
                    .nodes
                    .iter()
                    .filter(|n| within(&fold(&n.path), &root))
                    .find(|n| self.over(&n.path).is_some())?;
                format!("has {} in it, which is to be left as it is", inside.path)
            }
        };
        Some(violation(path, message))
    }

    /// `path` would be new.
    fn entered(&self, path: &str) -> Option<Violation> {
        let kept = self.over(path)?;
        let message = if fold(kept) == fold(path) {
            "is to be left as it is".to_string()
        } else {
            format!("would be new in {kept}, which is to be left as it is")
        };
        Some(violation(path, message))
    }
}

fn violation(path: &str, message: String) -> Violation {
    Violation {
        invariant: "keep",
        path: path.to_string(),
        line: None,
        message,
    }
}

/// Whether a path is `root` or in it. Both by the key names are compared by.
fn within(path: &str, root: &str) -> bool {
    path.strip_prefix(root)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}
