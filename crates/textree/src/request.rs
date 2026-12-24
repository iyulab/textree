//! Planning and checking with the outcome as the lines a person or an agent reads. Every front end
//! (the command line, a binding) goes through these, so they say the same thing for the same input,
//! whatever the documents are stored in.

use serde_json::Value;

use crate::{
    plan_many, recheck, validate_paths, ChangeSet, CommitError, Followed, Graph, Op, Place, Plan,
    PlanError, Policy, RecheckError, Snapshot,
};

/// What kind of failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The request itself is wrong (exit code 2 on the command line).
    Usage,
    /// The change would break an invariant, or a plan does not match its operations.
    Refused,
    /// The folder changed since the plan was made.
    Stale,
    /// Writing failed part-way and was undone.
    Failed,
}

/// A failure, as lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub lines: Vec<String>,
}

impl Failure {
    pub fn usage(message: impl std::fmt::Display) -> Self {
        Failure {
            kind: FailureKind::Usage,
            lines: vec![format!("error: {message}")],
        }
    }

    /// The exit code of the command line for it.
    pub fn exit_code(&self) -> u8 {
        match self.kind {
            FailureKind::Usage => 2,
            _ => 1,
        }
    }

    /// The lines, each ending with a line break.
    pub fn text(&self) -> String {
        self.lines.iter().map(|l| format!("{l}\n")).collect()
    }
}

impl From<PlanError> for Failure {
    fn from(e: PlanError) -> Self {
        match e {
            PlanError::Usage(message) => Failure::usage(message),
            PlanError::Refused(violations) => Failure {
                kind: FailureKind::Refused,
                lines: violations.iter().map(ToString::to_string).collect(),
            },
        }
    }
}

impl From<CommitError> for Failure {
    fn from(e: CommitError) -> Self {
        match e {
            CommitError::Invalid(why) => Failure::usage(why),
            CommitError::Stale(paths) => {
                let mut lines: Vec<String> = paths.iter().map(|p| format!("stale: {p}")).collect();
                lines.push(
                    "the folder changed since the plan was made; nothing was written".to_string(),
                );
                Failure {
                    kind: FailureKind::Stale,
                    lines,
                }
            }
            CommitError::Conflict(paths) => Failure {
                kind: FailureKind::Refused,
                lines: paths
                    .iter()
                    .map(|p| format!("refused [I5] {p}: already exists"))
                    .collect(),
            },
            CommitError::Failed { path, message } => Failure {
                kind: FailureKind::Failed,
                lines: vec![if path.is_empty() {
                    format!("error: {message}")
                } else {
                    format!("failed at {path}: {message}")
                }],
            },
        }
    }
}

/// Plans several operations as one change ([`plan_many`]).
pub fn plan(snapshot: &Snapshot, ops: &[Op], policy: &Policy) -> Result<Plan, Failure> {
    plan_many(snapshot, ops, policy).map_err(Failure::from)
}

/// Reads a plan that came from outside (a saved file, an agent): well formed, with every path
/// inside the root. `what` names the plan in a message that says it is not one.
pub fn received_plan(received: &Value, what: &str) -> Result<ChangeSet, Failure> {
    let changes: ChangeSet = serde_json::from_value(received.clone())
        .map_err(|e| Failure::usage(format!("{what}: {e}")))?;
    validate_paths(&changes).map_err(Failure::usage)?;
    Ok(changes)
}

/// Plans the operations of a received plan again. It has to be not stale, and exactly what its
/// operations give on the hierarchy as it is now — the same JSON value, with no field added, left
/// out or changed. `host` is what is allowed now ([`crate::recheck`]): the plan does not carry it.
pub fn check_received(
    snapshot: &Snapshot,
    changes: &ChangeSet,
    received: &Value,
    host: &Policy,
) -> Result<Plan, Failure> {
    let refused = |e: RecheckError| Failure {
        kind: FailureKind::Refused,
        lines: vec![e.to_string()],
    };
    let planned = match recheck(snapshot, changes, host) {
        Ok(planned) => planned,
        Err(RecheckError::Stale(paths)) => return Err(CommitError::Stale(paths).into()),
        Err(RecheckError::Usage(message)) => return Err(Failure::usage(message)),
        Err(e) => return Err(refused(e)),
    };
    if serde_json::to_value(&planned.changes).as_ref().ok() != Some(received) {
        return Err(refused(RecheckError::NotMatching));
    }
    Ok(planned)
}

/// Where links from outside the hierarchy have to point once a received plan is written
/// ([`crate::follow`]). The plan is checked as it is when it is applied.
pub fn follow(
    snapshot: &Snapshot,
    received: &Value,
    links: &[Place],
    what: &str,
) -> Result<Vec<Followed>, Failure> {
    let changes = received_plan(received, what)?;
    let planned = check_received(snapshot, &changes, received, &Policy::default())?;
    crate::follow(snapshot, &planned, links).map_err(Failure::from)
}

/// Whether two graphs have the same links, resolved the same way.
pub fn same_links(a: &Graph, b: &Graph) -> bool {
    let project = |g: &Graph| -> Vec<(String, String, Option<String>)> {
        let mut v: Vec<_> = g
            .links
            .iter()
            .map(|l| (l.from.clone(), l.link.clone(), l.to.clone()))
            .collect();
        v.sort();
        v
    };
    project(a) == project(b) && a.errors.is_empty() == b.errors.is_empty()
}

/// The line that says what was written.
pub fn applied_line(changes: &ChangeSet) -> String {
    let mut parts = Vec::new();
    let n = changes.moves.len();
    if n > 0 {
        parts.push(format!("{n} {}", if n == 1 { "move" } else { "moves" }));
    }
    let n = changes.creates.len();
    if n > 0 {
        parts.push(format!("{n} created"));
    }
    let n = changes.rewrites.len();
    if n > 0 {
        parts.push(format!(
            "{n} {} rewritten",
            if n == 1 { "link" } else { "links" }
        ));
    }
    let n = changes.deletes.len();
    if n > 0 {
        parts.push(format!("{n} deleted"));
    }
    // A document that only had links rewritten is told by them.
    let n = changes.writes.iter().filter(|w| w.note.is_some()).count();
    if n > 0 {
        parts.push(format!(
            "{n} {} written",
            if n == 1 { "document" } else { "documents" }
        ));
    }
    format!("Applied: {}.", parts.join(", "))
}
