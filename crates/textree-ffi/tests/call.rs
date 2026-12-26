//! The JSON interface gives what the command line gives for the same folder.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{json, Value};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("textree-ffi-test-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn file(&self, path: &str, body: &str) -> &Self {
        let full = self.0.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, body).unwrap();
        self
    }

    fn call(&self, op: &str, args: Value) -> Value {
        let request = json!({"op": op, "root": self.0.to_str().unwrap(), "args": args});
        serde_json::from_str(&textree_ffi::call(&request.to_string())).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn folder() -> Scratch {
    let s = Scratch::new();
    s.file(
        "index.md",
        "# Index\n\nSee [trip](notes/trip.md) and [[nowhere]].\n",
    )
    .file(
        "notes/trip.md",
        "# Trip\n\n## Day 1\n\nBack to [[index]].\n",
    );
    s
}

#[test]
fn check_lists_broken_links_as_the_command_line_does() {
    let s = folder();
    let r = s.call("check", json!({}));
    assert_eq!(r["ok"], true);
    assert_eq!(r["result"]["text"], "index.md:3: broken link [[nowhere]]\n");
    assert_eq!(
        r["result"]["broken"],
        json!([{"path": "index.md", "line": 3, "link": "[[nowhere]]"}])
    );
}

#[test]
fn read_document_gives_text_links_and_backlinks() {
    let s = folder();
    let r = s.call("read_document", json!({"path": "notes/trip.md"}));
    assert_eq!(r["ok"], true, "{r}");
    let d = &r["result"];
    assert_eq!(d["text"], "# Trip\n\n## Day 1\n\nBack to [[index]].\n");
    assert_eq!(d["headings"][1]["text"], "Day 1");
    assert_eq!(d["links"][0]["to"], "index.md");
    assert_eq!(d["backlinks"][0]["from"], "index.md");
}

#[test]
fn tree_is_the_hierarchy() {
    let s = folder();
    let r = s.call("tree", json!({}));
    let root = &r["result"];
    assert_eq!(root["children"][0]["path"], "index.md");
    assert_eq!(root["children"][0]["title"], "Index");
    assert_eq!(root["children"][1]["kind"], "collection");
    assert_eq!(root["children"][1]["children"][0]["path"], "notes/trip.md");
    let sub = s.call("tree", json!({"path": "notes"}));
    assert_eq!(sub["result"]["children"].as_array().unwrap().len(), 1);
}

#[test]
fn a_plan_applies_once_then_is_stale() {
    let s = folder();
    let plan = s.call(
        "plan",
        json!({"operation": {"op": "move", "from": "notes/trip.md", "to": "archive/trip.md"}}),
    );
    assert_eq!(plan["ok"], true, "{plan}");
    assert!(
        s.0.join("notes/trip.md").exists(),
        "planning writes nothing"
    );
    let applied = s.call("apply", json!({"plan": plan["result"]}));
    assert_eq!(
        applied["result"]["applied"],
        "Applied: 1 move, 1 link rewritten."
    );
    assert!(s.0.join("archive/trip.md").exists());
    let again = s.call("apply", json!({"plan": plan["result"]}));
    assert_eq!(again["ok"], false);
    assert_eq!(again["error"]["kind"], "stale");
    assert!(again["error"]["message"]
        .as_str()
        .unwrap()
        .starts_with("stale: "));
}

#[test]
fn a_tampered_plan_is_refused() {
    let s = folder();
    let mut plan = s.call(
        "plan",
        json!({"operation": {"op": "move", "from": "notes/trip.md", "to": "archive/trip.md"}}),
    )["result"]
        .clone();
    plan["writes"][0]["content"] = json!("PWNED\n");
    let r = s.call("apply", json!({"plan": plan}));
    assert_eq!(r["error"]["kind"], "refused");
    assert_eq!(
        r["error"]["message"],
        "refused [plan]: the plan does not match what its operations produce on this folder\n"
    );
    assert!(s.0.join("notes/trip.md").exists());
}

#[test]
fn paths_outside_the_folder_are_usage_errors() {
    let s = folder();
    for path in ["../x.md", "/etc/passwd", ".git/x.md", "a\\..\\..\\x.md"] {
        let r = s.call("read_document", json!({"path": path}));
        assert_eq!(r["error"]["kind"], "usage", "{path}: {r}");
        let r = s.call(
            "plan",
            json!({"operation": {"op": "add", "path": path, "content": "x"}}),
        );
        assert_eq!(r["ok"], false, "{path}: {r}");
    }
}

#[test]
fn a_bad_request_is_an_error_not_a_crash() {
    let s = folder();
    for r in [
        textree_ffi::call("not json"),
        s.call("nope", json!({})).to_string(),
        s.call("read_document", json!({})).to_string(),
        s.call("read_document", json!({"path": 3})).to_string(),
        s.call("plan", json!({"operation": {"op": "fly"}}))
            .to_string(),
    ] {
        let r: Value = serde_json::from_str(&r).unwrap();
        assert_eq!(r["ok"], false, "{r}");
        assert_eq!(r["error"]["kind"], "usage", "{r}");
        assert!(r["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("error: "));
    }
}

#[test]
fn a_path_in_the_other_normalization_form_reads_the_stored_document() {
    // The same syllable, decomposed (as some file systems store names) and composed.
    let (decomposed, composed) = ("\u{1100}\u{1161}", "\u{AC00}");
    let s = Scratch::new();
    s.file(&format!("{decomposed}/{decomposed}.md"), "# A\n");
    let r = s.call(
        "read_document",
        json!({"path": format!("{composed}/{composed}.md")}),
    );
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["path"], format!("{decomposed}/{decomposed}.md"));
    let r = s.call("tree", json!({"path": composed}));
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["result"]["path"], decomposed);
}

#[test]
fn look_ups_answer_within_their_room_and_say_what_is_wrong() {
    let s = folder();
    let found = s.call("find", json!({"query": "back day", "max_tokens": 500}));
    assert_eq!(found["result"]["hits"][0]["path"], "notes/trip.md");
    assert_eq!(
        found["result"]["hits"][0]["section"],
        json!(["Trip", "Day 1"])
    );
    let page = s.call(
        "read",
        json!({"path": "notes/trip.md", "line": 3, "max_tokens": 500}),
    );
    assert_eq!(page["result"]["text"], "## Day 1\n\nBack to [[index]].\n");
    let related = s.call("related", json!({"path": "index.md", "max_tokens": 500}));
    assert_eq!(related["result"]["related"][0]["path"], "notes/trip.md");
    let broken = s.call("broken", json!({"max_tokens": 500}));
    assert_eq!(broken["result"]["broken"][0]["link"], "[[nowhere]]");
    let known = s.call(
        "prepare",
        json!({"text": "Back to [[index]].", "max_tokens": 500}),
    );
    assert_eq!(known["result"]["known"][0]["at"]["line"], 5);

    for (op, args, message) in [
        (
            "find",
            json!({"query": "x"}),
            "error: missing argument: max_tokens\n",
        ),
        (
            "find",
            json!({"query": "x", "max_tokens": -1}),
            "error: max_tokens: expected a whole number, 0 or more\n",
        ),
        (
            "read",
            json!({"path": "no.md", "max_tokens": 500}),
            "error: no such document or folder: no.md\n",
        ),
        (
            "read",
            json!({"path": "../x.md", "max_tokens": 500}),
            "error: path \"../x.md\"",
        ),
    ] {
        let r = s.call(op, args);
        assert_eq!(r["ok"], false);
        assert_eq!(r["error"]["kind"], "usage");
        assert!(r["error"]["message"].as_str().unwrap().starts_with(message));
    }
}

#[test]
fn a_text_is_held_against_a_plan() {
    let op = json!({"op": "append", "path": "notes/trip.md", "content": "Home by 7."});
    let plan = given(&snapshot(), "plan", json!({"operation": op}))["result"].clone();
    let compared = given(
        &snapshot(),
        "compare",
        json!({"plan": plan, "source": "home by 7\ncall Tolvane", "max_tokens": 1000}),
    );
    let compared = &compared["result"];
    assert_eq!(compared["missing"][0]["line"], 2);
    assert_eq!(compared["placed"][0]["at"], 7);
    let bad = given(
        &snapshot(),
        "compare",
        json!({"plan": 1, "source": "x", "max_tokens": 1000}),
    );
    assert_eq!(bad["error"]["kind"], "usage");
}

/// A request on documents handed in rather than on a folder.
fn given(snapshot: &Value, op: &str, args: Value) -> Value {
    let request = json!({"op": op, "snapshot": snapshot, "args": args});
    serde_json::from_str(&textree_ffi::call(&request.to_string())).unwrap()
}

fn snapshot() -> Value {
    json!({
        "documents": [
            {"path": "index.md", "version": "7", "text": "# Index\n\nSee [trip](notes/trip.md) and [[nowhere]].\n"},
            {"path": "notes/trip.md", "version": "3", "text": "# Trip\n\n## Day 1\n\nBack to [[index]].\n"},
        ],
        "assets": [{"path": "notes/map.png", "version": "a"}],
    })
}

#[test]
fn documents_handed_in_answer_as_the_same_folder_does() {
    let s = folder();
    s.file("notes/map.png", "x");
    for (op, args) in [
        ("graph", json!({})),
        ("check", json!({})),
        ("documents", json!({})),
        ("tree", json!({})),
        ("read_document", json!({"path": "notes/trip.md"})),
        ("find", json!({"query": "trip", "max_tokens": 3000})),
        ("related", json!({"path": "index.md", "max_tokens": 3000})),
        ("broken", json!({"max_tokens": 3000})),
        (
            "prepare",
            json!({"text": "Back to [[index]].", "max_tokens": 3000}),
        ),
        ("review", json!({"max_tokens": 3000})),
        ("read_document", json!({"path": "gone.md"})),
    ] {
        let mut answer = given(&snapshot(), op, args.clone());
        let mut folder = s.call(op, args);
        // The versions are each store's own.
        if op == "graph" {
            for graph in [&mut answer, &mut folder] {
                for d in graph["result"]["documents"].as_array_mut().unwrap() {
                    d["version"].take();
                }
            }
        }
        assert_eq!(answer, folder, "{op}");
    }
}

#[test]
fn applying_on_documents_handed_in_gives_the_changes_to_commit() {
    let plan = given(
        &snapshot(),
        "plan",
        json!({"operation": {"op": "move", "from": "notes/trip.md", "to": "trip.md"}}),
    )["result"]
        .clone();
    assert_eq!(
        plan["reads"][0],
        json!({"path": "index.md", "version": "7"})
    );
    let done = given(&snapshot(), "apply", json!({"plan": plan}));
    assert_eq!(done["ok"], true, "{done}");
    assert_eq!(
        done["result"]["changes"],
        json!({
            "expected": [
                {"path": "index.md", "version": "7"},
                {"path": "notes/map.png", "version": null},
                {"path": "notes/trip.md", "version": "3"},
            ],
            "renames": [{"from": "notes/trip.md", "to": "trip.md"}],
            "puts": [{"path": "index.md", "content": "# Index\n\nSee [trip](trip.md) and [[nowhere]].\n"}],
            "deletes": [],
        })
    );

    // Any other document changed: stale, as in a folder.
    let mut later = snapshot();
    later["documents"][0]["version"] = json!("8");
    let stale = given(&later, "apply", json!({"plan": plan}));
    assert_eq!(stale["error"]["kind"], "stale");
    // A document more: stale too.
    let mut more = snapshot();
    more["documents"]
        .as_array_mut()
        .unwrap()
        .push(json!({"path": "new.md", "version": "1", "text": ""}));
    let stale = given(&more, "apply", json!({"plan": plan}));
    assert_eq!(stale["error"]["kind"], "stale");
    // A plan that was changed is refused.
    let mut edited = plan.clone();
    edited["writes"][0]["content"] = json!("gone");
    let refused = given(&snapshot(), "apply", json!({"plan": edited}));
    assert_eq!(refused["error"]["kind"], "refused");
}

#[test]
fn a_request_names_a_folder_or_hands_documents_in() {
    for request in [
        json!({"op": "check"}),
        json!({"op": "check", "root": ".", "snapshot": {"documents": []}}),
    ] {
        let r: Value = serde_json::from_str(&textree_ffi::call(&request.to_string())).unwrap();
        assert_eq!(r["error"]["kind"], "usage");
    }
    let hidden = given(
        &json!({"documents": [{"path": ".a/b.md", "version": "1", "text": ""}]}),
        "check",
        json!({}),
    );
    assert_eq!(hidden["error"]["kind"], "usage");
    assert!(hidden["error"]["message"]
        .as_str()
        .unwrap()
        .contains("hidden"));
}

#[test]
fn what_is_kept_is_left_alone_when_planning_and_when_applying() {
    let s = folder();
    let path = "index.md";
    for stored in [false, true] {
        let call = |op: &str, args: Value| {
            if stored {
                given(&snapshot(), op, args)
            } else {
                s.call(op, args)
            }
        };
        let operation = json!({"op": "append", "path": path, "content": "more"});
        let keep = json!([path]);
        let refused = call(
            "plan",
            json!({"operation": operation, "policy": {"keep": keep}}),
        );
        assert_eq!(refused["error"]["kind"], "refused", "{refused}");
        // Marked only after the plan was made.
        let plan = call("plan", json!({"operation": operation}));
        assert_eq!(plan["ok"], true, "{plan}");
        let late = call("apply", json!({"plan": plan["result"], "keep": keep}));
        assert_eq!(
            late["error"]["message"],
            "refused [keep] index.md: is to be left as it is\n"
        );
        let wrong = call("apply", json!({"plan": plan["result"], "keep": path}));
        assert_eq!(wrong["error"]["kind"], "usage");
        let other = json!({"plan": plan["result"], "keep": ["other.md"]});
        assert_eq!(call("apply", other)["ok"], true);
    }
}

#[test]
fn links_from_outside_are_followed_through_a_plan() {
    let s = folder();
    let merge = json!({"op": "merge", "into": "index.md", "from": ["notes/trip.md"]});
    let links = json!([{"path": "notes/trip.md", "heading": "day-1"}, {"path": "no.md"}]);
    let wanted = json!({"links": [
        {"link": {"path": "notes/trip.md", "heading": "day-1"}, "fate": "moved",
         "to": {"path": "index.md", "heading": "day-1"}},
        {"link": {"path": "no.md"}, "fate": "unknown"},
    ]});
    let plan = s.call("plan", json!({"operation": merge}))["result"].clone();
    let followed = s.call("follow", json!({"plan": plan, "links": links}));
    assert_eq!(followed["result"], wanted, "{followed}");
    let mut edited = plan.clone();
    edited["writes"][0]["content"] = json!("gone");
    let refused = s.call("follow", json!({"plan": edited, "links": links}));
    assert_eq!(refused["error"]["kind"], "refused");
    let wrong = s.call("follow", json!({"plan": plan, "links": [{"anchor": "x"}]}));
    assert_eq!(wrong["error"]["kind"], "usage");
}
