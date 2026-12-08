//! A plan committed node by node, as a store of one's own would, leaves exactly what the same plan
//! leaves in a folder.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use textree::{Op, Policy, ReadVersion, Snapshot, StoreChanges, StoredHierarchy, StoredText};
use textree_folder::edit::{commit_planned, plan_changes};
use textree_folder::FolderStore;

type Files = BTreeMap<String, Vec<u8>>;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn with(files: &Files) -> Self {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("stored-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for (path, bytes) in files {
            let full = dir.join(path);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, bytes).unwrap();
        }
        Scratch(dir)
    }

    fn files(&self) -> Files {
        fn walk(root: &Path, dir: &Path, out: &mut Files) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let rel = path.strip_prefix(root).unwrap().to_str().unwrap();
                    out.insert(rel.replace('\\', "/"), fs::read(&path).unwrap());
                }
            }
        }
        let mut out = Files::new();
        walk(&self.0, &self.0, &mut out);
        out
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn hierarchy(files: &Files) -> StoredHierarchy {
    let (docs, assets): (Vec<_>, Vec<_>) = files
        .iter()
        .partition(|(path, _)| textree::is_document_path(path));
    StoredHierarchy::new(
        docs.into_iter()
            .enumerate()
            .map(|(i, (path, bytes))| StoredText {
                path: path.clone(),
                version: format!("row {i}"),
                text: String::from_utf8(bytes.clone()).ok(),
            })
            .collect(),
        assets
            .into_iter()
            .map(|(path, _)| ReadVersion {
                path: path.clone(),
                version: "blob 1".into(),
            })
            .collect(),
    )
    .unwrap()
}

/// What a store does with the changes: renames all at once, then texts, then deletes.
fn commit(files: &Files, changes: &StoreChanges) -> Files {
    let mut after = Files::new();
    for (path, bytes) in files {
        if changes.deletes.contains(path) {
            continue;
        }
        let to = changes
            .renames
            .iter()
            .find(|r| r.from == *path)
            .map_or(path, |r| &r.to);
        assert!(
            after.insert(to.clone(), bytes.clone()).is_none(),
            "{to} twice"
        );
    }
    for put in &changes.puts {
        after.insert(put.path.clone(), put.content.clone().into_bytes());
    }
    after
}

fn corpus() -> Files {
    [
        ("index.md", &b"# Index\n\n[Trip](work/trip.md#day-2), [[plan]], ![map](work/img/map.png), [w](work/work.md)\n"[..]),
        ("plan.md", "\u{feff}# Plan\r\n\r\nThe [[trip]] and [pic](work/img/map.png).\r\n".as_bytes()),
        ("work/work.md", b"# Work\n\n- [[trip]]\n- [plan](../plan.md)\n"),
        ("work/trip.md", b"# Trip\n\nIntro [[index]].\n\n## Day 1\n\nA ![m](img/map.png)\n\n## Day 2\n\nB [one](#day-1)\n"),
        ("work/img/map.png", &[0x89, 0x50, 0x00, 0xFF]),
        ("work/img/spare.png", &[1, 2]),
        ("work/deep/er/note.md", "# 메모\n\n[[plan]] 그리고 [여행](../../trip.md)\n".as_bytes()),
        ("lonely/alone.md", b"# Alone\n"),
    ]
    .into_iter()
    .map(|(p, b)| (p.to_string(), b.to_vec()))
    .collect()
}

fn mv(from: &str, to: &str) -> Vec<Op> {
    vec![Op::Move {
        from: from.into(),
        to: to.into(),
    }]
}

fn both(files: &Files, ops: &[Op], policy: &Policy) -> StoreChanges {
    let scratch = Scratch::with(files);
    let folder = FolderStore::open(&scratch.0).unwrap();
    let planned = plan_changes(&folder, ops, policy)
        .unwrap_or_else(|f| panic!("folder {ops:?}: {}", f.text()));
    commit_planned(&folder, &planned).unwrap_or_else(|f| panic!("{ops:?}: {}", f.text()));

    let stored = hierarchy(files);
    let planned = textree::request::plan(&Snapshot::read(&stored), ops, policy)
        .unwrap_or_else(|f| panic!("stored {ops:?}: {}", f.text()));
    let changes = stored.changes(&planned).unwrap();
    assert_eq!(commit(files, &changes), scratch.files(), "{ops:?}");
    changes
}

#[test]
fn every_kind_of_change_leaves_what_a_folder_has() {
    let files = corpus();
    let allow = Policy {
        break_links: true,
        ..Policy::default()
    };
    let text = |s: &str| s.to_string();
    let cases: Vec<Vec<Op>> = vec![
        mv("plan.md", "work/deep/the plan.md"),
        mv("plan.md", "Plan.md"),
        mv("work/img/map.png", "pics/map.png"),
        // A folder: everything in it goes along, and its own document takes the new name.
        mv("work", "projects/job"),
        mv("work", "Work"),
        mv("work/deep/er", "er"),
        mv("lonely/alone.md", "alone.md"),
        vec![Op::Delete {
            path: text("work/img/spare.png"),
        }],
        vec![Op::Delete {
            path: text("work/img"),
        }],
        vec![Op::Delete { path: text("work") }],
        vec![Op::Split {
            path: text("work/trip.md"),
            level: 2,
        }],
        vec![Op::Merge {
            into: text("index.md"),
            from: vec![text("lonely/alone.md"), text("work/deep/er/note.md")],
        }],
        vec![
            Op::Add {
                path: text("new/one.md"),
                content: text("# One\n\n[[two]]\n"),
            },
            Op::Append {
                path: text("plan.md"),
                content: text("See [[one]]."),
            },
            Op::EditSection {
                path: text("work/trip.md"),
                heading: text("Day 1"),
                content: text("Changed.\n"),
            },
            Op::Replace {
                path: text("lonely/alone.md"),
                content: text("# Not alone\n\n[[one]]\n"),
            },
        ],
    ];
    for ops in &cases {
        both(&files, ops, &allow);
    }
}

#[test]
fn a_moved_folder_is_renames_of_its_nodes_and_not_deletes_and_new_documents() {
    let changes = both(&corpus(), &mv("work", "job"), &Policy::default());
    let renames: Vec<(&str, &str)> = changes
        .renames
        .iter()
        .map(|r| (r.from.as_str(), r.to.as_str()))
        .collect();
    assert_eq!(
        renames,
        [
            ("work/deep/er/note.md", "job/deep/er/note.md"),
            ("work/img/map.png", "job/img/map.png"),
            ("work/img/spare.png", "job/img/spare.png"),
            ("work/trip.md", "job/trip.md"),
            ("work/work.md", "job/job.md"),
        ]
    );
    assert!(changes.deletes.is_empty());
    // Documents whose links were rewritten are written where they are after the renames.
    assert!(changes.puts.iter().all(|p| !p.path.starts_with("work/")));
}

#[test]
fn everything_there_is_expected_and_an_asset_by_version_only_when_it_is_touched() {
    let files = corpus();
    let changes = both(
        &files,
        &mv("work/img/map.png", "map.png"),
        &Policy::default(),
    );
    let paths: Vec<&str> = changes.expected.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, files.keys().map(String::as_str).collect::<Vec<_>>());
    let version = |path: &str| {
        let e = changes.expected.iter().find(|e| e.path == path).unwrap();
        e.version.clone()
    };
    // The store's own versions, not ones worked out from the bytes.
    assert_eq!(version("index.md").as_deref(), Some("row 0"));
    assert_eq!(version("work/img/map.png").as_deref(), Some("blob 1"));
    assert_eq!(version("work/img/spare.png"), None);
}

#[test]
fn a_document_that_is_not_utf8_is_refused_in_the_words_a_folder_uses() {
    let mut files = corpus();
    files.insert("old/latin.md".into(), b"caf\xe9\n".to_vec());
    let ops = mv("plan.md", "plans/plan.md");
    let scratch = Scratch::with(&files);
    let folder = plan_changes(
        &FolderStore::open(&scratch.0).unwrap(),
        &ops,
        &Policy::default(),
    );
    let stored = textree::request::plan(
        &Snapshot::read(&hierarchy(&files)),
        &ops,
        &Policy::default(),
    );
    let said = stored.unwrap_err();
    assert!(said.text().contains("old/latin.md: cannot read"));
    assert_eq!(said, folder.unwrap_err());
}

#[test]
fn what_a_folder_could_not_hold_is_said() {
    let doc = |path: &str| StoredText {
        path: path.into(),
        version: "1".into(),
        text: Some(String::new()),
    };
    let asset = |path: &str| ReadVersion {
        path: path.into(),
        version: "1".into(),
    };
    for (docs, assets, why) in [
        (vec![doc("../a.md")], vec![], "\"../a.md\""),
        (vec![doc("/a.md")], vec![], "\"/a.md\""),
        (vec![doc(".hid/a.md")], vec![], "hidden"),
        (vec![doc("a.md"), doc("a.md")], vec![], "twice"),
        (vec![doc("a.txt")], vec![], "has to end in .md"),
        (vec![], vec![asset("a.md")], "not an asset"),
        (vec![doc("x/a.md")], vec![asset("x")], "is not a folder"),
    ] {
        let said = StoredHierarchy::new(docs, assets).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
}
