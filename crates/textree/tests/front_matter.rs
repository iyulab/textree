//! Links written in the front matter: what counts as one, and that they follow a change.

use textree::{build_graph, plan, Graph, LinkKind, MemoryStore, Op, Plan, Policy, Snapshot};

fn store(files: &[(&str, &str)]) -> MemoryStore {
    files.iter().fold(MemoryStore::new(), |s, (path, text)| {
        s.with_file(path, text)
    })
}

fn graph(files: &[(&str, &str)]) -> Graph {
    build_graph(&store(files))
}

/// The links of `a.md` with this front matter, as written.
fn links(front_matter: &str) -> Vec<String> {
    let text = format!("---\n{front_matter}\n---\n\n# A\n");
    let g = graph(&[("a.md", &text), ("b.md", "x"), ("c.md", "x")]);
    g.links
        .iter()
        .map(|l| {
            assert_eq!(l.kind, LinkKind::FrontMatter);
            assert_eq!(&text[l.range.start..l.range.end], l.link);
            l.link.clone()
        })
        .collect()
}

fn planned(files: &[(&str, &str)], op: Op) -> Plan {
    plan(&Snapshot::read(&store(files)), &op, &Policy::default()).expect("a plan")
}

fn moved(files: &[(&str, &str)], from: &str, to: &str) -> String {
    let op = Op::Move {
        from: from.into(),
        to: to.into(),
    };
    let plan = planned(files, op);
    let written = &plan.changes.writes;
    assert_eq!(written.len(), 1, "{written:?}");
    written[0].content.clone()
}

#[test]
fn a_link_in_a_string_is_one() {
    for front_matter in [
        "related: \"[[b]]\"",
        "related: '[[b]]'",
        "\"related\": \"[[b]]\"",
        "related: see [[b]] first",
        "related: # the closest\n  - \"[[b]]\"",
        "related:\n- \"[[b]]\"",
        "related: [\"[[b]]\"]",
        "related: [\n  \"[[b]]\", # closest\n  ]",
        "map: {up: '[[b]]'}",
        "map:\n  up: \"[[b]]\"",
        "list:\n  - up: \"[[b]]\"",
        "note: |\n  Compare\n\n  [[b]]",
        "note: >-\n  [[b]]",
        "note: a value\n  that goes on to [[b]]",
        "note: !!str \"[[b]]\"",
        "note: \"over two\n  lines: [[b]]\"",
    ] {
        assert_eq!(links(front_matter), ["[[b]]"], "{front_matter}");
    }
    assert_eq!(
        links("see: [\"[[b|Bee]]\", '[[c#one]]', \"[[gone]]\"]"),
        ["[[b|Bee]]", "[[c#one]]", "[[gone]]"]
    );
}

#[test]
fn what_only_looks_like_a_link_is_none() {
    for front_matter in [
        "related: [[b]]",
        "related:\n  - [[b]]",
        "related: [[b], [c]]",
        "# related: \"[[b]]\"",
        "related: b # not [[b]]",
        "\"[[b]]\": key",
        "map: {\"[[b]]\": key}",
        "related: [b] # \"[[b]]\"",
        "note: \"[[\n  b]]\"",
    ] {
        assert_eq!(links(front_matter), [""; 0], "{front_matter}");
    }
    // Only the block a document starts with is front matter.
    let g = graph(&[
        ("a.md", "# A\n\n```yaml\nrelated: \"[[b]]\"\n```\n"),
        ("b.md", "x"),
    ]);
    assert!(g.links.is_empty());
}

#[test]
fn links_in_the_front_matter_count_in_the_graph() {
    let g = graph(&[
        (
            "tomato.md",
            "---\nrelated: \"[[basil]]\"\nsee: [\"[[soil|Earth]]\", \"[[nowhere]]\"]\ntags: [food]\n---\n\n# Tomato\n",
        ),
        ("basil.md", "x"),
        ("soil.md", "x"),
    ]);
    assert_eq!(g.backlinks["basil.md"], ["tomato.md"]);
    assert_eq!(g.backlinks["soil.md"], ["tomato.md"]);
    assert_eq!(g.orphans, ["tomato.md"]);
    assert_eq!(g.links[1].alias.as_deref(), Some("Earth"));
    assert_eq!((g.broken.len(), g.broken[0].line), (1, 3));
    assert_eq!(g.tags["food"], ["tomato.md"]);
}

#[test]
fn a_move_rewrites_them_and_nothing_else() {
    let text = "---\r\ntitle: 'It''s'\r\nrelated: \"[[basil]]\"\r\nsee: ['[[basil#Use|the herb]]']\r\nnote: with [[basil]] # x\r\n---\r\n\r\n# Tomato\r\n";
    let files = [("tomato.md", text), ("basil.md", "# Basil\n\n## Use\n")];
    assert_eq!(
        moved(&files, "basil.md", "herbs/sweet basil's.md"),
        text.replace("\"[[basil]]\"", "\"[[sweet basil's]]\"")
            .replace("'[[basil#", "'[[sweet basil''s#")
            .replace("with [[basil]]", "with [[sweet basil's]]")
    );
}

#[test]
fn escapes_are_read_and_written() {
    let files = [
        (
            "a.md",
            "---\none: \"[[caf\\u00e9]]\"\ntwo: '[[it''s]]'\n---\n",
        ),
        ("café.md", "x"),
        ("it's.md", "x"),
    ];
    let g = graph(&files);
    assert!(g.broken.is_empty(), "{:?}", g.broken);
    // A name that is taken in the new place has to be written with its folder.
    assert_eq!(
        moved(&files, "it's.md", "that's.md"),
        files[0].1.replace("it''s", "that''s")
    );
}

#[test]
fn a_merge_and_a_split_take_them_along() {
    let files = [
        ("a.md", "---\nup: \"[[b]]\"\nin: note on [[b]]\n---\n"),
        ("b.md", "# B: \"one\"\n\ntext\n"),
        ("c.md", "# C\n"),
    ];
    let merged = planned(
        &files,
        Op::Merge {
            into: "c.md".into(),
            from: vec!["b.md".into()],
        },
    );
    let a = merged.changes.writes.iter().find(|w| w.path == "a.md");
    assert_eq!(
        a.expect("a.md is written").content,
        "---\nup: \"[[c#B: \\\"one\\\"]]\"\nin: note on [[c#b-one]]\n---\n"
    );

    let files = [
        ("a.md", "---\nup: \"[[b#Two]]\"\n---\n"),
        (
            "b.md",
            "---\nup: '[[a]]'\n---\n\n# B\n\n## One\n\nx\n\n## Two\n\ny\n",
        ),
    ];
    let split = planned(
        &files,
        Op::Split {
            path: "b.md".into(),
            level: 2,
        },
    );
    let to = |from: &str| {
        let kept = split.expected.links.iter();
        kept.filter(|l| l.from == from && l.kind == LinkKind::FrontMatter)
            .filter_map(|l| l.to.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(to("a.md"), ["b/two.md"]);
    assert_eq!(to("b/b.md"), ["a.md"]);
}
