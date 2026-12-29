//! A C interface to Textree over a folder or over documents handed in: one call, JSON in and JSON out.
//!
//! ```text
//! char *textree_call(const char *request);   // request and response are UTF-8 JSON
//! void  textree_free(char *response);        // every response is freed with this
//! ```
//!
//! A request is `{"op": <name>, "root": <folder>, "args": {...}}`, or has in place of `root` a
//! `snapshot`: the documents themselves, from a store the engine does not know
//! (`{"documents": [{"path", "version", "text"}], "assets": [{"path", "version"}]}`; `version` is the
//! store's own, and `text` is null when the bytes are not UTF-8). A response is
//! `{"ok": true, "result": ...}` or `{"ok": false, "error": {"kind": ..., "message": ...}}`, where
//! `kind` is `usage`, `refused`, `stale` or `failed` and `message` is the text the command line
//! prints for the same input. The binding carries the engine's results as they are; it adds no
//! rules of its own.
//!
//! | `op` | `args` | `result` |
//! |---|---|---|
//! | `graph` | — | the relation graph (as `textree graph --json`) |
//! | `check` | — | `{broken: [{path, line, link}], text}` (`text` as `textree check` prints it) |
//! | `tree` | `path?`, `depth?`, `skip?`, `max_tokens?` | the folder and document hierarchy, from `path` (default: the root); folders that are too deep or do not fit are `folded` to a count |
//! | `find` | `query`, `path?`, `tag?`, `skip?`, `max_tokens` | `{hits: [{path, section, line, size, excerpt}], total, next?}` — sections that use the words, best first |
//! | `read` | `path`, `section?` or `line?` or `next?`, `max_tokens` | a page of a document or section: `{path, section?, tags?, line, text, left?, next?, outline?}` |
//! | `related` | `path`, `section?`, `skip?`, `max_tokens` | `{path, related: [{path, title, why}], total, next?}` |
//! | `broken` | `path?`, `skip?`, `max_tokens` | the links that do not resolve: `{broken: [{path, line, link}], total, next?, unreadable?}` |
//! | `prepare` | `text`, `max_tokens` | what is already there about a new text: `{note, paragraphs, new, known, sections, folders, links, tags}` |
//! | `compare` | `plan`, `source`, `max_tokens` | a text held against a plan that files it: `{note, missing: [{line, text, clause?, instead?, only}], added: [{path, line, text, only}], gone?: [{path, line, text}], altered?: [{path, line, was, at?, becomes?}], again?: [{path, line, text, there, says}], unlinked?: [{line, name, link}], new_folders?: [path], placed: [{line, text, path, at?, already?}], left_out?}`; words are compared, not meaning |
//! | `read_document` | `path` | `{path, text, headings, tags, links, backlinks}` |
//! | `documents` | — | `{documents: [{path, text, headings}], unreadable: [{path, message}]}` — every readable document in one call |
//! | `plan` | `operation` (or `operations`, several written-text operations as one plan), `policy?` | the plan (a change set, format 2) |
//! | `follow` | `plan`, `links` (`[{path, heading?}]`) | `{links: [{link, fate, to?}]}` — where links from outside the documents have to point once the plan is written; `fate` is `same`, `moved`, `heading_gone`, `gone` or `unknown` |
//! | `apply` | `plan`, `keep?`, `max_touched?`, `max_bytes?` | `{applied}` — the plan is written only if it is exactly what its operations give now; the others are as in `policy`, which a plan does not carry |
//! | `show_plan` | `plan`, `max_tokens` | the plan when it fits, else what it does to which document, with `left_out` for what is missing; needs neither `root` nor `snapshot` |
//!
//! `apply` on a `snapshot` runs the same checks and writes nothing: its result also has `changes`
//! ([`textree::StoreChanges`]), for the caller to commit in one transaction.

use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

use serde::Deserialize;
use serde_json::{json, Value};
use textree::request::{applied_line, Failure, FailureKind};
use textree::request::{check_received, received_plan};
use textree::{
    build_graph, look, ChangeSet, Graph, NodeKind, Op, Place as Link, Plan, Policy, ReadPort,
    Snapshot, StoredHierarchy,
};
use textree_folder::edit::{apply_outside, plan_changes};
use textree_folder::FolderStore;

#[derive(Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    snapshot: Option<StoredHierarchy>,
    #[serde(default)]
    args: Value,
}

/// Handles one request (the same as [`textree_call`], for Rust callers and tests).
pub fn call(request: &str) -> String {
    let response = match catch_unwind(AssertUnwindSafe(|| handle(request))) {
        Ok(Ok(result)) => json!({"ok": true, "result": result}),
        Ok(Err(f)) => json!({"ok": false, "error": failure_json(&f)}),
        Err(_) => {
            json!({"ok": false, "error": {"kind": "failed", "message": "error: internal error\n"}})
        }
    };
    response.to_string()
}

fn failure_json(f: &Failure) -> Value {
    let kind = match f.kind {
        FailureKind::Usage => "usage",
        FailureKind::Refused => "refused",
        FailureKind::Stale => "stale",
        FailureKind::Failed => "failed",
    };
    json!({"kind": kind, "message": f.text()})
}

/// Where the documents are.
enum Place {
    Folder(FolderStore),
    Given(StoredHierarchy),
}

impl Place {
    fn port(&self) -> &dyn ReadPort {
        match self {
            Place::Folder(store) => store,
            Place::Given(hierarchy) => hierarchy,
        }
    }

    fn plan(&self, ops: &[Op], policy: &Policy) -> Result<Plan, Failure> {
        match self {
            Place::Folder(store) => plan_changes(store, ops, policy),
            Place::Given(given) => textree::request::plan(&Snapshot::read(given), ops, policy),
        }
    }

    fn apply(&self, received: &Value, host: &Policy) -> Result<Value, Failure> {
        match self {
            Place::Folder(store) => {
                let planned = apply_outside(store, received, host, "plan")?;
                Ok(json!({"applied": applied_line(&planned.changes)}))
            }
            Place::Given(given) => {
                let changes = received_plan(received, "plan")?;
                let planned = check_received(&Snapshot::read(given), &changes, received, host)?;
                let changes = given.changes(&planned).map_err(|why| Failure {
                    kind: FailureKind::Failed,
                    lines: vec![format!("error: {why}")],
                })?;
                Ok(json!({"applied": applied_line(&planned.changes), "changes": changes}))
            }
        }
    }
}

fn handle(request: &str) -> Result<Value, Failure> {
    let request: Request =
        serde_json::from_str(request).map_err(|e| Failure::usage(format!("not a request: {e}")))?;
    if request.op == "show_plan" {
        let plan: ChangeSet = field(&request.args, "plan")?;
        return Ok(look::shown(&plan, field(&request.args, "max_tokens")?)?);
    }
    let place = match (request.root, request.snapshot) {
        (Some(root), None) => Place::Folder(FolderStore::open(root).map_err(Failure::usage)?),
        (None, Some(given)) => Place::Given(given),
        _ => {
            return Err(Failure::usage(
                "not a request: give root or snapshot, one of them",
            ))
        }
    };
    let store = place.port();
    let args = &request.args;
    match request.op.as_str() {
        "graph" => to_value(&graph_of(store)),
        "check" => Ok(check(store)),
        "read_document" => read_document(store, required_str(args, "path")?),
        "documents" => documents(store),
        "plan" => {
            let ops: Vec<Op> = match args.get("operations") {
                None | Some(Value::Null) => vec![field(args, "operation")?],
                Some(_) => field(args, "operations")?,
            };
            let policy: Policy = optional(args, "policy")?;
            let planned = place.plan(&ops, &policy)?;
            to_value(&planned.changes)
        }
        "apply" => {
            let received = args
                .get("plan")
                .ok_or_else(|| Failure::usage("missing argument: plan"))?;
            let host = Policy {
                keep: optional(args, "keep")?,
                max_touched: optional(args, "max_touched")?,
                max_changed_bytes: optional(args, "max_bytes")?,
                ..Policy::default()
            };
            place.apply(received, &host)
        }
        "follow" => {
            let received = args
                .get("plan")
                .ok_or_else(|| Failure::usage("missing argument: plan"))?;
            let links: Vec<Link> = field(args, "links")?;
            let followed =
                textree::request::follow(&Snapshot::read(store), received, &links, "plan")?;
            Ok(json!({"links": to_value(&followed)?}))
        }
        op if look::OPS.contains(&op) => look::answer(store, op, args),
        other => Err(Failure::usage(format!("unknown op: {other}"))),
    }
}

fn to_value<T: serde::Serialize>(value: &T) -> Result<Value, Failure> {
    serde_json::to_value(value).map_err(Failure::usage)
}

fn field<T: serde::de::DeserializeOwned>(args: &Value, name: &str) -> Result<T, Failure> {
    let value = args
        .get(name)
        .ok_or_else(|| Failure::usage(format!("missing argument: {name}")))?;
    serde_json::from_value(value.clone()).map_err(|e| Failure::usage(format!("{name}: {e}")))
}

/// An argument that may be left out or null.
fn optional<T: serde::de::DeserializeOwned + Default>(
    args: &Value,
    name: &str,
) -> Result<T, Failure> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(T::default()),
        Some(_) => field(args, name),
    }
}

fn required_str<'a>(args: &'a Value, name: &str) -> Result<&'a str, Failure> {
    optional_str(args, name)?.ok_or_else(|| Failure::usage(format!("missing argument: {name}")))
}

fn optional_str<'a>(args: &'a Value, name: &str) -> Result<Option<&'a str>, Failure> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(Failure::usage(format!("{name}: expected a string"))),
    }
}

fn graph_of(store: &dyn ReadPort) -> Graph {
    build_graph(store)
}

fn check(store: &dyn ReadPort) -> Value {
    let graph = graph_of(store);
    let mut text = String::new();
    for b in &graph.broken {
        text.push_str(&format!("{}:{}: broken link {}\n", b.from, b.line, b.link));
    }
    if graph.broken.is_empty() {
        text.push_str("no broken links\n");
    }
    let broken: Vec<Value> = graph
        .broken
        .iter()
        .map(|b| json!({"path": b.from, "line": b.line, "link": b.link}))
        .collect();
    let unreadable: Vec<Value> = graph
        .errors
        .iter()
        .map(|e| json!({"path": e.path, "message": e.message}))
        .collect();
    json!({"broken": broken, "unreadable": unreadable, "text": text})
}

/// A path given to a read tool has to name a node of the folder as the engine lists it (hidden
/// names and what lies behind symbolic links to folders are never listed). It is returned as the
/// folder spells it, whichever normalization form it was given in.
fn known_node(store: &dyn ReadPort, path: &str) -> Result<(String, NodeKind), Failure> {
    textree::path::check_inside_root(path)
        .map_err(|why| Failure::usage(format!("path {path:?} {why}")))?;
    let nodes = store.list().nodes;
    let stored = textree::path::stored_spelling(nodes.iter().map(|n| n.path.as_str()), path);
    nodes
        .iter()
        .find(|n| n.path == stored)
        .map(|n| (stored.clone(), n.kind))
        .ok_or_else(|| Failure::usage(format!("no such document or folder: {path}")))
}

fn documents(store: &dyn ReadPort) -> Result<Value, Failure> {
    let snapshot = textree::Snapshot::read(store);
    let graph = snapshot.graph();
    let mut docs = Vec::new();
    for d in &graph.documents {
        let Ok(bytes) = store.read(&d.path) else {
            continue;
        };
        let body = bytes
            .strip_prefix(&[0xEF, 0xBB, 0xBF])
            .unwrap_or(&bytes[..]);
        let Ok(text) = std::str::from_utf8(body) else {
            continue;
        };
        docs.push(json!({"path": d.path, "text": text, "headings": d.headings}));
    }
    let unreadable: Vec<Value> = snapshot
        .unreadable
        .iter()
        .map(|i| json!({"path": i.path, "message": i.message}))
        .collect();
    Ok(json!({"documents": docs, "unreadable": unreadable}))
}

fn read_document(store: &dyn ReadPort, path: &str) -> Result<Value, Failure> {
    let path = match known_node(store, path)? {
        (stored, NodeKind::Document) => stored,
        _ => return Err(Failure::usage(format!("not a document: {path}"))),
    };
    let path = path.as_str();
    let bytes = store
        .read(path)
        .map_err(|e| Failure::usage(format!("{path}: {e}")))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| Failure::usage(format!("{path}: not valid UTF-8 text")))?;
    let graph = graph_of(store);
    let doc = graph.documents.iter().find(|d| d.path == path);
    let links: Vec<&textree::Link> = graph.links.iter().filter(|l| l.from == path).collect();
    let backlinks: Vec<&textree::Link> = graph
        .links
        .iter()
        .filter(|l| l.to.as_deref() == Some(path))
        .collect();
    Ok(json!({
        "path": path,
        "text": text,
        "headings": doc.map(|d| &d.headings),
        "tags": doc.map(|d| &d.tags),
        "links": links,
        "backlinks": backlinks,
    }))
}

/// Handles one request. `request` is a NUL-terminated UTF-8 JSON string; the response is one too
/// and has to be freed with [`textree_free`]. Never returns null.
///
/// # Safety
///
/// `request` has to be null or point at a NUL-terminated string that stays valid for the call.
#[no_mangle]
pub unsafe extern "C" fn textree_call(request: *const c_char) -> *mut c_char {
    let response = if request.is_null() {
        json!({"ok": false, "error": {"kind": "usage", "message": "error: no request\n"}})
            .to_string()
    } else {
        match CStr::from_ptr(request).to_str() {
            Ok(text) => call(text),
            Err(_) => json!({"ok": false, "error": {"kind": "usage", "message": "error: the request is not UTF-8\n"}})
                .to_string(),
        }
    };
    // JSON text never contains a NUL byte (it would be escaped).
    CString::new(response).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Frees a response of [`textree_call`].
///
/// # Safety
///
/// `response` has to be null or a pointer returned by [`textree_call`] that was not freed yet.
#[no_mangle]
pub unsafe extern "C" fn textree_free(response: *mut c_char) {
    if !response.is_null() {
        drop(CString::from_raw(response));
    }
}
