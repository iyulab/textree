//! The same folder gives the same answers, to the byte, on every system. The expected answers are in
//! `tests/data/corpus/answers.json`; set `TEXTREE_WRITE_GOLDEN` to write them anew.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use textree::look::answer;
use textree_folder::FolderStore;

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/corpus")
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &to);
        } else {
            fs::write(&to, fs::read(entry.path()).unwrap()).unwrap();
        }
    }
}

/// Every page of a document, in order.
fn pages(store: &FolderStore, path: &str, max_tokens: usize) -> Vec<Value> {
    let mut pages = Vec::new();
    let mut next = Value::Null;
    loop {
        let args = json!({"path": path, "max_tokens": max_tokens, "next": next});
        let page = answer(store, "read", &args).unwrap();
        next = page.get("next").cloned().unwrap_or(Value::Null);
        pages.push(page);
        if next.is_null() {
            return pages;
        }
    }
}

#[test]
fn answers_are_the_same_on_every_system() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("textree-same-answers-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    copy(&corpus().join("tree"), &root);
    // Hangul in decomposed form, in the name as well; CRLF line ends; one very long line.
    let hangul = "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}";
    let texts = [
        (
            format!("odd/{hangul}.md"),
            format!("# {hangul}\n\n") + &format!("{hangul} 물주기 기록.\n\n").repeat(120),
        ),
        (
            "odd/crlf.md".to_string(),
            "# Lines\r\n\r\n## One\r\n\r\n".to_string() + &"Water the beds.\r\n".repeat(150),
        ),
        (
            "odd/long.md".to_string(),
            "# Long\n\n".to_string() + &"beds and tomatoes, ".repeat(400),
        ),
    ];
    for (path, text) in &texts {
        let full = root.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, text).unwrap();
    }

    let store = FolderStore::open(&root).unwrap();
    let mut answers = Vec::new();
    for (op, args) in [
        (
            "find",
            json!({"query": "watering tomato beds", "max_tokens": 3000}),
        ),
        ("find", json!({"query": "물주기", "max_tokens": 3000})),
        (
            "related",
            json!({"path": "projects/garden/watering.md", "max_tokens": 3000}),
        ),
        (
            "read",
            json!({"path": "projects/garden/watering.md", "line": 5, "max_tokens": 3000}),
        ),
        ("tree", json!({"max_tokens": 3000})),
        (
            "prepare",
            json!({"text": "Water the beds in the morning.", "max_tokens": 4000}),
        ),
        ("review", json!({"max_tokens": 3000})),
    ] {
        answers.push(json!({"op": op, "args": args, "answer": answer(&store, op, &args).unwrap()}));
    }
    for (path, text) in &texts {
        let read = pages(&store, path, 300);
        assert!(read.len() > 3, "{path}: {} pages", read.len());
        let whole: String = read.iter().map(|p| p["text"].as_str().unwrap()).collect();
        assert_eq!(&whole, text);
        // The first pages stand for all: how they are cut is in `next`.
        answers.push(json!({"op": "pages", "path": path, "count": read.len(), "first": read[..2]}));
    }
    let _ = fs::remove_dir_all(&root);

    let golden = corpus().join("answers.json");
    let actual = serde_json::to_string_pretty(&answers).unwrap() + "\n";
    if std::env::var_os("TEXTREE_WRITE_GOLDEN").is_some() {
        fs::write(&golden, &actual).unwrap();
    }
    let expected = fs::read_to_string(&golden).unwrap();
    assert!(
        actual == expected,
        "the answers are not those of {}:\n{actual}",
        golden.display()
    );
}
