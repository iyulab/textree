//! The part of a sentence that says when, how long or why the rest of it holds. Without it the sentence
//! still reads well, and says something else.

use super::wording::{Kind, Word};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Why {
    /// When, how long, or for what only.
    Condition,
    Reason,
    /// Where, with what or for whom: easily said without the word that leads it.
    Aside,
    /// Said beside the rest and joined by nothing: `stop the class, they never come`.
    Beside,
}

/// Some words of a sentence, by their number.
#[derive(Clone, Copy, Debug)]
pub(super) struct Clause {
    pub why: Why,
    pub from: usize,
    pub to: usize,
    /// The words that make it one: `until`, `as long as`, `오면`.
    pub mark: (usize, usize),
}

/// Words that lead a clause, the longer ones first.
const LEADING: &[(&str, Why)] = &[
    ("for the time being", Why::Condition),
    ("in the meantime", Why::Condition),
    ("on condition that", Why::Condition),
    ("as long as", Why::Condition),
    ("so long as", Why::Condition),
    ("as soon as", Why::Condition),
    ("by the time", Why::Condition),
    ("in case of", Why::Condition),
    ("on account of", Why::Reason),
    ("as far as", Why::Condition),
    ("in case", Why::Condition),
    ("apart from", Why::Condition),
    ("other than", Why::Condition),
    ("except for", Why::Condition),
    ("provided that", Why::Condition),
    ("the moment", Why::Condition),
    ("every time", Why::Condition),
    ("each time", Why::Condition),
    ("for now", Why::Condition),
    ("now that", Why::Reason),
    ("given that", Why::Reason),
    ("given how", Why::Reason),
    ("seeing as", Why::Reason),
    ("seeing that", Why::Reason),
    ("due to", Why::Reason),
    ("owing to", Why::Reason),
    ("thanks to", Why::Reason),
    ("what with", Why::Reason),
    ("until", Why::Condition),
    ("till", Why::Condition),
    ("til", Why::Condition),
    ("unless", Why::Condition),
    ("if", Why::Condition),
    ("while", Why::Condition),
    ("whilst", Why::Condition),
    ("when", Why::Condition),
    ("whenever", Why::Condition),
    ("wherever", Why::Condition),
    ("except", Why::Condition),
    ("excluding", Why::Condition),
    ("provided", Why::Condition),
    ("providing", Why::Condition),
    ("once", Why::Condition),
    ("before", Why::Condition),
    ("after", Why::Condition),
    ("during", Why::Condition),
    ("without", Why::Condition),
    ("only", Why::Condition),
    ("because", Why::Reason),
    ("cos", Why::Reason),
    ("cuz", Why::Reason),
    ("bc", Why::Reason),
    ("since", Why::Reason),
    ("cause", Why::Reason),
    ("in", Why::Aside),
    ("at", Why::Aside),
    ("on", Why::Aside),
    ("for", Why::Aside),
    ("with", Why::Aside),
    ("through", Why::Aside),
    ("from", Why::Aside),
    ("past", Why::Aside),
    ("within", Why::Aside),
    ("under", Why::Aside),
    ("w", Why::Aside),
];

/// What comes before an `if` or a `when` that asks and sets no condition.
const ASKING: [&str; 26] = [
    "sure",
    "know",
    "knows",
    "see",
    "check",
    "checks",
    "ask",
    "asks",
    "asked",
    "wonder",
    "wondering",
    "unclear",
    "idea",
    "idk",
    "find",
    "decide",
    "decided",
    "tell",
    "say",
    "said",
    "clear",
    "remember",
    "even",
    "certain",
    "matter",
    "test",
];

/// Korean nouns that end as a clause does.
const NOUNS: [&str; 30] = [
    "화면",
    "표면",
    "측면",
    "장면",
    "전면",
    "정면",
    "라면",
    "냉면",
    "앞면",
    "뒷면",
    "옆면",
    "반면",
    "벽면",
    "수면",
    "가면",
    "지면",
    "국면",
    "양면",
    "단면",
    "도면",
    "평면",
    "하지만",
    "그만",
    "이만",
    "다만",
    "안내서",
    "그래서",
    "가서",
    "와서",
    "쫄면",
];

/// The clauses of a sentence that say when it holds, or why.
///
/// `parts` has the part each word is in, and the first words may be a label that is none of it.
pub(super) fn clauses(words: &[Word], parts: &[usize], first: usize) -> Vec<Clause> {
    let mut out: Vec<Clause> = Vec::new();
    let lower: Vec<String> = words.iter().map(|w| w.raw.to_lowercase()).collect();
    let end_of_part = |i: usize| {
        (i..words.len())
            .find(|j| parts[*j] != parts[i])
            .unwrap_or(words.len())
    };
    let mut i = first;
    while i < words.len() {
        if let Some((why, len)) = leading(&lower, i) {
            let mut to = end_of_part(i);
            // The next one starts where this one ends, but `when it drops under 400` is one.
            let next = (i + len + 1..to).find(|j| {
                leading(&lower, *j).is_some_and(|(w, _)| w != Why::Aside || why == Why::Aside)
            });
            to = next.unwrap_or(to);
            // `If they do we go round`: what holds then starts with who does it.
            let opens = i == 0 || parts[i - 1] != parts[i];
            let who = ["i", "we", "you", "he", "she", "they", "it"];
            if let Some(main) = (i + len + 1..to).find(|j| {
                opens
                    && (*j > i + len + 1 || lower[*j - 1] == "then")
                    && who.contains(&lower[*j].as_str())
                    && !["and", "or", "what", "that", "which", "who", "where", "how"]
                        .contains(&lower[*j - 1].as_str())
            }) {
                to = main;
            }
            // Where a name leads is told by the name.
            if why != Why::Aside || !words[i..to].iter().any(|w| w.name) {
                out.push(Clause {
                    why,
                    from: i,
                    to,
                    mark: (i, i + len),
                });
            }
            i += len;
            continue;
        }
        // `the roof leaks so we moved`: the reason is what comes before.
        let so =
            lower[i] == "so" && i > 0 && words.get(i + 1).is_some_and(|w| w.kind == Kind::Letters);
        let ending = if so {
            Some((Why::Reason, 1))
        } else {
            korean(words, i)
        };
        if let Some((why, len)) = ending {
            let last = if so { i.saturating_sub(1) } else { i };
            let part = parts[last];
            let mut from = (first.min(last)..=last)
                .rev()
                .take_while(|j| parts[*j] == part)
                .last()
                .unwrap_or(last);
            from = from.max(out.last().map_or(0, |c| c.to)).min(last);
            // What the sentence is about belongs to all of it: 월요일 반은 비가 오면 쉰다.
            if !so {
                if let Some(topic) = (from..last.saturating_sub(1)).find(|j| is_topic(&words[*j])) {
                    from = topic + 1;
                }
                // 예약은 4월 21일부터: from when on, and nothing before it.
                if ["부터", "까지", "까진", "까지는", "까지만"]
                    .iter()
                    .any(|e| lower[i].ends_with(e))
                {
                    let mut at = i;
                    while at > from && is_time(&words[at - 1]) {
                        at -= 1;
                    }
                    if at < i || is_time(&words[i]) {
                        from = at;
                    }
                }
            }
            out.push(Clause {
                why,
                from,
                to: if so { i } else { i + len },
                mark: (i, i + len),
            });
            i += len;
            continue;
        }
        i += 1;
    }
    // What starts with who does it, or with `no` and the like, tells of what stands before it.
    let who = [
        "i", "we", "he", "she", "they", "it", "its", "nobody", "no", "not", "too", "there",
        "theyre",
    ];
    for i in first + 1..words.len() {
        let starts = parts[i] != parts[i - 1];
        let korean = words[i].kind == Kind::Paired;
        if !starts || !(korean || who.contains(&lower[i].split(['\'', '’']).next().unwrap_or("")))
        {
            continue;
        }
        let to = end_of_part(i);
        if out
            .iter()
            .any(|c| c.from < to && c.to > i && c.why != Why::Aside)
        {
            continue;
        }
        // One verb beside the rest is how it ended: 오시라고 해놨어.
        if korean && to == i + 1 {
            continue;
        }
        out.push(Clause {
            why: Why::Beside,
            from: i,
            to,
            mark: (i, i + 1),
        });
    }
    out
}

fn leading(words: &[String], i: usize) -> Option<(Why, usize)> {
    let (text, why) = LEADING.iter().find(|(text, _)| {
        text.split(' ')
            .enumerate()
            .all(|(n, w)| words.get(i + n).is_some_and(|x| x == w))
    })?;
    let len = text.split(' ').count();
    let before = i.checked_sub(1).map_or("", |b| words[b].as_str());
    let asks = matches!(*text, "if" | "when") && ASKING.contains(&before);
    let after = words.get(i + len).map_or("", String::as_str);
    // At the end it leads nothing: `as before`.
    let alone = match *text {
        "before" | "after" => ["", "all", "that", "this", "from"].contains(&after),
        // `only 3 left` counts; `only on dry days` sets a condition.
        "only" => ![
            "on", "in", "at", "when", "if", "for", "with", "after", "before", "by", "during", "as",
            "until", "once", "while", "from", "where",
        ]
        .contains(&after),
        "cause" => ["the", "a", "of", "no", "to", "any"].contains(&before),
        _ => len == 1 && after.is_empty(),
    };
    (!asks && !alone).then_some((*why, len))
}

/// 4, 월, 오후, 네시쯤부터.
fn is_time(word: &Word) -> bool {
    word.kind == Kind::Number
        || [
            "오전", "오후", "아침", "저녁", "새벽", "밤", "낮", "월", "일", "시", "분", "다음",
            "이번",
        ]
        .iter()
        .any(|w| word.raw.starts_with(w))
        || [
            "시부터",
            "시까지",
            "쯤부터",
            "쯤까지",
            "시쯤부터",
            "시쯤까지",
        ]
        .iter()
        .any(|w| word.raw.ends_with(w))
}

fn is_topic(word: &Word) -> bool {
    word.kind == Kind::Paired
        && word.raw.chars().count() > 1
        && (word.raw.ends_with('은') || word.raw.ends_with('는'))
}

/// A Korean word that ends a clause, and how many words that takes.
fn korean(words: &[Word], i: usize) -> Option<(Why, usize)> {
    let word = &words[i];
    let chars: Vec<char> = word.raw.chars().collect();
    if word.kind != Kind::Paired || NOUNS.contains(&word.raw.as_str()) {
        return None;
    }
    let raw = word.raw.as_str();
    let ends = |all: &[&str]| all.iter().any(|e| raw.ends_with(e));
    let starts = |all: &[&str]| all.iter().any(|e| raw.starts_with(e));
    if starts(&["때문", "덕분", "덕에", "탓"]) || ["통에", "바람에", "이라"].contains(&raw)
    {
        return (i > 0).then_some((Why::Reason, 1));
    }
    if ends(&["때문에", "때문", "덕분에", "탓에"]) {
        return Some((Why::Reason, 1));
    }
    let alone = [
        "때",
        "땐",
        "때만",
        "때는",
        "때엔",
        "때까지",
        "때까진",
        "때마다",
        "동안",
        "동안은",
        "동안만",
        "전에",
        "전까지",
        "전엔",
        "전까진",
        "전에는",
        "후에",
        "후엔",
        "뒤에",
        "뒤엔",
        "다음에",
        "뒤로",
        "중에는",
        "중엔",
        "경우",
        "경우만",
        "경우엔",
        "경우에",
        "경우에만",
        "빼고",
        "빼고는",
        "제외하고",
        "외에",
        "외에는",
        "한해",
        "한해서",
        "전제로",
        "조건으로",
        "날만",
        "날엔",
        "날은",
        "내내",
        "이후",
        "이후로",
        "이상",
    ];
    // 칠하는 날은 토요일: which day it is.
    if raw == "날은" && words.get(i + 1).is_some_and(is_time) {
        return None;
    }
    if alone.contains(&raw) {
        return (i > 0).then_some((Why::Condition, 1));
    }
    if starts(&["그때까지", "그전까지", "당분간", "임시로"]) {
        return Some((Why::Condition, 1));
    }
    // 비가 오는 한, not 한 9만원.
    if raw == "한" {
        let holds = i > 0 && words[i - 1].raw.ends_with('는');
        return holds.then_some((Why::Condition, 1));
    }
    // 버리지 말고 says what not to do.
    if chars.len() < 2 || raw == "지금까지" || raw.ends_with("말고") {
        return None;
    }
    if ends(&[
        "니까",
        "니깐",
        "라서",
        "므로",
        "느라",
        "으니",
        "길래",
        "거든",
        "거든요",
        "잖아",
        "잖아요",
        "려고",
        "기에",
    ]) {
        return Some((Why::Reason, 1));
    }
    if ends(&[
        "까지",
        "까지만",
        "까지는",
        "까진",
        "동안",
        "부터",
        "부터는",
        "더라도",
        "해도",
        "와도",
        "져도",
        "여도",
        "어도",
        "아도",
        "려면",
        "빼고",
        "엔",
        "에는",
        "에만",
        "날은",
        "날만",
    ]) {
        return Some((Why::Condition, 1));
    }
    // 당뇨라 밥은 따로.
    if raw.ends_with('라')
        && !raw.ends_with("나라")
        && words.get(i + 1).is_some_and(|w| w.part == word.part)
    {
        return Some((Why::Reason, 1));
    }
    // What has to be, or must not, and no condition: 갈면 되죠, 떨어지면 안 됨. How it is done, and
    // no reason: 모아서 낸다.
    let next = |n: usize| words.get(i + n).map_or("", |w| w.raw.as_str());
    let done = |w: &str| w.starts_with(['되', '돼', '됨', '된', '될']);
    let must = done(next(1)) || next(1) == "안" && done(next(2));
    let how = [
        "모아서",
        "골라서",
        "나눠서",
        "키워서",
        "줄여서",
        "맞춰서",
        "합쳐서",
        "돌려서",
        "묶어서",
    ];
    if raw.ends_with('면') && must || how.contains(&raw) {
        return None;
    }
    let last = chars[chars.len() - 1];
    let before = chars[chars.len() - 2];
    let (vowel, open) = syllable(before);
    match last {
        '면' => Some((Why::Condition, 1)),
        '만' => Some((Why::Condition, 1)),
        // 아 어 여 해 와 워 져 돼, without a final consonant: 비가 와서.
        '서' if open
            && [0, 4, 6, 1, 9, 14, 10, 15].contains(&vowel)
            && !ends(&["에서", "께서"]) =>
        {
            Some((Why::Reason, 1))
        }
        // 비가 와야 연다, not 해야 한다.
        '야' if open && [0, 4, 6, 9, 14].contains(&vowel) => {
            let must = words.get(i + 1).is_some_and(|w| {
                ["한", "하", "할", "해", "함", "됨", "된", "되", "돼", "될"]
                    .iter()
                    .any(|s| w.raw.starts_with(s))
            });
            (!must && i + 1 < words.len()).then_some((Why::Condition, 1))
        }
        _ => None,
    }
}

/// The vowel of a Hangul syllable by its number, and whether no consonant follows it.
fn syllable(c: char) -> (u32, bool) {
    match (c as u32).checked_sub(0xAC00) {
        Some(n) if n < 11_172 => (n / 28 % 21, n % 28 == 0),
        _ => (99, false),
    }
}
