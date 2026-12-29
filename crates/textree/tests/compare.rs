//! A text held against a plan that files it.

use textree::look::{compare, size, Compared, MIN_TOKENS};
use textree::{plan_many, ChangeSet, MemoryStore, Op, Policy, Snapshot};

const NOTE: &str = "아 오늘 물주기 얘기 좀. 지난주부터 잎이 좀 처지는 것 같아서 봤는데 흙이 겉만 젖고 속은 말라 있더라
그래서 6월엔 이틀에 한번 20분으로 늘리기로 했어 (5월은 그대로)
아 그리고 흙 문제일수도 있는데 이건 아직 모르겠음 모래가 너무 많은건지
호스는 민수씨한테 빌린거 12일까지 돌려줘야됨!!
";
const WATERING: &str = "# 물주기\n\n아침에 물을 준다. 잎이 저녁 전에 마르도록.\n\n## 일정\n\n- 5월: 이틀에 한 번 10분.\n";

fn garden() -> Snapshot {
    Snapshot::read(
        &MemoryStore::new()
            .with_file(
                "텃밭/텃밭.md",
                "# 텃밭\n\n남쪽 마당의 이랑 넷. #텃밭\n\n- [[물주기]]\n- [[흙]]\n",
            )
            .with_file(
                "텃밭/흙.md",
                "# 흙\n\n퇴비 둘, 표토 하나, 굵은 모래 하나.\n",
            )
            .with_file("텃밭/물주기.md", WATERING),
    )
}

fn append(path: &str, content: &str) -> Op {
    Op::Append {
        path: path.into(),
        content: content.into(),
    }
}

fn add(path: &str, content: &str) -> Op {
    Op::Add {
        path: path.into(),
        content: content.into(),
    }
}

fn planned(s: &Snapshot, ops: &[Op]) -> ChangeSet {
    plan_many(s, ops, &Policy::default())
        .expect("a plan")
        .changes
}

fn held(s: &Snapshot, ops: &[Op], source: &str) -> Compared {
    compare(s, &planned(s, ops), source, 4000).unwrap()
}

/// The words not found, of all sentences.
fn only(c: &Compared) -> Vec<&str> {
    c.missing
        .iter()
        .flat_map(|m| m.only.iter().map(String::as_str))
        .collect()
}

#[test]
fn a_smooth_retelling_shows_what_it_left_out_and_what_it_made_up() {
    let c = held(
        &garden(),
        &[append(
            "텃밭/물주기.md",
            "## 6월 관수 조정\n\n기온이 오르면서 잎이 처지는 증상이 나타났다. 확인해 보니 겉흙만 젖고 속흙은 말라 있었다.\n모래 비율이 높아 물이 빨리 빠지는 것이 원인이다. 이에 따라 6월에는 이틀에 한 번 20분으로 늘린다.\n한 주 뒤 흙 속을 다시 확인한다.\n",
        )],
        NOTE,
    );
    let hose = c.missing.iter().find(|m| m.line == 4).expect("the hose");
    assert!(hose.text.starts_with("호스는 민수씨한테"));
    assert!(hose.only.iter().any(|w| w == "12"), "{hose:?}");
    let added: Vec<(&str, usize, &str)> = c
        .added
        .iter()
        .map(|a| (a.path.as_str(), a.line, a.text.as_str()))
        .collect();
    for (line, text) in [(11, "기온이 오르면서"), (13, "한 주 뒤 흙 속을")] {
        assert!(
            added
                .iter()
                .any(|a| a.0 == "텃밭/물주기.md" && a.1 == line && a.2.starts_with(text)),
            "{text}: {added:?}"
        );
    }
    assert!(c.note.contains("Words are compared, not meaning"));
    let lost = c.placed.iter().find(|p| p.line == 4).unwrap();
    assert_eq!((lost.path.as_ref(), lost.at), (None, None));
    // The line that says it, not another one about soil; and of a sentence that is not whole there, the line that has the rest.
    let at: Vec<Option<usize>> = c.placed.iter().map(|p| p.at).collect();
    assert_eq!(at, [None, Some(11), Some(12), Some(12), None]);
}

#[test]
fn a_sentence_is_placed_by_the_words_that_few_lines_have() {
    let s = Snapshot::read(&MemoryStore::new());
    let ops = [
        add("행사/야시장.md", "# 야시장\n\n1. 다시 연다. 5월 첫 토요일 (3/11 상인회 회의).\n"),
        add(
            "행사/쿠폰.md",
            "# 쿠폰\n\n1. 더 찍지 않는다 (3/11 상인회 회의).\n2. 돌아다니는 것은 6월 30일까지만 받는다.\n",
        ),
        add("시설/주차.md", "# 주차\n\n1. 4월 1일부터 1시간 동안 돈을 받지 않는다.\n"),
    ];
    let source = "2) 무료주차 30분 → 1시간. 4월 1일부터\n5) 쿠폰은 이제 그만 찍음. 돌아다니는건 6월 30일까지만 받아줌\n야시장 다시 함 5월 첫 토욜\n";
    let c = held(&s, &ops, source);
    let at: Vec<(&str, Option<&str>)> = c
        .placed
        .iter()
        .map(|p| (p.text.as_str(), p.path.as_deref()))
        .collect();
    for (text, path) in at {
        let want = match text {
            t if t.contains("주차") || t.contains("4월") => "시설/주차.md",
            t if t.contains("쿠폰") || t.contains("돌아다니는") => "행사/쿠폰.md",
            _ => "행사/야시장.md",
        };
        assert!(path.is_none() || path == Some(want), "{text}: {path:?}");
    }
    let found = c.placed.iter().filter(|p| p.path.is_some()).count();
    assert!(found >= 4, "{:?}", c.placed);
}

#[test]
fn a_sentence_is_placed_by_more_than_a_word_that_may_be_there_by_chance() {
    let s = Snapshot::read(&MemoryStore::new());
    let ops = [
        add(
            "tools/pump.md",
            "# Pump\n\n- Pump 6 leaks at the seal. Not opened yet; Runa looks first.\n",
        ),
        add(
            "shop/prices.md",
            "# Prices\n\nThe small pump is now 27.50.\n",
        ),
        add(
            "shop/orders.md",
            "# Orders\n\n[[prices]], [[pump]] and [[barrels]].\n\n16 barrels on 5 December.\n",
        ),
    ];
    let source = "pump no. 6 leaks at the seal\nhavent opened it. Runa looks first\nbarrels first.\nJo: +1\nJo: 4 before?\n";
    let c = held(&s, &ops, source);
    let at: Vec<(usize, Option<&str>)> = c
        .placed
        .iter()
        .map(|p| (p.line, p.path.as_deref()))
        .collect();
    for (line, path) in at {
        match line {
            // `pump no.` alone could be the one that has a price.
            1 => assert!(path.is_none() || path == Some("tools/pump.md"), "{path:?}"),
            // One word, but what stands beside it is there as well.
            2 => assert_eq!(path, Some("tools/pump.md")),
            _ => assert_eq!(path, None, "line {line}"),
        }
    }
}

#[test]
fn a_faithful_rewording_keeps_its_numbers_dates_and_names() {
    let s = garden();
    let ops = [
        Op::EditSection {
            path: "텃밭/물주기.md".into(),
            heading: "일정".into(),
            content: "- 5월: 이틀에 한 번 10분.\n- 6월: 이틀에 한 번 20분. 잎이 처지고 [[흙]] 속이 말라 있어 늘렸다.\n".into(),
        },
        append(
            "텃밭/흙.md",
            "겉만 젖고 속은 마른다. 모래가 너무 많은 탓일 수도 있으나 아직 모른다.\n",
        ),
        append(
            "텃밭/텃밭.md",
            "- 빌린 호스: 민수 씨에게 12일까지 돌려준다.\n",
        ),
    ];
    let c = held(&s, &ops, NOTE);
    for word in ["20", "6", "12", "민수씨한테", "5"] {
        assert!(!only(&c).contains(&word), "{word}: {:?}", c.missing);
    }
    assert!(c.added.is_empty(), "{:?}", c.added);
    // Each place is where the sentence is once the plan is applied.
    let changes = planned(&s, &ops);
    let hose = c.placed.iter().find(|p| p.line == 4).unwrap();
    let path = hose.path.as_deref().unwrap();
    let text = &changes
        .writes
        .iter()
        .find(|w| w.path == path)
        .unwrap()
        .content;
    assert!(text
        .lines()
        .nth(hose.at.unwrap() - 1)
        .unwrap()
        .contains("호스"));
}

#[test]
fn a_changed_number_date_or_name_shows_on_both_sides() {
    let s = Snapshot::read(&MemoryStore::new().with_file("log.md", "# Log\n"));
    let source = "met Tolvane on Thursday, order 25 pots before May 3";
    let good = "Order 25 pots before 3 May, as Tolvane and we said when we met on Thursday.\n";
    let c = held(&s, &[append("log.md", good)], source);
    assert!(c.missing.is_empty() && c.added.is_empty(), "{c:?}");
    for (from, to) in [("25", "35"), ("Thursday", "Tuesday"), ("Tolvane", "Quenby")] {
        let c = held(&s, &[append("log.md", &good.replace(from, to))], source);
        assert_eq!(only(&c), [from]);
        assert_eq!(c.added[0].only, [to]);
    }
}

#[test]
fn what_is_there_already_is_not_missing_and_says_where() {
    let c = held(
        &garden(),
        &[add("일지.md", "# 일지\n\n지붕을 고쳤다.\n")],
        "지붕을 고쳤다.\n굵은 모래 하나, 퇴비 둘.\n",
    );
    assert!(c.missing.is_empty(), "{:?}", c.missing);
    let sand = &c.placed[1];
    assert_eq!(sand.path.as_deref(), Some("텃밭/흙.md"));
    assert_eq!((sand.at, sand.already), (Some(3), true));
}

#[test]
fn words_that_stand_apart_in_a_long_text_do_not_have_a_sentence() {
    let table = "# 확인표\n\n| 영역 | 상태 |\n|---|---|\n| 게시 | 작업 브랜치 커밋이 없다. 미리 보는 화면은 사이트와 같아야 하고 초안은 결과에 나오지 않아야 하며 목록 파일과 그림도 함께 본다. |\n| 백업 | 3월 11일에 세 곳을 확인했고 다섯 번 돌려 여섯 번째에 멈췄다. |\n";
    let s = Snapshot::read(&MemoryStore::new().with_file("확인표.md", table));
    let ops = [add("일지.md", "# 일지\n\n지붕을 고쳤다.\n")];
    for text in ["브랜치라는 말은 화면에 나오지 않는다.", "창고 비용 3 → 11"]
    {
        let c = held(&s, &ops, text);
        assert_eq!(c.missing.len(), 1, "{text}: {:?}", c.placed);
        assert_eq!(c.placed[0].path, None, "{text}");
    }
    // A row that says it does have it.
    let c = held(
        &s,
        &ops,
        "백업은 3월 11일에 세 곳을 확인했고 다섯 번 돌려 여섯 번째에 멈췄음",
    );
    assert!(c.placed[0].already, "{c:?}");
}

#[test]
fn old_text_and_link_lists_are_not_added_text() {
    let s = garden();
    let text = format!(
        "# 물주기\n\n겨울에는 쉰다.\n\n- [[흙]] · [[텃밭]]\n\n{}",
        &WATERING[13..]
    );
    let c = held(
        &s,
        &[Op::Replace {
            path: "텃밭/물주기.md".into(),
            content: text,
        }],
        "겨울에는 쉰다.",
    );
    assert!(c.added.is_empty(), "{:?}", c.added);
    assert_eq!(c.placed[0].at, Some(3));
}

#[test]
fn an_answer_stays_in_its_room_and_says_what_it_left_out() {
    let s = Snapshot::read(&MemoryStore::new().with_file("log.md", "# Log\n"));
    let source: String = (0..200)
        .map(|i| format!("Order {} pots from Tolvane.\n", 1000 + i))
        .collect();
    let written: String = (0..200)
        .map(|i| format!("Paint {} fences for Quenby.\n", 5000 + i))
        .collect();
    let changes = planned(&s, &[append("log.md", &written)]);
    for room in [MIN_TOKENS, 1000, 3000] {
        let c = compare(&s, &changes, &source, room).unwrap();
        assert!(size::tokens(&serde_json::to_string(&c).unwrap()) <= room);
        let left = c.left_out.expect("something is left out");
        assert_eq!(left.missing + c.missing.len(), 200);
        assert_eq!(left.added + c.added.len(), 200);
        assert_eq!(left.placed + c.placed.len(), 200);
    }
    assert!(compare(&s, &changes, &source, MIN_TOKENS - 1).is_err());
    assert!(compare(&s, &changes, " \n", 500)
        .unwrap()
        .missing
        .is_empty());
}

#[test]
fn any_character_can_stand_in_a_text() {
    let s = garden();
    let odd = "½ cup, m² ① ٣ Ⅳ é ’ ' \" 「 🌱 ㅋ 々 ー\u{301}\u{0} [[ ]] 1. 2,000,000.5 3月4日";
    let c = held(&s, &[add("odd.md", odd)], odd);
    assert!(c.missing.is_empty() && c.added.is_empty(), "{c:?}");
    // One line for each 512 characters there are.
    let all: Vec<char> = (0..0x11_0000).filter_map(char::from_u32).collect();
    let text: Vec<String> = all.chunks(512).map(|c| c.iter().collect()).collect();
    let _ = held(&s, &[add("odd.md", "x\n")], &text.join("\n"));
}

#[test]
fn a_part_of_a_sentence_that_is_left_out_is_named() {
    let c = held(
        &garden(),
        &[append(
            "텃밭/물주기.md",
            "\n## Hose\n\nThe tap by the shed drips.\n",
        )],
        "notes, garden\nshed tap drips, cucumber seedlings wilted\n",
    );
    // The line that only names the note is not one of them.
    let lines: Vec<usize> = c.missing.iter().map(|m| m.line).collect();
    assert_eq!(lines, [2]);
    assert_eq!(only(&c), ["cucumber", "seedlings", "wilted"]);
    assert_eq!(c.added, []);
}

#[test]
fn what_is_not_found_of_one_line_is_one_entry() {
    let c = held(
        &garden(),
        &[append(
            "텃밭/물주기.md",
            "\n(3) Donkeys trampled everything. Insurance refused compensation. See [[흙]].\n",
        )],
        "tap drips\n",
    );
    assert_eq!(c.added.len(), 1, "{:?}", c.added);
    assert_eq!(
        c.added[0].text,
        "Donkeys trampled everything. Insurance refused compensation."
    );
}

#[test]
fn a_sum_and_a_month_are_the_same_however_they_are_written() {
    let c = held(
        &garden(),
        &[append(
            "텃밭/물주기.md",
            "\n호스 값은 45,000원이다. 수도꼭지는 2천 원.\n\nThe tap was repaired on March 4.\n",
        )],
        "호스 4만5천원, 수도꼭지 2000원\ntap repaired 4 march\n",
    );
    assert_eq!((c.missing, c.added), (vec![], vec![]));
}

#[test]
fn a_document_the_text_names_and_the_plan_does_not_link_is_told() {
    let s = garden();
    let source = "호스 가격은 흙 문서에 적힌 대로.\n물주기는 그대로 둔다.\n";
    let links = |ops: &[Op]| -> Vec<(usize, String)> {
        let told = held(&s, ops, source).unlinked;
        told.into_iter().map(|u| (u.line, u.link)).collect()
    };
    let plain = append("텃밭/텃밭.md", "\n- 호스 가격은 흙 문서대로.\n");
    let both = [(1, "[[흙]]".to_string()), (2, "[[물주기]]".to_string())];
    // That the folder's own document has a list of links to all of them does not count.
    assert_eq!(links(&[plain]), both);
    let alone = add(
        "텃밭/호스.md",
        "# 호스\n\n- 가격은 흙 문서대로. 물주기는 그대로.\n",
    );
    assert_eq!(links(std::slice::from_ref(&alone)), both);
    // One that gets a line of its own needs no link, and a linked one is done.
    let own = append("텃밭/물주기.md", "\n- 그대로 둔다.\n");
    let linked = add("텃밭/호스.md", "# 호스\n\n- 가격은 [[흙]] 문서대로.\n");
    assert_eq!(links(&[alone, own.clone()]), [(1, "[[흙]]".to_string())]);
    assert_eq!(links(&[linked, own]), []);
}

#[test]
fn what_a_plan_takes_away_is_told_unless_it_is_written_anew() {
    let s = garden();
    let old = WATERING;
    let gone = |content: &str| -> Vec<usize> {
        let ops = [Op::Replace {
            path: "텃밭/물주기.md".into(),
            content: content.into(),
        }];
        let c = held(&s, &ops, "물주기 문서는 비우고 한 줄로.\n");
        assert_eq!(c.note.contains("gone:"), !c.gone.is_empty());
        c.gone.into_iter().map(|g| g.line).collect()
    };
    let lines: Vec<usize> = (old.lines().enumerate())
        .filter(|(_, l)| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|(i, _)| i + 1)
        .collect();
    assert_eq!(gone("# 물주기\n\n없음.\n"), lines);
    assert_eq!(gone(&format!("{old}\n새 호스를 샀다.\n")), [0usize; 0]);
    // A changed line is still there; one that is moved to another document is too.
    let soil = |content: &str, more: &[Op]| {
        let mut ops = vec![Op::Replace {
            path: "텃밭/흙.md".into(),
            content: content.into(),
        }];
        ops.extend_from_slice(more);
        held(&s, &ops, "퇴비를 셋으로.\n").gone.len()
    };
    assert_eq!(
        soil("# 흙\n\n퇴비 셋, 표토 하나, 굵은 모래 하나.\n", &[]),
        0
    );
    assert_eq!(soil("# 흙\n\n아직 없음.\n", &[]), 1);
    let moved = add(
        "텃밭/섞기.md",
        "# 섞기\n\n퇴비 둘, 표토 하나, 굵은 모래 하나.\n",
    );
    assert_eq!(soil("# 흙\n\n아직 없음.\n", &[moved]), 0);
}

#[test]
fn a_line_that_changes_on_the_way_is_told_and_news_is_not() {
    let old = "# Tools\n\n| Tool | Where |\n|---|---|\n| Spade | \"left\" hook of the shed, by the door |\n\
               | Rake | broken in the storm, kept for the handle |\n\nThe key hangs in the kitchen. #keys\n\n---\n\n- Saw: lent to Ann until May\n";
    let s = Snapshot::read(&MemoryStore::new().with_file("tools.md", old));
    let text = "bought a hose reel, it hangs in the greenhouse\nAnn gave the saw back";
    let altered = |new: String| {
        let ops = [Op::Replace {
            path: "tools.md".into(),
            content: new,
        }];
        let c = held(&s, &ops, text);
        assert_eq!(c.note.contains("altered:"), !c.altered.is_empty());
        c.altered
            .into_iter()
            .map(|a| (a.line, a.at))
            .collect::<Vec<_>>()
    };
    let reel = "|---|---|\n| Hose reel | greenhouse |";
    let new = old.replacen("|---|---|", reel, 1);
    assert_eq!(altered(new.clone()), []);
    // A sign, a word, a tag or a rule that nobody asked to change.
    assert_eq!(
        altered(new.replace("\"left\"", "\\\"left\\\"")),
        [(5, Some(6))]
    );
    assert_eq!(altered(new.replace("broken", "damaged")), [(6, Some(7))]);
    assert_eq!(altered(new.replace(" #keys", "")), [(8, Some(9))]);
    assert_eq!(altered(new.replace("---\n\n- Saw", "- Saw")), [(10, None)]);
    // What the text is about may change in other words, and spaces and the width of a table say nothing.
    assert_eq!(
        altered(new.replace("lent to Ann until May", "back from Ann since May")),
        []
    );
    assert_eq!(
        altered(
            new.replace("|---|---|", "| :--- | ---- |")
                .replace("| Rake |", "|  Rake  |")
        ),
        []
    );
}

#[test]
fn a_day_that_the_text_does_not_give_is_told_in_a_heading_too() {
    let s = garden();
    let only = |heading: &str| -> Vec<String> {
        let content = format!("\n## {heading}\n\n호스는 12일까지 돌려준다.\n");
        let c = held(
            &s,
            &[append("텃밭/물주기.md", &content)],
            "3월 4일 통화. 호스는 12일까지 돌려줘야 함\n",
        );
        c.added.into_iter().flat_map(|a| a.only).collect()
    };
    assert_eq!(only("빌린 것 (2026-12-27 통화)").len(), 1);
    assert_eq!(only("12월 27일 통화").len(), 1);
    assert_eq!(only("3월 4일 통화"), [""; 0]);
    assert_eq!(only("2026-03-04 통화"), [""; 0]);
    assert_eq!(only("할 일 17 — 빌린 호스"), [""; 0]);
}

#[test]
fn a_folder_that_a_plan_makes_is_told_whatever_the_text_says() {
    let s = garden();
    let made = |path: &str| {
        held(
            &s,
            &[add(path, "# 책\n\n새 책을 읽기 시작했다.\n")],
            "새 책을 읽기 시작했다.\n",
        )
    };
    // The text says nothing of the place: a line that named it was taken off before.
    let c = made("숨김/책/계획.md");
    assert_eq!(c.new_folders, ["숨김"]);
    assert!(c.note.contains("new_folders:"), "{}", c.note);
    assert_eq!(made("텃밭/책/계획.md").new_folders, ["텃밭/책"]);
    let c = made("텃밭/책.md");
    assert_eq!(c.new_folders, [""; 0]);
    assert!(!c.note.contains("new_folders"));
    assert_eq!(made("책.md").new_folders, [""; 0]);
    // Two documents in one new folder are one entry.
    let two = [add("숨김/가.md", "# 가\n"), add("숨김/나.md", "# 나\n")];
    assert_eq!(held(&s, &two, "가\n").new_folders, ["숨김"]);
}

#[test]
fn what_a_document_says_already_is_told_when_it_is_written_into_it_again() {
    let table = "# 용어\n\n| 용어 | 뜻 | 내부 대응 | 화면 라벨 |\n|---|---|---|---|\n| **초안** | 나란한 다른 안 — 리모트에서도 온다 | branch (`refs/x`) | **`Alternative`** · `Start one` |\n| **확정** | 공개해도 되는 상태 | commit | `Add version` |\n";
    let s = Snapshot::read(
        &MemoryStore::new()
            .with_file("용어.md", table)
            .with_file("가마.md", "# 가마\n\n- cone 6 에서 굽는다.\n"),
    );
    let source = "용어에 초안의 화면 라벨이 Alternative 라는 것을 다시 적어 둔다. 브랜치라는 말은 화면에 나오지 않는다.\n";
    let c = held(
        &s,
        &[append(
            "용어.md",
            "\n초안의 영어 화면 라벨은 `Alternative`다. 브랜치라는 말은 화면에 나오지 않는다.\n",
        )],
        source,
    );
    let told: Vec<_> = c.again.iter().map(|a| (a.line, a.there)).collect();
    assert_eq!(told, [(8, 5)], "{:?}", c.again);
    assert!(c.again[0].text.starts_with("초안의") && c.again[0].says.contains("Start one"));
    assert!(c.note.contains("again:"));
    // Only the half that is new.
    let c = held(
        &s,
        &[append(
            "용어.md",
            "\n브랜치라는 말은 화면에 나오지 않는다.\n",
        )],
        source,
    );
    assert_eq!(c.again, []);
    assert!(!c.note.contains("again:"));
    // Another row has the header too, and a number alone says little.
    let c = held(
        &s,
        &[append(
            "용어.md",
            "\n확정의 화면 라벨은 `Alternative`가 아니다.\n",
        )],
        source,
    );
    assert!(c.again.iter().all(|a| a.there != 6), "{:?}", c.again);
    let c = held(
        &s,
        &[append("가마.md", "- cone 6 에서 갈색이 됐다.\n")],
        "cone 6 갈색\n",
    );
    assert_eq!(c.again, []);
}

#[test]
fn a_stop_that_makes_a_word_short_ends_no_sentence() {
    let c = held(
        &garden(),
        &[append(
            "텃밭/물주기.md",
            "\nNobody flew no. 6 before somebody else had flown it (see p. 12).\n",
        )],
        "Ana never flew no. 6 before somebody else has flown it, p. 12\n",
    );
    assert_eq!(c.placed.len(), 1, "{:?}", c.placed);
    assert_eq!(c.placed[0].path.as_deref(), Some("텃밭/물주기.md"));
}

#[test]
fn a_number_in_korean_words_is_that_number() {
    let said = "입장료는 오백 원, 어른은 삼천 원, 단체는 천오백원, 대관료는 만 이천 원, 보증금 2만 오천 원, 스물다섯 명까지\n";
    let written = "입장료는 500원, 어른은 3,000원, 단체는 1,500원, 대관료는 12,000원, 보증금 25,000원, 25명까지\n";
    let of = |text: &str, source: &str| {
        let c = held(
            &garden(),
            &[append("텃밭/물주기.md", &format!("\n{text}"))],
            source,
        );
        (c.missing, c.added)
    };
    assert_eq!(of(written, said), (vec![], vec![]));
    assert_eq!(of(said, written), (vec![], vec![]));
    let (missing, added) = of("입장료는 600원.\n", "입장료는 오백 원\n");
    assert_eq!((missing.len(), added.len()), (1, 1));
    assert_eq!(missing[0].only, ["오백"]);
    // Words that start like a number are not one.
    let words = "천장 도색과 만일의 대비, 천천히 일정대로, 이천 시장\n";
    let (missing, _) = of(words, words);
    assert_eq!(missing, []);
    let c = held(
        &garden(),
        &[append("텃밭/물주기.md", "\n호스 걸이.\n")],
        words,
    );
    assert!(
        only(&c).iter().any(|w| w.starts_with("천장")),
        "{:?}",
        only(&c)
    );
}

/// The clauses said to be missing, by line.
fn clauses(source: &str, written: &str) -> Vec<(usize, String)> {
    let c = held(
        &garden(),
        &[append("텃밭/물주기.md", &format!("\n{written}"))],
        source,
    );
    let of = |m: textree::look::Missing| m.clause.map(|c| (m.line, c));
    c.missing.into_iter().filter_map(of).collect()
}

#[test]
fn a_condition_or_a_reason_left_out_of_a_sentence_is_named() {
    for (source, whole, without, clause) in [
        (
            "until then we try the brake before every run\n",
            "Up to that point, try the brake before each run. Until then, no exception.\n",
            "Try the brake before each run.\n",
            "until then",
        ),
        (
            "the tap stays shut unless the barrel is empty\n",
            "Keep the tap shut unless the barrel has run empty.\n",
            "Keep the tap shut.\n",
            "unless the barrel is empty",
        ),
        (
            "we moved the hose because the old pipe leaks\n",
            "The hose was moved, for the old pipe leaks.\n",
            "The hose was moved.\n",
            "because the old pipe leaks",
        ),
        (
            "stop the monday class, they never finish the turn\n",
            "The Monday class stops: nobody finishes the turn.\n",
            "The Monday class stops.\n",
            "they never finish the turn",
        ),
        (
            "호스는 밸브 교체할 때까지 두 시간마다 잠근다\n",
            "호스는 밸브를 교체하는 날까지 두 시간마다 잠근다.\n",
            "호스는 두 시간마다 잠근다.\n",
            "밸브 교체할 때까지",
        ),
        (
            "예약은 4월 21일부터 받는다\n",
            "4월 21일부터 예약을 받는다.\n",
            "예약을 받는다.\n",
            "4월 21일부터",
        ),
        (
            "물통은 허리가 아파서 못 든다\n",
            "허리가 아파 물통을 들지 못한다.\n",
            "물통을 들지 못한다.\n",
            "허리가 아파서",
        ),
    ] {
        assert_eq!(clauses(source, whole), [], "{whole}");
        assert_eq!(
            clauses(source, without),
            [(1, clause.to_string())],
            "{without}"
        );
    }
}

#[test]
fn a_question_and_what_someone_is_called_are_no_condition() {
    let source = "Ana: not sure if the tap drips\n민수: 버리지 말고 모아 두기로\n";
    let written = "Whether the tap drips is open.\n\n버리지 않고 모아 둔다.\n";
    assert_eq!(clauses(source, written), []);
}

#[test]
fn a_heading_of_small_words_that_changes_on_the_way_is_told() {
    let s = Snapshot::read(&MemoryStore::new().with_file(
        "boat.md",
        "# Boat\n\n## What is it like?\n\nSmall and dry.\n",
    ));
    let op = Op::Replace {
        path: "boat.md".into(),
        content: "# Boat\n\n## What is like?\n\nSmall and dry. Painted green.\n".into(),
    };
    let c = held(&s, &[op], "painted the boat green\n");
    let altered: Vec<_> = c.altered.iter().map(|a| a.line).collect();
    assert_eq!(altered, [3]);
}

#[test]
fn a_time_is_the_same_however_it_is_written() {
    for (source, written) in [
        (
            "interpreter is booked, thursday 10.30\n",
            "The interpreter is booked for Thursday at 10:30.\n",
        ),
        (
            "no walk-ins after three\n",
            "Walk-ins are not taken after 15:00.\n",
        ),
        (
            "단체 손님 수요일 세 시, 마흔 명\n",
            "수요일 15:00에 단체 손님 40명이 온다.\n",
        ),
        (
            "말리는 건 닷새, 신청 0명\n",
            "말리는 데 5일이 걸린다. 신청한 사람은 없다.\n",
        ),
        ("면접 1/14 오후 두 시\n", "면접은 1월 14일 14시에 본다.\n"),
        ("문은 열 시에 닫기\n", "문은 22시에 닫는다.\n"),
        (
            "영하면 물청소 안 함, 그릇은 백열두 개\n",
            "0도 아래에서는 물청소를 하지 않는다. 그릇은 112개다.\n",
        ),
        (
            "harvest supper 3 October, 60 tickets\n",
            "Harvest supper: 3 October, sixty tickets.\n",
        ),
    ] {
        let c = held(
            &garden(),
            &[append("텃밭/물주기.md", &format!("\n{written}"))],
            source,
        );
        let words: Vec<_> = only(&c);
        assert!(
            !words
                .iter()
                .any(|w| w.starts_with(|c: char| c.is_ascii_digit())),
            "{source}: {words:?}"
        );
        assert!(
            c.added.iter().all(|a| a
                .only
                .iter()
                .all(|w| !w.starts_with(|c: char| c.is_ascii_digit()))),
            "{source}: {:?}",
            c.added
        );
    }
    // Another hour is another one.
    let c = held(
        &garden(),
        &[append(
            "텃밭/물주기.md",
            "\nThe interpreter is booked for Thursday at 11:30.\n",
        )],
        "interpreter is booked, thursday 10.30\n",
    );
    assert_eq!((c.missing.len(), c.added.len()), (1, 1));
}

#[test]
fn a_sentence_in_other_words_is_told_once_with_what_may_stand_for_it() {
    let c = held(
        &garden(),
        &[append(
            "텃밭/물주기.md",
            "\nThe door at the back whines; grease it first and then twist hard.\n",
        )],
        "back door squeaks - oil, then swivel\n",
    );
    let told: Vec<_> = c.missing.iter().map(|m| m.instead.is_some()).collect();
    assert_eq!((told, c.added.len()), (vec![true], 0));
    assert!(c.note.contains("missing with instead"));
    // A number that the text does not have is told by itself.
    let c = held(
        &garden(),
        &[append(
            "텃밭/물주기.md",
            "\nThe door at the back whines; grease it first and then twist 3 times.\n",
        )],
        "back door squeaks - oil, then swivel\n",
    );
    assert_eq!((c.missing.len(), c.added.len()), (1, 1));
}

#[test]
fn days_of_the_week_may_be_written_together() {
    let told = |source: &str, written: &str| {
        let c = held(
            &garden(),
            &[append("텃밭/물주기.md", &format!("\n{written}"))],
            source,
        );
        (c.missing.len(), c.added.len())
    };
    let written = "견습생은 월요일, 수요일, 금요일에 나온다.\n";
    assert_eq!(told("견습생 월수금 나오기로\n", written), (0, 0));
    assert_eq!(told("견습생 월·수·금만 나오기로\n", written), (0, 0));
    // Another day is not one of them.
    let c = told(
        "견습생 월수금 나오기로\n",
        "견습생은 월요일과 토요일에 나온다.\n",
    );
    assert_eq!(c.1, 1);
}

#[test]
fn everyday_words_for_the_same_thing_are_the_same() {
    let told = |source: &str, written: &str| {
        let c = held(
            &garden(),
            &[append("텃밭/물주기.md", &format!("\n{written}"))],
            source,
        );
        (c.missing.len(), c.added.len())
    };
    for (source, written) in [
        ("찢어진 천막 버림\n", "해진 천막은 폐기했다.\n"),
        ("작년 사료 영수증\n", "지난해 먹이 전표이다.\n"),
        (
            "garage tap is broken\n",
            "The faucet in the garage is faulty.\n",
        ),
    ] {
        assert_eq!(told(source, written), (0, 0), "{source}");
    }
    // What is opposite is not the same.
    let c = told("찢어진 천막 버림\n", "새 텐트를 구입했다.\n");
    assert_ne!(c, (0, 0));
}

#[test]
fn counts_are_read_however_what_follows_them_is_written() {
    let told = |source: &str, written: &str| {
        let c = held(
            &garden(),
            &[append("텃밭/물주기.md", &format!("\n{written}"))],
            source,
        );
        (c.missing.len(), c.added.len())
    };
    for (source, written) in [
        ("교대 사십 분마다로 줄임\n", "교대는 40분으로 줄인다.\n"),
        ("안내지 백 장 맡김\n", "안내지는 100장 맡겼다.\n"),
        ("튜브 만 오천\n", "튜브는 1만 5천 원이다.\n"),
        ("배달은 화, 금\n", "배달은 화요일과 금요일이다.\n"),
        ("출고 월 목\n", "출고는 월요일과 목요일이다.\n"),
    ] {
        assert_eq!(told(source, written), (0, 0), "{source}");
    }
    assert_eq!(told("안내지 백 장 맡김\n", "안내지는 200장 맡겼다.\n").1, 1);
}

#[test]
fn what_has_to_be_done_and_how_is_no_condition() {
    let source = "갈색 단화는 뒤축만 갈면 되죠\n원서는 담임이 모아서 낸다\n칠하는 날은 토요일\n";
    let written = "갈색 단화는 뒤축만 교체한다.\n\n원서는 담임이 낸다.\n\n토요일에 칠한다.\n";
    assert_eq!(clauses(source, written), []);
}
