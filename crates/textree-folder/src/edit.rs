//! Planning and applying changes to a folder: [`textree::request`], with what only a folder on disk
//! needs checked.

use serde_json::Value;
use textree::request::{check_received, received_plan, same_links, Failure, FailureKind};
use textree::{build_graph, CommitError, Op, Plan, Policy, Snapshot};

use crate::FolderStore;

/// Plans one operation on the folder as it is now. The plan is also checked against the disk:
/// a destination behind a symbolic link, or one that something the listing does not show
/// already takes, is refused.
pub fn plan_change(store: &FolderStore, op: &Op, policy: &Policy) -> Result<Plan, Failure> {
    plan_changes(store, std::slice::from_ref(op), policy)
}

/// Plans several operations as one change ([`textree::plan_many`]) on the folder as it is now,
/// with the same checks against the disk as [`plan_change`].
pub fn plan_changes(store: &FolderStore, ops: &[Op], policy: &Policy) -> Result<Plan, Failure> {
    let planned = textree::request::plan(&Snapshot::read(store), ops, policy)?;
    if let Err(CommitError::Invalid(why)) = store.preflight(&planned.changes) {
        return Err(Failure {
            kind: FailureKind::Refused,
            lines: vec![format!("refused [I5] {why}")],
        });
    }
    let taken = store.taken(&planned.changes);
    if !taken.is_empty() {
        return Err(CommitError::Conflict(taken).into());
    }
    Ok(planned)
}

/// Writes a plan that was just made. After writing, and before it is final, the folder has to be
/// what the plan said it would be; if it is not, everything is put back.
pub fn commit_planned(store: &FolderStore, planned: &Plan) -> Result<(), Failure> {
    let verify = |s: &FolderStore| -> Result<(), String> {
        if same_links(&planned.expected, &build_graph(s)) {
            Ok(())
        } else {
            Err("the folder after writing does not match the plan".to_string())
        }
    };
    store
        .commit_checked(&planned.changes, &verify)
        .map(|_| ())
        .map_err(Failure::from)
}

/// Writes a plan that came from outside (a saved file, an agent) as the JSON it came in, when
/// [`check_received`] finds nothing wrong with it. `what` names the plan in a message that says it
/// is not one, and `keep` is what to leave as it is ([`Policy::keep`]).
pub fn apply_outside(
    store: &FolderStore,
    received: &Value,
    keep: &[String],
    what: &str,
) -> Result<Plan, Failure> {
    let changes = received_plan(received, what)?;
    store.preflight(&changes).map_err(Failure::from)?;
    let planned = check_received(&Snapshot::read(store), &changes, received, keep)?;
    commit_planned(store, &planned)?;
    Ok(planned)
}
