//! What a policy keeps is left as it is: no change writes, moves, splits, merges or deletes it.

use textree::{
    plan, plan_many, recheck, MemoryStore, Op, Plan, PlanError, Policy, RecheckError, Snapshot,
};

fn snapshot() -> Snapshot {
    let mut s = MemoryStore::new();
    for (path, text) in [
        ("index.md", "# Index\n\nSee [trip](notes/trip.md).\n"),
        (
            "notes/trip.md",
            "# Trip\n\nSee [b](../b.md#two).\n\n## One\n\nx\n\n## Two\n\ny\n",
        ),
        ("notes/trip-2.md", "# Second\n"),
        ("notes/deep/far.md", "# Far\n"),
        ("b.md", "# B\n\n## Two\n\nz\n"),
        ("c.md", "# C\n"),
    ] {
        s = s.with_file(path, text.as_bytes());
    }
    Snapshot::read(&s)
}

fn keep(paths: &[&str]) -> Policy {
    Policy {
        keep: paths.iter().map(|p| p.to_string()).collect(),
        ..Policy::default()
    }
}

fn op(json: &str) -> Op {
    serde_json::from_str(json).unwrap()
}

fn mv(from: &str, to: &str) -> Op {
    Op::Move {
        from: from.into(),
        to: to.into(),
    }
}

#[track_caller]
fn refused(result: Result<Plan, PlanError>) -> String {
    match result {
        Err(PlanError::Refused(v)) => {
            assert!(v.iter().all(|v| v.invariant == "keep"), "{v:?}");
            v[0].to_string()
        }
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn no_operation_changes_a_document_that_is_kept() {
    let snap = snapshot();
    for json in [
        r#"{"op":"move","from":"notes/trip.md","to":"trip.md"}"#,
        r#"{"op":"delete","path":"notes/trip.md"}"#,
        r#"{"op":"split","path":"notes/trip.md","level":2}"#,
        r##"{"op":"merge","into":"notes/trip.md","from":["c.md"]}"##,
        r#"{"op":"merge","into":"c.md","from":["b.md","notes/trip.md"]}"#,
        r##"{"op":"replace","path":"notes/trip.md","content":"# Trip\n"}"##,
        r#"{"op":"append","path":"notes/trip.md","content":"more"}"#,
        r#"{"op":"edit_section","path":"notes/trip.md","heading":"One","content":"new"}"#,
        // A folder with the document somewhere in it.
        r#"{"op":"move","from":"notes","to":"places"}"#,
        r#"{"op":"delete","path":"notes"}"#,
    ] {
        // The reason comes before any other, a link that would break included.
        refused(plan(&snap, &op(json), &keep(&["notes/trip.md"])));
        refused(plan(&snap, &op(json), &keep(&["notes"])));
        refused(plan(&snap, &op(json), &keep(&["c.md", "notes/"])));
    }
}

#[test]
fn nothing_new_goes_into_a_folder_that_is_kept() {
    let snap = snapshot();
    let policy = keep(&["notes"]);
    let add = Op::Add {
        path: "notes/new.md".into(),
        content: "# New\n".into(),
    };
    assert_eq!(
        refused(plan(&snap, &add, &policy)),
        "refused [keep] notes/new.md: would be new in notes, which is to be left as it is"
    );
    refused(plan(&snap, &mv("c.md", "notes/c.md"), &policy));
    // The documents a split makes are known only once it is planned.
    let split = Op::Split {
        path: "b.md".into(),
        level: 2,
    };
    let made = plan(&snap, &split, &Policy::default()).unwrap();
    let made = &made.changes.creates[0].path;
    let folder = made.rsplit_once('/').unwrap().0;
    refused(plan(&snap, &split, &keep(&[folder])));
}

#[test]
fn the_rest_can_change_and_links_in_what_is_kept_follow() {
    let snap = snapshot();
    let policy = keep(&["notes/trip.md"]);
    // Names that only begin the same, and other documents of the folder.
    assert!(plan(&snap, &mv("notes/trip-2.md", "second.md"), &policy).is_ok());
    assert!(plan(&snap, &mv("notes/deep", "deep"), &policy).is_ok());
    assert!(plan(&snap, &mv("c.md", "notes/c.md"), &policy).is_ok());
    let moved = plan(&snap, &mv("b.md", "far/b.md"), &policy).unwrap();
    let written = moved
        .changes
        .writes
        .iter()
        .find(|w| w.path == "notes/trip.md");
    assert!(
        written.unwrap().content.contains("](../far/b.md#two)"),
        "{written:?}"
    );
}

#[test]
fn one_kept_document_refuses_the_whole_plan() {
    let ops = ["c.md", "b.md"].map(|p| Op::Append {
        path: p.into(),
        content: "more".into(),
    });
    let why = refused(plan_many(&snapshot(), &ops, &keep(&["B.MD"])));
    assert_eq!(why, "refused [keep] b.md: is to be left as it is");
}

#[test]
fn names_are_compared_in_any_spelling() {
    let composed = "caf\u{e9}.md";
    let decomposed = "cafe\u{301}.md";
    for (stored, kept) in [(composed, decomposed), (decomposed, "CAF\u{c9}.md")] {
        let snap = Snapshot::read(&MemoryStore::new().with_file(stored, b"# C\n"));
        refused(plan(&snap, &mv(stored, "tea.md"), &keep(&[kept])));
    }
}

#[test]
fn a_path_that_could_not_name_anything_is_an_error() {
    let snap = snapshot();
    for path in ["", "/", "/notes", "./notes", "notes\\trip.md", "notes//"] {
        let planned = plan(&snap, &mv("c.md", "d.md"), &keep(&[path]));
        assert!(
            matches!(planned, Err(PlanError::Usage(_))),
            "{path}: {planned:?}"
        );
    }
    assert!(plan(&snap, &mv("c.md", "d.md"), &keep(&["not/there.md"])).is_ok());
}

#[test]
fn a_plan_does_not_carry_what_is_kept_and_is_held_to_it_again() {
    let snap = snapshot();
    let made = plan(&snap, &mv("c.md", "d.md"), &keep(&["b.md"])).unwrap();
    let free = plan(&snap, &mv("c.md", "d.md"), &Policy::default()).unwrap();
    assert_eq!(made.changes, free.changes);
    assert!(recheck(&snap, &made.changes, &keep(&["b.md"])).is_ok());
    let late = recheck(&snap, &made.changes, &keep(&["c.md"])).unwrap_err();
    assert_eq!(
        late.to_string(),
        "refused [keep] c.md: is to be left as it is"
    );
    let split = Op::Split {
        path: "b.md".into(),
        level: 2,
    };
    let split = plan(&snap, &split, &Policy::default()).unwrap();
    let folder = split.changes.creates[0].path.rsplit_once('/').unwrap().0;
    assert!(matches!(
        recheck(&snap, &split.changes, &keep(&[folder])),
        Err(RecheckError::NotAllowed(_))
    ));
    assert!(matches!(
        recheck(&snap, &made.changes, &keep(&["../c.md"])),
        Err(RecheckError::Usage(_))
    ));
}

#[test]
fn a_plan_is_held_to_the_limits_of_the_host_when_it_is_applied() {
    let snap = snapshot();
    let made = plan(&snap, &mv("c.md", "d.md"), &Policy::default()).unwrap();
    let limit = |max_touched| Policy {
        max_touched,
        ..Policy::default()
    };
    assert!(recheck(&snap, &made.changes, &limit(Some(99))).is_ok());
    let over = recheck(&snap, &made.changes, &limit(Some(0))).unwrap_err();
    assert!(over.to_string().starts_with("refused [I4] "), "{over}");
    assert!(over.to_string().ends_with("the limit is 0"), "{over}");
}

#[test]
fn several_operations_are_counted_together_against_the_limits() {
    let snap = Snapshot::read(
        &MemoryStore::new()
            .with_file("x/a.md", "# A\n")
            .with_file("b.md", "# B\n\n[[a]] and [[a]] again.\n"),
    );
    let over = |result: Result<Plan, PlanError>| match result {
        Err(PlanError::Refused(v)) => v[0].to_string(),
        other => panic!("{other:?}"),
    };
    let add = |path: &str| Op::Add {
        path: path.into(),
        content: "# New\n".into(),
    };
    let ops = [add("one.md"), add("two.md"), add("three.md")];
    let limit = |max| Policy {
        max_touched: Some(max),
        ..Policy::default()
    };
    let changes = plan_many(&snap, &ops, &limit(3)).unwrap().changes;
    let why = "refused [I4] one.md: would touch 3 nodes, the limit is 2";
    assert_eq!(over(plan_many(&snap, &ops, &limit(2))), why);
    // A plan from elsewhere is counted the same way.
    assert_eq!(
        recheck(&snap, &changes, &limit(2)).unwrap_err().to_string(),
        why
    );

    // A new `a.md` at the top takes the name over, so both links are rewritten.
    let ops = [add("a.md"), add("two.md")];
    let bytes = |max| Policy {
        max_changed_bytes: Some(max),
        ..Policy::default()
    };
    assert!(plan_many(&snap, &ops, &bytes(1000)).is_ok());
    assert!(over(plan_many(&snap, &ops, &bytes(3))).contains("bytes of links"));
}
