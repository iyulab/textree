//! A plan as it is shown to a reader with little room.
//!
//! A plan names every document it read and has the whole new text of what it writes, so it grows
//! with the hierarchy and not with the change. Whoever applies it needs all of that; whoever
//! decides about it needs to see what becomes of what.

use serde_json::{json, Map, Value};

use super::size::Room;
use super::{check_room, LookError};
use crate::ChangeSet;

/// What a shortened plan lists, the first ones first in line for room.
const LISTS: [&str; 8] = [
    "new_broken",
    "deletes",
    "moves",
    "creates",
    "writes",
    "remove_folders",
    "orphaned",
    "rewrites",
];

/// The plan itself when it fits. When it does not: what it does to which document, without the texts, the
/// operations and the documents it read, each list as far as it fits. `left_out` then has the
/// number of entries (`texts`: of texts) that are missing. A shortened plan is for reading; it cannot be
/// applied.
pub fn shown(plan: &ChangeSet, max_tokens: usize) -> Result<Value, LookError> {
    check_room(max_tokens)?;
    let whole = serde_json::to_value(plan).map_err(|e| LookError::Usage(e.to_string()))?;
    let mut room = Room::new(max_tokens);
    if room.take(&whole) {
        return Ok(whole);
    }
    let mut short = Map::new();
    let mut left_out = Map::new();
    for name in ["version", "policy"] {
        short.insert(name.into(), whole[name].clone());
    }
    left_out.insert("ops".into(), json!(plan.ops.len()));
    left_out.insert("reads".into(), json!(plan.reads.len()));
    left_out.insert(
        "texts".into(),
        json!(plan.creates.len() + plan.writes.len()),
    );
    // What goes around the lists, with the largest numbers it can carry.
    let mut around = (short.clone(), left_out.clone());
    for name in LISTS {
        around.0.insert(name.into(), json!([]));
        around
            .1
            .insert(name.into(), json!(entries(&whole, name).len()));
    }
    room.take(&around);
    for name in LISTS {
        let all = entries(&whole, name);
        // Half of what is left, so that a long list leaves room for the ones after it.
        let mut share = room.share(2);
        let mut listed = Vec::new();
        for entry in all {
            let mut entry = entry.clone();
            if let Some(entry) = entry.as_object_mut() {
                entry.remove("content");
            }
            if !share.take(&entry) {
                break;
            }
            room.take(&entry);
            listed.push(entry);
        }
        if listed.len() < all.len() {
            left_out.insert(name.into(), json!(all.len() - listed.len()));
        }
        if whole.get(name).is_some() {
            short.insert(name.into(), Value::Array(listed));
        }
    }
    short.insert("left_out".into(), Value::Object(left_out));
    Ok(Value::Object(short))
}

fn entries<'a>(plan: &'a Value, name: &str) -> &'a [Value] {
    plan.get(name).and_then(Value::as_array).map_or(&[], |v| v)
}
