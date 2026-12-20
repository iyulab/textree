//! Links from outside the hierarchy: where they have to point after a change.

use textree::{follow, plan, plan_many, Fate, MemoryStore, Op, Place, Plan, Policy, Snapshot};

fn snapshot() -> Snapshot {
    let mut s = MemoryStore::new();
    for (path, text) in [
        ("a.md", "# A\n\n## Notes\n\nx\n"),
        (
            "b.md",
            "# B\n\nIntro.\n\n## One\n\nx\n\n### Deep\n\nq\n\n## Two (half)\n\ny\n",
        ),
        ("c d/e.md", "# E\n\n## Notes\n\nz\n\n## Notes\n\nw\n"),
        ("c d/map.png", "png"),
        ("links-from-outside-0.md", "# Taken\n"),
    ] {
        s = s.with_file(path, text.as_bytes());
    }
    Snapshot::read(&s)
}

fn place(link: &str) -> Place {
    let (path, heading) = match link.split_once('#') {
        Some((path, heading)) => (path, Some(heading.to_string())),
        None => (link, None),
    };
    Place {
        path: path.to_string(),
        heading,
    }
}

/// Each link with what becomes of it: `(link, fate, where to)`.
#[track_caller]
fn expect(planned: &Plan, cases: &[(&str, Fate, &str)]) {
    let links: Vec<Place> = cases.iter().map(|c| place(c.0)).collect();
    let followed = follow(&snapshot(), planned, &links).unwrap();
    assert_eq!(followed.len(), cases.len());
    for (f, (link, fate, to)) in followed.iter().zip(cases) {
        assert_eq!(f.link, place(link));
        let got = f.to.as_ref().map_or(String::new(), |p| match &p.heading {
            Some(h) => format!("{}#{h}", p.path),
            None => p.path.clone(),
        });
        assert_eq!((f.fate, got.as_str()), (*fate, *to), "{link}");
    }
}

fn planned(json: &str, policy: &Policy) -> Plan {
    let op: Op = serde_json::from_str(json).unwrap();
    plan(&snapshot(), &op, policy).unwrap()
}

#[test]
fn a_move_takes_everything_in_a_folder_along() {
    let p = planned(
        r#"{"op":"move","from":"c d","to":"far/c"}"#,
        &Policy::default(),
    );
    expect(
        &p,
        &[
            ("c d/e.md#Notes", Fate::Moved, "far/c/e.md#Notes"),
            ("c d/map.png", Fate::Moved, "far/c/map.png"),
            ("c d", Fate::Moved, "far/c"),
            ("a.md", Fate::Same, "a.md"),
            ("no/such.md", Fate::Unknown, ""),
        ],
    );
}

#[test]
fn a_split_sends_a_heading_to_the_document_it_went_to() {
    let p = planned(
        r#"{"op":"split","path":"b.md","level":2}"#,
        &Policy::default(),
    );
    let of = |title: &str| {
        let c = p.changes.creates.iter().find(|c| c.content.contains(title));
        c.unwrap().path.clone()
    };
    let (one, two) = (of("# One"), of("# Two (half)"));
    expect(
        &p,
        &[
            ("b.md", Fate::Moved, "b/b.md"),
            ("b.md#b", Fate::Moved, "b/b.md#b"),
            ("b.md#One", Fate::Moved, &format!("{one}#One")),
            ("b.md#deep", Fate::Moved, &format!("{one}#deep")),
            ("b.md#two-half", Fate::Moved, &format!("{two}#two-half")),
            // It never named a heading, so it stays with the document.
            ("b.md#nothing", Fate::Moved, "b/b.md#nothing"),
            ("a.md#notes", Fate::Same, "a.md#notes"),
            ("c d/e.md#notes-1", Fate::Same, "c d/e.md#notes-1"),
            ("c d/map.png", Fate::Same, "c d/map.png"),
        ],
    );
}

#[test]
fn a_merge_sends_a_document_to_its_section() {
    let p = planned(
        r#"{"op":"merge","into":"a.md","from":["c d/e.md","b.md"]}"#,
        &Policy::default(),
    );
    expect(
        &p,
        &[
            ("b.md", Fate::Moved, "a.md#b"),
            ("b.md#deep", Fate::Moved, "a.md#deep"),
            // Headings that read the same are numbered anew.
            ("c d/e.md#notes", Fate::Moved, "a.md#notes-1"),
            ("c d/e.md#notes-1", Fate::Moved, "a.md#notes-2"),
            ("a.md#notes", Fate::Same, "a.md#notes"),
        ],
    );
}

#[test]
fn what_a_delete_takes_is_gone() {
    let p = planned(r#"{"op":"delete","path":"c d"}"#, &Policy::default());
    expect(
        &p,
        &[
            ("c d/e.md#notes", Fate::Gone, ""),
            ("c d/map.png", Fate::Gone, ""),
            ("c d/", Fate::Gone, ""),
            ("b.md#one", Fate::Same, "b.md#one"),
        ],
    );
}

#[test]
fn a_new_text_may_lose_a_heading() {
    let ops: Vec<Op> = serde_json::from_str(
        r###"[{"op":"replace","path":"b.md","content":"# B\n\n## One\n"},
            {"op":"append","path":"a.md","content":"## More"}]"###,
    )
    .unwrap();
    let p = plan_many(&snapshot(), &ops, &Policy::default()).unwrap();
    expect(
        &p,
        &[
            ("b.md#one", Fate::Same, "b.md#one"),
            ("b.md#deep", Fate::HeadingGone, "b.md"),
            ("b.md#nothing", Fate::Same, "b.md#nothing"),
            ("a.md#notes", Fate::Same, "a.md#notes"),
        ],
    );
}
