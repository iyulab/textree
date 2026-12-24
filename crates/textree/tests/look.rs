//! Looking things up: what is found, what fits, and what is said about the rest.

use textree::look::{
    broken, find, prepare, read, related, review, shown, size, tree, BrokenRequest, LookError,
    PageRequest, Query, RelatedRequest, ReviewRequest, Standing, TreeNode, TreeRequest, MIN_TOKENS,
};
use textree::{MemoryStore, NodeKind, Op, Policy, Snapshot};
use unicode_normalization::UnicodeNormalization;

fn garden() -> Snapshot {
    Snapshot::read(
        &MemoryStore::new()
            .with_file("garden/garden.md", "# Garden\n\nHow the garden is kept.\n\n- [[watering]]\n")
            .with_file(
                "garden/watering.md",
                "# Watering\n\n#care/summer\n\n## Schedule\n\nWater the beds every second morning.\n\n## Tools\n\nThe hose hangs by the shed. See [[soil#Testing]].\n",
            )
            .with_file(
                "garden/soil.md",
                "# Soil\n\n#care\n\n## Testing\n\nTest the soil in March.\n\n## Compost\n\nTurn the compost monthly.\n",
            )
            .with_file("kitchen/soup.md", "# Lentil soup\n\nRinse the lentils. Watering down is fine.\n")
            .with_file("log.md", "# Log\n\nToday lentil soup for lunch, and `soil` in code.\n"),
    )
}

fn query(text: &str) -> Query {
    Query {
        text: text.to_string(),
        max_tokens: 2000,
        ..Query::default()
    }
}

fn page(path: &str, max_tokens: usize) -> PageRequest {
    PageRequest {
        path: path.to_string(),
        max_tokens,
        ..PageRequest::default()
    }
}

fn json_tokens<T: serde::Serialize>(value: &T) -> usize {
    size::tokens(&serde_json::to_string(value).unwrap())
}

/// Many documents of different shapes: wide folders, deep folders, long sections, Hangul.
fn large() -> Snapshot {
    let mut store = MemoryStore::new();
    for folder in 0..12 {
        for doc in 0..30 {
            let mut text =
                format!("# Note {folder}-{doc} \"quoted\"\n\n#area{folder} 물주기 기록\n\n");
            for section in 0..(doc % 7) {
                text.push_str(&format!(
                    "## Part {section}\n\nThe pump\tin bed {doc} was checked. 펌프를 점검했다. See [[note-{folder}-{}]].\n\n",
                    (doc + 1) % 30
                ));
                text.push_str(&"More about the pump \\ and the beds.\n".repeat(doc));
                text.push('\n');
            }
            store = store.with_file(
                &format!("area-{folder}/sub-{}/note-{folder}-{doc}.md", doc % 4),
                text,
            );
        }
    }
    Snapshot::read(&store)
}

#[test]
fn finds_sections_with_the_way_to_them() {
    let found = find(&garden(), &query("when to water the beds")).unwrap();
    let best = &found.hits[0];
    assert_eq!(best.path, "garden/watering.md");
    assert_eq!(best.section, ["Watering", "Schedule"]);
    assert_eq!(best.line, 5);
    assert_eq!(best.excerpt, "Water the beds every second morning.");
}

#[test]
fn a_section_is_found_by_the_headings_above_it() {
    let found = find(&garden(), &query("soil compost")).unwrap();
    assert_eq!(found.hits[0].section, ["Soil", "Compost"]);
}

#[test]
fn finding_can_be_kept_to_a_folder_and_a_tag_with_the_tags_under_it() {
    let s = garden();
    let mut q = query("watering lentils");
    q.path = Some("kitchen/".to_string());
    let found = find(&s, &q).unwrap();
    assert!(found.hits.iter().all(|h| h.path == "kitchen/soup.md"));
    let mut q = query("the");
    q.tag = Some("#Care".to_string());
    let mut paths: Vec<_> = find(&s, &q)
        .unwrap()
        .hits
        .into_iter()
        .map(|h| h.path)
        .collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths, ["garden/soil.md", "garden/watering.md"]);
    let mut q = query("the");
    q.tag = Some("care/summer".to_string());
    assert!(find(&s, &q)
        .unwrap()
        .hits
        .iter()
        .all(|h| h.path == "garden/watering.md"));
}

#[test]
fn hangul_is_found_whatever_is_joined_to_it_and_however_it_is_composed() {
    let text = "# 텃밭\n\n## 물주기\n\n아침마다 물을 준다.\n\n## 흙\n\n봄에 퇴비를 섞는다.\n";
    for stored in [text.to_string(), text.nfd().collect()] {
        let s = Snapshot::read(&MemoryStore::new().with_file("a.md", stored));
        for asked in ["퇴비는 언제", "흙"] {
            for asked in [asked.to_string(), asked.nfd().collect::<String>()] {
                let hit = find(&s, &query(&asked)).unwrap().hits.remove(0);
                assert_eq!(hit.line, 7, "{asked}");
            }
        }
        assert_eq!(find(&s, &query("물")).unwrap().hits[0].line, 3);
    }
}

#[test]
fn hits_page_without_gaps_or_repeats() {
    let s = large();
    let mut q = query("pump");
    q.max_tokens = 12_000;
    let mut seen = Vec::new();
    assert!(find(&s, &q).unwrap().next.is_some());
    loop {
        let found = find(&s, &q).unwrap();
        assert!(json_tokens(&found) <= q.max_tokens);
        seen.extend(found.hits.iter().map(|h| (h.path.clone(), h.line)));
        match found.next {
            Some(next) => q.skip = next,
            None => {
                assert_eq!(seen.len(), found.total);
                break;
            }
        }
    }
    let count = seen.len();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), count);
}

#[test]
fn a_question_without_words_is_an_error() {
    assert!(matches!(
        find(&garden(), &query("?! …")),
        Err(LookError::Usage(_))
    ));
}

#[test]
fn every_answer_fits_its_room() {
    let s = large();
    for max_tokens in [MIN_TOKENS, 333, 1000, 4000] {
        let path = "area-3/sub-1/note-3-13.md";
        let found = find(
            &s,
            &Query {
                max_tokens,
                ..query("펌프 pump bed")
            },
        );
        if let Ok(found) = found {
            assert!(json_tokens(&found) <= max_tokens);
        }
        let p = read(&s, &page(path, max_tokens)).unwrap();
        assert!(
            json_tokens(&p) <= max_tokens,
            "{max_tokens}: {}",
            json_tokens(&p)
        );
        let r = related(
            &s,
            &RelatedRequest {
                path: path.into(),
                max_tokens,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(json_tokens(&r) <= max_tokens);
        let t = tree(
            &s,
            &TreeRequest {
                max_tokens: Some(max_tokens),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(json_tokens(&t) <= max_tokens);
        let text = "The pump in bed 4 was checked.\n\nMore about the pump.\n\n새 글이다.";
        let m = prepare(&s, text, max_tokens).unwrap();
        assert!(json_tokens(&m) <= max_tokens);
        let w = review(&s, &measured(max_tokens)).unwrap();
        assert!(json_tokens(&w) <= max_tokens);
    }
    let small = Query {
        max_tokens: MIN_TOKENS - 1,
        ..query("pump")
    };
    assert!(matches!(find(&s, &small), Err(LookError::Usage(_))));
}

#[test]
fn a_short_document_is_one_page() {
    let p = read(&garden(), &page("garden/soil.md", 2000)).unwrap();
    assert!(p.text.starts_with("# Soil\n") && p.text.ends_with("monthly.\n"));
    assert_eq!(p.tags, ["care"]);
    assert!(p.next.is_none() && p.left.is_none() && p.outline.is_empty());
}

#[test]
fn the_pages_of_a_document_are_its_text() {
    let long_line = format!(
        "# One line\n\n{}",
        "가나다라마바사 ".repeat(10).replace(' ', "").repeat(60)
    );
    let decomposed: String = long_line.nfd().collect();
    let windows = "# A\r\n\r\nline one \"x\"\r\nline two\r\n\r\n## B\r\n\r\ntext\r\n".repeat(80);
    for text in [long_line, decomposed, windows, "\t\\\"\u{1}".repeat(900)] {
        let s = Snapshot::read(&MemoryStore::new().with_file("a.md", &text));
        let mut request = page("a.md", 300);
        let mut whole = String::new();
        let mut pages = 0;
        loop {
            let p = read(&s, &request).unwrap();
            assert!(json_tokens(&p) <= 300);
            assert_eq!(p.line, whole.matches('\n').count() + 1);
            whole.push_str(&p.text);
            pages += 1;
            // A page never ends inside a decomposed syllable.
            assert_eq!(p.text.nfc().nfd().count(), p.text.nfd().count());
            match p.next {
                Some(next) => request.next = Some(next),
                None => break,
            }
        }
        assert!(pages > 2);
        assert_eq!(whole, text);
    }
}

#[test]
fn a_long_document_starts_with_its_outline_and_what_is_left() {
    let mut text = "# Book\n\n".to_string();
    for i in 1..=9 {
        text.push_str(&format!(
            "## Chapter {i}\n\n{}\n",
            "Some words here.\n".repeat(40)
        ));
    }
    let s = Snapshot::read(&MemoryStore::new().with_file("book.md", &text));
    let p = read(&s, &page("book.md", 1000)).unwrap();
    assert_eq!(p.outline[3].heading, "Chapter 3");
    assert_eq!(p.outline.len() + p.outline_left.unwrap_or(0), 10);
    assert!(p.left.unwrap() > 1000);
    // A heading of the outline can be read by its line or its name.
    let by_line = read(
        &s,
        &PageRequest {
            line: Some(p.outline[3].line),
            ..page("book.md", 1000)
        },
    )
    .unwrap();
    let by_name = read(
        &s,
        &PageRequest {
            section: Some("chapter 3".into()),
            ..page("book.md", 1000)
        },
    )
    .unwrap();
    assert_eq!(by_line, by_name);
    assert_eq!(by_line.section, ["Book", "Chapter 3"]);
    assert!(by_line.text.starts_with("## Chapter 3\n"));
    assert!(!by_line.text.contains("Chapter 4"));
}

#[test]
fn a_page_after_the_document_changed_is_stale() {
    let text = "words and more words\n\n".repeat(200);
    let before = Snapshot::read(&MemoryStore::new().with_file("a.md", &text));
    let next = read(&before, &page("a.md", 300)).unwrap().next;
    let after = Snapshot::read(&MemoryStore::new().with_file("a.md", format!("New. {text}")));
    let request = PageRequest {
        next: next.clone(),
        ..page("a.md", 300)
    };
    assert_eq!(read(&after, &request), Err(LookError::Stale("a.md".into())));
    for wrong in ["", "x", "5-2-abc", "1-99999999-0"] {
        let request = PageRequest {
            next: Some(wrong.into()),
            ..page("a.md", 300)
        };
        assert!(read(&before, &request).is_err());
    }
}

#[test]
fn a_heading_used_twice_is_read_by_line() {
    let s = Snapshot::read(
        &MemoryStore::new().with_file("a.md", "# A\n\n## Notes\n\none\n\n## Notes\n\ntwo\n"),
    );
    let twice = PageRequest {
        section: Some("Notes".into()),
        ..page("a.md", 500)
    };
    assert_eq!(
        read(&s, &twice),
        Err(LookError::Usage("a.md has more than one heading \"Notes\" (lines 3, 7); name one that is unique, or give its line".into()))
    );
    let second = PageRequest {
        line: Some(7),
        ..page("a.md", 500)
    };
    assert_eq!(read(&s, &second).unwrap().text, "## Notes\n\ntwo\n");
}

#[test]
fn related_documents_come_with_why() {
    let s = garden();
    let ask = |path: &str, section: Option<&str>| {
        let request = RelatedRequest {
            path: path.into(),
            section: section.map(String::from),
            max_tokens: 2000,
            ..Default::default()
        };
        related(&s, &request).unwrap().related
    };
    let hows = |items: &[textree::look::RelatedItem], path: &str| -> Vec<&'static str> {
        items
            .iter()
            .find(|i| i.path == path)
            .map(|i| i.why.iter().map(|r| r.how).collect())
            .unwrap_or_default()
    };
    let soil = ask("garden/soil.md", None);
    assert_eq!(soil[0].path, "garden/watering.md");
    assert_eq!(soil[0].why[0].how, "linked_from");
    assert_eq!(soil[0].why[0].line, Some(11));
    assert_eq!(
        soil[0].why[0].text.as_deref(),
        Some("The hose hangs by the shed. See [[soil#Testing]].")
    );
    // A name in code is not a mention; a title in running text is.
    assert!(hows(&soil, "log.md").is_empty());
    assert_eq!(
        hows(&ask("kitchen/soup.md", None), "log.md"),
        ["mentioned_in"]
    );
    assert_eq!(hows(&ask("log.md", None), "kitchen/soup.md"), ["mentions"]);
    // A link that names a section belongs to that section.
    assert_eq!(
        hows(
            &ask("garden/soil.md", Some("Testing")),
            "garden/watering.md"
        ),
        ["linked_from"]
    );
    assert!(hows(
        &ask("garden/soil.md", Some("Compost")),
        "garden/watering.md"
    )
    .is_empty());
}

#[test]
fn a_hangul_name_is_a_mention_with_a_particle_but_not_inside_another_word() {
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file("회의.md", "# 회의\n")
            .with_file("a.md", "# A\n\n오늘 회의에서 정했다.\n")
            .with_file("b.md", "# B\n\n회의록을 썼다.\n"),
    );
    let request = RelatedRequest {
        path: "회의.md".into(),
        max_tokens: 1000,
        ..Default::default()
    };
    let r = related(&s, &request).unwrap().related;
    let mentioned: Vec<_> = r
        .iter()
        .filter(|i| i.why.iter().any(|w| w.how == "mentioned_in"))
        .map(|i| i.path.as_str())
        .collect();
    assert_eq!(mentioned, ["a.md"]);
}

#[test]
fn a_tree_folds_what_does_not_fit_and_counts_it() {
    fn documents(n: &TreeNode) -> usize {
        usize::from(n.kind == NodeKind::Document)
            + n.folded.unwrap_or(0)
            + n.children.iter().flatten().map(documents).sum::<usize>()
    }
    let s = large();
    let ask = |r: TreeRequest| tree(&s, &r).unwrap();
    let whole = ask(TreeRequest::default());
    assert_eq!(documents(&whole), 360);
    for max_tokens in [600, 2000, 9000] {
        let t = ask(TreeRequest {
            max_tokens: Some(max_tokens),
            ..Default::default()
        });
        assert_eq!(documents(&t), 360, "{max_tokens}");
        assert!(json_tokens(&t) <= max_tokens);
    }
    let shallow = ask(TreeRequest {
        depth: Some(1),
        ..Default::default()
    });
    assert!(shallow
        .children
        .unwrap()
        .iter()
        .all(|c| c.folded == Some(30)));
}

#[test]
fn a_wide_folder_is_shown_in_parts() {
    let mut store = MemoryStore::new();
    for i in 0..300 {
        store = store.with_file(&format!("n{i:03}.md"), "x");
    }
    let s = Snapshot::read(&store);
    let mut request = TreeRequest {
        max_tokens: Some(1000),
        ..Default::default()
    };
    let mut seen = 0;
    loop {
        let t = tree(&s, &request).unwrap();
        seen += t.children.unwrap().len();
        match t.next {
            Some(next) => {
                assert_eq!(next, seen);
                assert_eq!(t.left, Some(300 - seen));
                request.skip = next;
            }
            None => break,
        }
    }
    assert_eq!(seen, 300);
}

#[test]
fn a_paragraph_that_is_there_is_reported_with_its_place() {
    let m = prepare(
        &garden(),
        "# Anything\n\nWater the beds\nevery  second morning.\n\nPaint the fence green.\n",
        2000,
    )
    .unwrap();
    assert_eq!(m.paragraphs, 2);
    assert_eq!(m.new, [2]);
    assert_eq!(m.known.len(), 1);
    assert_eq!(m.known[0].standing, Standing::Present);
    assert_eq!(m.known[0].at.path, "garden/watering.md");
    assert_eq!(m.known[0].at.line, 7);
    assert_eq!(m.known[0].at.section, ["Watering", "Schedule"]);
}

#[test]
fn a_paragraph_that_differs_in_one_word_is_never_called_present() {
    for (there, new, only_new, only_there) in [
        (
            "The meeting is at 3 on Friday.",
            "The meeting is at 4 on Friday.",
            "4",
            "3",
        ),
        ("금요일 회의 3시", "금요일 회의 4시", "4시", "3시"),
        (
            "Do use the red valve.",
            "Do not use the red valve.",
            "not",
            "",
        ),
        (
            "Ann paid Ben in May.",
            "Ben paid Ann in May.",
            "Ben paid",
            "Ben",
        ),
    ] {
        let s = Snapshot::read(&MemoryStore::new().with_file("a.md", format!("# A\n\n{there}\n")));
        let m = prepare(&s, new, 1000).unwrap();
        assert_eq!(m.known[0].standing, Standing::Similar, "{new}");
        let d = m.known[0].similar.as_ref().unwrap();
        assert!(d.only_new.join(" ").contains(only_new), "{d:?}");
        assert!(d.only_there.join(" ").contains(only_there), "{d:?}");
        assert!(m.new.is_empty());
    }
}

#[test]
fn prepare_offers_places_links_and_tags_already_in_use() {
    let m = prepare(
        &garden(),
        "After the lentil soup we turned the compost for care of the beds.",
        3000,
    )
    .unwrap();
    let order: Vec<&str> = m.sections.iter().map(|h| h.path.as_str()).collect();
    // Both things the text is about: the soup (named in two documents), then the compost.
    assert_eq!(order[..3], ["log.md", "kitchen/soup.md", "garden/soil.md"]);
    assert_eq!(m.sections[2].section, ["Soil", "Compost"]);
    assert_eq!(m.folders[0].folder, "garden");
    assert_eq!(m.folders[0].about, "How the garden is kept.");
    assert!(m.links.iter().any(|l| l.path == "kitchen/soup.md"));
    assert_eq!(m.tags[0], "care");
}

#[test]
fn the_order_of_listing_changes_nothing() {
    struct Reversed(MemoryStore);
    impl textree::ReadPort for Reversed {
        fn list(&self) -> textree::Listing {
            let mut l = self.0.list();
            l.nodes.reverse();
            l
        }
        fn read(&self, path: &str) -> Result<Vec<u8>, String> {
            self.0.read(path)
        }
    }
    let mut store = MemoryStore::new();
    for i in 0..40 {
        store = store.with_file(
            &format!("f{}/n{i}.md", i % 5),
            format!("# N{i}\n\n#t same words in all\n"),
        );
    }
    let a = Snapshot::read(&store);
    let b = Snapshot::read(&Reversed(store));
    let q = query("same words");
    assert_eq!(find(&a, &q), find(&b, &q));
    let t = TreeRequest {
        max_tokens: Some(500),
        ..Default::default()
    };
    assert_eq!(tree(&a, &t), tree(&b, &t));
    let r = RelatedRequest {
        path: "f1/n1.md".into(),
        max_tokens: 800,
        ..Default::default()
    };
    assert_eq!(related(&a, &r), related(&b, &r));
    assert_eq!(
        prepare(&a, "same words in all of them", 900),
        prepare(&b, "same words in all of them", 900)
    );
}

#[test]
fn broken_links_come_in_parts_with_what_cannot_be_read() {
    let mut store = MemoryStore::new().with_file("bad.md", [0xFFu8, 0xFE, 0x00]);
    for i in 0..60 {
        store = store.with_file(&format!("a/n{i:02}.md"), "[[gone]] and [x](no.md)\n");
    }
    let s = Snapshot::read(&store.with_file("b/c.md", "[[lost]]"));
    let mut request = BrokenRequest {
        max_tokens: 500,
        ..Default::default()
    };
    let first = broken(&s, &request).unwrap();
    assert_eq!(first.total, 121);
    assert_eq!(first.unreadable[0].path, "bad.md");
    let mut seen = 0;
    loop {
        let part = broken(&s, &request).unwrap();
        assert!(json_tokens(&part) <= 500);
        seen += part.broken.len();
        match part.next {
            Some(next) => request.skip = next,
            None => break,
        }
    }
    assert_eq!(seen, 121);
    let one = BrokenRequest {
        path: Some("b".into()),
        max_tokens: 500,
        ..Default::default()
    };
    assert_eq!(broken(&s, &one).unwrap().broken[0].link, "[[lost]]");
}

fn measured(max_tokens: usize) -> ReviewRequest {
    ReviewRequest {
        max_tokens,
        ..Default::default()
    }
}

#[test]
fn a_review_gives_each_measure_largest_first() {
    let s = garden();
    let r = review(&s, &measured(2000)).unwrap();
    let wide: Vec<(&str, usize)> = r
        .wide
        .as_ref()
        .unwrap()
        .iter()
        .map(|w| (w.path.as_str(), w.children))
        .collect();
    // The folder's own document is the folder itself, not one of its children.
    assert_eq!(wide, [("", 3), ("garden", 2), ("kitchen", 1)]);
    let deep = r.deep.unwrap();
    assert_eq!((deep[0].path.as_str(), deep[0].depth), ("garden", 2));
    assert_eq!(deep[0].documents, 3);
    assert_eq!((deep[2].path.as_str(), deep[2].depth), ("", 1));
    let long = r.long.unwrap();
    assert_eq!(long[0].path, "garden/watering.md");
    assert_eq!(long[0].sections, 3);
    assert_eq!(long.len(), 5);
    assert_eq!(r.repeated.unwrap(), []);
    assert_eq!(r.left, None);
}

#[test]
fn only_what_is_above_a_given_value_is_listed() {
    let s = garden();
    let r = review(
        &s,
        &ReviewRequest {
            over_children: Some(2),
            over_depth: Some(2),
            over_chars: Some(1_000_000),
            ..measured(2000)
        },
    )
    .unwrap();
    assert_eq!(r.wide.unwrap().len(), 1);
    assert_eq!(r.deep.unwrap(), []);
    assert_eq!(r.long.unwrap(), []);
    let r = review(
        &s,
        &ReviewRequest {
            path: Some("kitchen".into()),
            ..measured(2000)
        },
    )
    .unwrap();
    assert_eq!(r.wide.unwrap()[0].path, "kitchen");
    assert_eq!(r.long.unwrap().len(), 1);
}

#[test]
fn repeated_text_is_grouped_by_the_documents_that_have_it() {
    let pump = "Oil the pump\nin spring."; // 23 characters
    let winter = "The valve sticks in winter."; // 27 characters
    let mut store = MemoryStore::new()
        // The same front matter and the same heading are not the same text.
        .with_file("a.md", format!("---\ntags: [x]\n---\n# Notes\n\n{pump}\n\n{winter}\n"))
        .with_file(
            "b.md",
            format!("\u{feff}---\ntags: [x]\n---\n# Notes\n\nOnly here.\n\nOil  the pump in spring.\n\n{winter}\n\n{winter}\n"),
        )
        .with_file("sub/c.md", "# C\n\nOnly there.\n");
    let r = review(&Snapshot::read(&store), &measured(2000)).unwrap();
    let repeated = r.repeated.unwrap();
    assert_eq!(repeated.len(), 1);
    assert_eq!(repeated[0].documents, ["a.md", "b.md"]);
    assert_eq!((repeated[0].paragraphs, repeated[0].chars), (2, 50));
    assert_eq!((repeated[0].line, repeated[0].more), (6, None));

    // A text in very many documents is one entry that names some of them.
    for i in 0..60 {
        store = store.with_file(&format!("sub/n{i:02}.md"), "Kept by the garden group.\n");
    }
    let s = Snapshot::read(&store);
    let r = review(
        &s,
        &ReviewRequest {
            path: Some("sub".into()),
            ..measured(2000)
        },
    )
    .unwrap();
    let repeated = r.repeated.unwrap();
    assert_eq!(repeated.len(), 1);
    assert_eq!(
        (repeated[0].documents.len(), repeated[0].more),
        (5, Some(55))
    );
    assert_eq!(repeated[0].chars, 25 * 59);
    let above = ReviewRequest {
        over_repeated: Some(50),
        ..measured(2000)
    };
    assert_eq!(review(&s, &above).unwrap().repeated.unwrap().len(), 1);
}

#[test]
fn a_measure_can_be_read_to_its_end() {
    let s = large();
    let first = review(&s, &measured(1000)).unwrap();
    let shown = first.long.unwrap();
    assert!(!shown.is_empty());
    let left = first.left.unwrap().long;
    assert_eq!(shown.len() + left, 360);
    let mut request = ReviewRequest {
        measure: Some("long".into()),
        ..measured(1000)
    };
    let mut all = Vec::new();
    loop {
        let part = review(&s, &request).unwrap();
        assert!(json_tokens(&part) <= 1000);
        assert_eq!(part.wide, None);
        all.extend(part.long.unwrap());
        request.skip = all.len();
        if part.left.is_none() {
            break;
        }
    }
    assert_eq!(all.len(), 360);
    assert_eq!(all[..shown.len()], shown[..]);
    assert!(all.windows(2).all(|w| w[0].chars >= w[1].chars));

    for wrong in [
        ReviewRequest {
            skip: 1,
            ..measured(1000)
        },
        ReviewRequest {
            measure: Some("loose".into()),
            ..measured(1000)
        },
    ] {
        assert!(matches!(review(&s, &wrong), Err(LookError::Usage(_))));
    }
}

#[test]
fn a_review_says_how_many_documents_it_could_not_read() {
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file("bad.md", [0xFFu8, 0xFE, 0x00])
            .with_file("a.md", "# A\n"),
    );
    let r = review(&s, &measured(500)).unwrap();
    assert_eq!((r.unreadable, r.long.unwrap().len()), (1, 1));
    assert_eq!(r.wide.unwrap()[0].children, 2);
}

#[test]
fn a_plan_that_does_not_fit_is_shown_by_what_it_does() {
    let mut store = MemoryStore::new().with_file("old/hub.md", "# Hub\n");
    for i in 0..200 {
        store = store.with_file(
            &format!("notes/n{i:03}.md"),
            format!("# N{i}\n\nSee [hub](../old/hub.md).\n"),
        );
    }
    let s = Snapshot::read(&store);
    let plan = |op: Op| {
        textree::request::plan(&s, &[op], &Policy::default())
            .unwrap()
            .changes
    };
    let moved = plan(Op::Move {
        from: "old/hub.md".into(),
        to: "new/centre.md".into(),
    });
    let whole = serde_json::to_value(&moved).unwrap();
    assert_eq!(shown(&moved, 1_000_000).unwrap(), whole);

    for room in [MIN_TOKENS, 1000, 3000] {
        let short = shown(&moved, room).unwrap();
        assert!(
            json_tokens(&short) <= room,
            "{room}: {}",
            json_tokens(&short)
        );
        assert_eq!(short["moves"], whole["moves"]);
        // Every list says how much of it is missing, and nothing else is missing.
        for name in ["writes", "rewrites"] {
            let listed = short[name].as_array().unwrap().len();
            let left = short["left_out"][name].as_u64().unwrap_or(0) as usize;
            assert_eq!(listed + left, whole[name].as_array().unwrap().len());
        }
        assert_eq!(short["left_out"]["reads"], 201);
        assert_eq!(short["left_out"]["texts"], 200);
        assert!(short.get("ops").is_none() && !short.to_string().contains("content"));
    }
    assert!(shown(&moved, 10).is_err());

    let added = plan(Op::Add {
        path: "notes/long.md".into(),
        content: format!("# Long\n\nSee [[nowhere]].\n\n{}", "word ".repeat(9000)),
    });
    let short = shown(&added, 1000).unwrap();
    assert_eq!(
        short["new_broken"],
        serde_json::to_value(&added.new_broken).unwrap()
    );
    assert_eq!(short["creates"][0]["path"], "notes/long.md");
    assert!(json_tokens(&short) < 300);
}

#[test]
fn a_section_is_found_by_an_alias_of_its_document() {
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file(
                "tomato.md",
                "---\naliases: [Love apple]\n---\n# Tomato\n\nRed.\n\n## Watering\n\nEvery morning.\n",
            )
            .with_file("bean.md", "# Bean\n\n## Watering\n\nOnce a week.\n"),
    );
    let found = find(&s, &query("watering the love apple")).unwrap();
    assert_eq!(found.hits[0].path, "tomato.md");
    assert_eq!(found.hits[0].section, ["Tomato", "Watering"]);
}

#[test]
fn an_alias_is_a_name_to_recognize_a_document_by_and_not_a_link_target() {
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file(
                "tomato.md",
                "---\naliases: [Love apple, \"Wolf, peach\"]\n---\n# Tomato\n\nRed.\n",
            )
            .with_file(
                "일지.md",
                "---\naliases:\n  - 밭 기록\n  - 'Kim''s log' # old\n---\n# 일지\n",
            )
            .with_file(
                "a/bed.md",
                "# Bed\n\nThe Love apple grows here. [[Love apple]]\n",
            ),
    );
    let related = related(
        &s,
        &RelatedRequest {
            path: "a/bed.md".into(),
            max_tokens: 2000,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(related.related[0].path, "tomato.md");
    assert_eq!(related.related[0].why[0].how, "mentions");
    let links = |text: &str| -> Vec<(String, String)> {
        prepare(&s, text, 4000)
            .unwrap()
            .links
            .into_iter()
            .map(|l| (l.path, l.link.unwrap_or_default()))
            .collect()
    };
    let one = |path: &str, link: &str| vec![(path.to_string(), link.to_string())];
    assert_eq!(
        links("Pick the LOVE apple."),
        one("tomato.md", "[[tomato|LOVE apple]]")
    );
    assert_eq!(
        links("A wolf, peach?"),
        one("tomato.md", "[[tomato|wolf, peach]]")
    );
    assert_eq!(
        links("밭 기록에 적었다."),
        one("일지.md", "[[일지|밭 기록]]")
    );
    assert_eq!(
        links("See Kim's log."),
        one("일지.md", "[[일지|Kim's log]]")
    );
    assert_eq!(links("Pick the tomato."), one("tomato.md", "[[tomato]]"));
    // The graph does not know aliases.
    assert_eq!(s.graph().broken.len(), 1);
}

#[test]
fn an_alias_gives_way_to_a_title_and_a_link_names_one_document() {
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file("a/soil.md", "# Soil\n")
            .with_file("b/soil.md", "# Clay pit\n")
            .with_file("c.md", "---\naliases: Clay pit\n---\n# Quarry\n"),
    );
    let links = prepare(&s, "Dug in the clay pit near the quarry.", 4000)
        .unwrap()
        .links;
    let links: Vec<_> = links.iter().map(|l| l.link.as_deref().unwrap()).collect();
    assert_eq!(links, ["[[b/soil|clay pit]]", "[[c|quarry]]"]);
}

#[test]
fn a_document_is_named_by_its_path_by_one_syllable_or_by_a_name_it_shares() {
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file("projects.md", "# Projects\n")
            .with_file("projects/garden/garden.md", "# Garden\n")
            .with_file("projects/garden/soil.md", "# Soil\n")
            .with_file("projects/garden/my beds.md", "# Rows\n")
            .with_file("attic/soil.md", "# Soil\n")
            .with_file("텃밭/텃밭.md", "# 텃밭\n")
            .with_file("텃밭/흙.md", "# 흙\n")
            .with_file("텃밭/README.md", "# 안내\n")
            .with_file("README.md", "# Start\n"),
    );
    let links = |text: &str| -> Vec<(String, Option<usize>)> {
        prepare(&s, text, 4000)
            .unwrap()
            .links
            .into_iter()
            .map(|l| (l.path, l.shared_by))
            .collect()
    };
    let one = |path: &str| vec![(path.to_string(), None)];
    // A path names one document, not those its folders are called after.
    for text in [
        "See projects/garden/soil.md about clay.",
        "See (garden/soil.md).",
        "See `projects/garden/soil.md` about clay.",
        "See notes/projects/garden/soil.md, about clay.",
        "Clay is in projects/garden/soil.",
        "**projects/garden/soil.md**: clay",
    ] {
        assert_eq!(links(text), one("projects/garden/soil.md"), "{text}");
    }
    assert_eq!(
        links("Rows in projects/garden/my beds.md today."),
        one("projects/garden/my beds.md")
    );
    assert_eq!(
        links("텃밭/흙.md·텃밭/텃밭.md 를 고쳤다."),
        [
            ("텃밭/흙.md".to_string(), None),
            ("텃밭/텃밭.md".to_string(), None)
        ]
    );
    assert_eq!(links("텃밭/흙.md를 고쳤다."), one("텃밭/흙.md"));
    assert_eq!(links("텃밭/README.md 참고."), one("텃밭/README.md"));
    // Several folders have one: the nearest to the top comes first.
    for text in [
        "Read README.md first.",
        "See ./README.md.",
        "`README.md` says",
        "It is in the README.",
    ] {
        assert_eq!(
            links(text),
            [
                ("README.md".to_string(), Some(2)),
                ("텃밭/README.md".to_string(), Some(2)),
            ],
            "{text}"
        );
    }
    assert!(links("projects/gone.md went.").is_empty());
    // One syllable is a name where it is a word.
    assert_eq!(links("흙 문서에 덧붙일 글"), one("텃밭/흙.md"));
    assert_eq!(links("좋은 흙은 검다"), one("텃밭/흙.md"));
    for text in [
        "중요한 것은 흙이다.",
        "볼 것은 흙입니다.",
        "흙이랑 물",
        "흙만큼",
        "흙에서부터는",
        "흙이라서",
    ] {
        assert_eq!(links(text), one("텃밭/흙.md"), "{text}");
    }
    assert!(links("흙길과 흙냄새, 흙장난").is_empty());
    assert!(links("흙탕물과 진흙과 3흙").is_empty());
    // A name two documents share is told of both.
    assert_eq!(
        links("Notes on soil and the garden."),
        [
            ("projects/garden/garden.md".to_string(), None),
            ("attic/soil.md".to_string(), Some(2)),
            ("projects/garden/soil.md".to_string(), Some(2)),
        ]
    );
    let named = related(
        &Snapshot::read(
            &MemoryStore::new()
                .with_file("README.md", "# Start\n")
                .with_file("a/README.md", "# A\n")
                .with_file("b/note.md", "# Note\n\nREADME.md tells more.\n"),
        ),
        &RelatedRequest {
            path: "b/note.md".into(),
            max_tokens: 2000,
            ..Default::default()
        },
    )
    .unwrap();
    let named: Vec<&str> = named.related.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(named, ["README.md"]);
}

/// The forms a Hangul name is known in. What is not here is not promised.
#[test]
fn a_hangul_name_is_known_with_what_is_joined_to_it() {
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file("a/흙.md", "# 흙\n")
            .with_file("a/차.md", "# 차\n")
            .with_file("a/텃밭.md", "# 텃밭\n")
            .with_file("a/물주기.md", "# 물주기\n"),
    );
    let knows = |name: &str, tail: &str| {
        prepare(&s, &format!("먼저 볼 것은 {name}{tail} 적는다."), 4000)
            .unwrap()
            .links
            .iter()
            .any(|l| l.path == format!("a/{name}.md"))
    };
    let closed = "은 이 을 의 에 에서 에게 과 으로 도 만 뿐 까지 부터 보다 처럼 마다 대로 만큼 마저 조차 밖에 하고 이랑 \
        이나 이나마 이라도 이든지 이야말로 으로서 으로써 에게서 에서는 에서부터는 까지도 만으로도 에다가 뿐만 끼리 엔 에선 에겐 한텐 까진 부턴 보단 만으론 으론 으로선";
    let open = "는 가 를 의 에 에서 에게 와 로 도 만 뿐 까지 부터 보다 처럼 마다 대로 만큼 마저 조차 밖에 하고 랑 \
        나 나마 라도 든지 야말로 로서 로써 에게서 에서는 에서부터는 까지도 만으로도 에다가 뿐만 끼리 엔 에선 에겐 한텐 까진 부턴 보단 만으론 론 로선";
    let copula = "다 고 며 면 면서 지 지만 니 니까 냐 던 든지 거나 라 라서 라면 라고 라는 라며 어서 어도 어야 므로 더라도";
    let contracted = "인 인데 인지 인가 일까 일지 일수록 임 입니다 입니까 뿐이다 까지다";
    for name in ["흙", "텃밭"] {
        for tail in closed.split_whitespace() {
            assert!(knows(name, tail), "{name}{tail}");
        }
        for tail in copula.split_whitespace() {
            assert!(knows(name, &format!("이{tail}")), "{name}이{tail}");
        }
        for tail in contracted
            .split_whitespace()
            .chain(["이었다", "이에요", "이자"])
        {
            assert!(knows(name, tail), "{name}{tail}");
        }
    }
    for tail in open.split_whitespace().chain(copula.split_whitespace()) {
        assert!(knows("물주기", tail), "물주기{tail}");
    }
    for tail in contracted.split_whitespace().chain(["였다", "예요"]) {
        assert!(knows("물주기", tail), "물주기{tail}");
    }
    assert!(
        knows("텃밭", "들은")
            && knows("물주기", "등을")
            && knows("차", "들을")
            && knows("물주기", "요")
            && knows("흙", "일 것이다")
    );
    // Other words: a compound, a verb, a short word a one-syllable name begins.
    for (name, tail) in [
        ("흙", "길"),
        ("흙", "일"),
        ("흙", "냄새"),
        ("차", "다"),
        ("차", "고"),
        ("차", "례"),
        ("텃밭", "농사"),
        ("물주기", "표"),
        ("물주기", "자"),
        ("물주기", "했다"),
    ] {
        assert!(!knows(name, tail), "{name}{tail}");
    }
}

#[test]
fn a_readme_elsewhere_is_not_one_here() {
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file("README.md", "# Start\n")
            .with_file("a/README.md", "# A\n"),
    );
    for text in ["See docs/README.md.", "See https://example.com/README.md"] {
        assert!(prepare(&s, text, 4000).unwrap().links.is_empty(), "{text}");
    }
    let links = prepare(&s, "See a/README.md.", 4000).unwrap().links;
    assert_eq!(links.len(), 1);
}
