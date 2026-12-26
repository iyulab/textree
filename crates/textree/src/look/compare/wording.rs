//! Sentences and their words, compared loosely: a word may have another ending, a number may be
//! written out, but a number, a date or a name has to be there.

use std::collections::{HashMap, HashSet};

use super::super::words::is_paired;
use super::light::{is_light_english, is_light_korean, one_syllable};
use crate::path::nfc;

/// What a word is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    /// A number, or a day of the week or a month.
    Number,
    /// Letters of a script that is written with spaces between words.
    Letters,
    /// Hangul, Han or kana.
    Paired,
}

#[derive(Clone, Debug)]
struct Word {
    kind: Kind,
    /// Folded, without a common ending.
    form: String,
    raw: String,
    /// Says nothing by itself (`the`, `그리고`).
    light: bool,
    /// Written as a name: in quotes, with a capital inside a sentence, or as a linked document.
    name: bool,
    /// Which part of its sentence it is in, between commas and the like.
    part: usize,
}

/// A sentence, or a line that has no full sentence.
pub(super) struct Unit {
    pub line: usize,
    pub text: String,
    heading: bool,
    /// Only links and what stands between them.
    only_links: bool,
    words: Vec<Word>,
    /// What is in quotes and reads as a name, without spaces, and the word it starts at.
    titles: Vec<(String, usize)>,
    /// A day with its month.
    dates: Vec<(String, usize)>,
}

/// The words a sentence is looked for in.
pub(super) struct Pool {
    exact: HashSet<(Kind, String)>,
    /// Words by their first character.
    starts: HashMap<char, Vec<String>>,
    /// Pairs of characters inside words of [`Kind::Paired`].
    pairs: HashSet<[char; 2]>,
    /// The sentences without spaces and marks.
    joined: Vec<String>,
    dates: HashSet<String>,
    /// Hours said after noon, so that `7 pm` is also 19.
    evening: bool,
}

/// What of a sentence was not found.
pub(super) struct Gaps {
    /// The words, as written.
    pub words: Vec<String>,
    /// Among them, a number, a date or a name.
    firm: bool,
    counted: usize,
    open: usize,
    /// How many were in the first pool.
    own: usize,
    /// No other sentence of its line has a word in the first pool.
    alone: bool,
    line: usize,
    quiet: bool,
    parts: Vec<Part>,
}

/// A sentence is found when at least this part of its words is.
const KEPT: f64 = 0.41;
/// Fewer words than this say too little, unless one is a number, a date or a name.
const FEW: usize = 3;

/// The words of one part of a sentence.
#[derive(Clone, Copy, Default)]
struct Part {
    counted: usize,
    open: usize,
    own: usize,
}

impl Gaps {
    fn found(&self) -> f64 {
        (self.counted - self.open) as f64 / (self.counted as f64)
    }

    /// Whether a sentence of the text is gone. A note says more than one thing in a sentence, so a part of
    /// it is looked at by itself.
    pub fn is_lost(&self) -> bool {
        let gone = |p: &Part| p.own == 0 && p.open >= 1 && p.counted >= 2;
        // One word of three may be there by chance.
        let thin = self.own <= 1 && self.open >= 2 && self.counted == FEW;
        !self.quiet && (self.is_gap() || thin || self.parts.iter().any(gone))
    }

    /// Whether a written sentence says something the text does not.
    pub fn is_new(&self) -> bool {
        // One that stands beside a sentence that is found leads over to it, or goes on about it.
        let bare = self.alone && self.own == 0 && self.open >= 2;
        !self.quiet && (self.is_gap() || bare)
    }

    fn is_gap(&self) -> bool {
        self.firm || self.open >= FEW && self.found() < KEPT
    }

    /// Whether what a document has is the sentence itself in other words.
    pub fn is_there(&self) -> bool {
        !self.firm && (self.open == 0 || self.found() >= 0.75)
    }
}

/// Looks at the sentences of each line together: which stand beside one that is found.
pub(super) fn beside_each_other(gaps: &mut [Gaps]) {
    let with: Vec<(usize, usize)> = gaps
        .iter()
        .enumerate()
        .filter(|(_, g)| g.own > 0)
        .map(|(i, g)| (i, g.line))
        .collect();
    for (i, g) in gaps.iter_mut().enumerate() {
        g.alone = !with.iter().any(|(j, line)| *j != i && *line == g.line);
    }
}

impl Unit {
    /// How it compares with another sentence that may be the same.
    pub fn comparable(&self) -> String {
        super::same_form(&self.text)
    }

    /// The words that are neither in the pool nor in the one beside it. A number or a name may also be
    /// in the third.
    pub fn gaps(&self, pool: &Pool, beside: Option<&Pool>, firmly: Option<&Pool>) -> Gaps {
        let mut out = Gaps {
            words: Vec::new(),
            firm: false,
            counted: 0,
            open: 0,
            own: 0,
            alone: true,
            line: self.line,
            quiet: self.heading || self.only_links,
            parts: vec![Part::default(); self.words.last().map_or(0, |w| w.part) + 1],
        };
        for word in self.words.iter().filter(|w| !w.light) {
            // 여섯 where there is a 6 is there, and says too little to tell where.
            if word.kind == Kind::Paired && !word.name && pool.has_number(&word.form) {
                continue;
            }
            let firm = word.kind == Kind::Number || word.name;
            out.counted += 1;
            let own = pool.has(word);
            out.own += usize::from(own);
            let part = &mut out.parts[word.part];
            part.counted += 1;
            part.own += usize::from(own);
            if own
                || beside.is_some_and(|p| p.has(word))
                || firm && firmly.is_some_and(|p| p.has(word))
            {
                continue;
            }
            out.open += 1;
            out.parts[word.part].open += 1;
            out.firm |= firm;
            if !out.words.contains(&word.raw) {
                out.words.push(word.raw.clone());
            }
        }
        let either = |f: &dyn Fn(&Pool) -> bool| f(pool) || beside.is_some_and(f);
        let titles = self
            .titles
            .iter()
            .filter(|(t, _)| !either(&|p| p.joined.iter().any(|j| j.contains(t.as_str()))));
        let dates = self
            .dates
            .iter()
            .filter(|(d, _)| !either(&|p| p.dates.contains(d)));
        for (_, at) in titles.chain(dates) {
            out.firm = true;
            let raw = &self.words[*at].raw;
            if !out.words.contains(raw) {
                out.words.push(raw.clone());
            }
        }
        out
    }
}

/// How much of the shorter of two sentences is in the other, more for more words.
pub(super) fn overlap(a: &Unit, b: &Unit) -> f64 {
    let pool = Pool::of(std::iter::once(b));
    let counted = a.words.iter().filter(|w| !w.light);
    let (mut all, mut shared) = (0.0, 0.0);
    for word in counted {
        let weight = if word.kind == Kind::Number || word.name {
            2.0
        } else {
            1.0
        };
        all += weight;
        if pool.has(word) {
            shared += weight;
        }
    }
    if all == 0.0 {
        return 0.0;
    }
    let size = b.words.iter().filter(|w| !w.light).count() as f64;
    shared / all + shared / (all + size)
}

impl Pool {
    pub fn of<'a>(units: impl Iterator<Item = &'a Unit>) -> Pool {
        let mut pool = Pool {
            exact: HashSet::new(),
            starts: HashMap::new(),
            pairs: HashSet::new(),
            joined: Vec::new(),
            dates: HashSet::new(),
            evening: false,
        };
        let mut all = Vec::new();
        for unit in units {
            pool.joined.push(joined(&unit.text));
            pool.dates.extend(unit.dates.iter().map(|(d, _)| d.clone()));
            all.extend(&unit.words);
        }
        for word in all {
            if !pool.exact.insert((word.kind, word.form.clone())) {
                continue;
            }
            for n in spelled(word) {
                pool.exact.insert((Kind::Number, n));
            }
            let chars: Vec<char> = word.form.chars().collect();
            if word.kind == Kind::Paired {
                pool.pairs.extend(chars.windows(2).map(|w| [w[0], w[1]]));
                pool.evening |= ["오후", "저녁", "밤"]
                    .iter()
                    .any(|w| word.form.starts_with(w));
            }
            pool.evening |= matches!(
                word.form.as_str(),
                "pm" | "evening" | "afternoon" | "tonight"
            );
            if let (Some(first), true) = (chars.first(), word.kind != Kind::Number) {
                pool.starts
                    .entry(*first)
                    .or_default()
                    .push(word.form.clone());
            }
        }
        pool
    }

    /// Whether a Korean number word is there as a number.
    fn has_number(&self, word: &str) -> bool {
        korean_number(word).is_some_and(|n| self.exact.contains(&(Kind::Number, n.to_string())))
    }

    fn has(&self, word: &Word) -> bool {
        if self.exact.contains(&(word.kind, word.form.clone())) {
            return true;
        }
        match word.kind {
            Kind::Number => {
                let Ok(n) = word.form.parse::<u32>() else {
                    return false;
                };
                let there = |n: u32| self.exact.contains(&(Kind::Number, n.to_string()));
                (13..24).contains(&n) && self.evening && there(n - 12)
                    || (1..12).contains(&n) && there(n + 12)
            }
            Kind::Letters => {
                if let Some(n) = number_word(&word.form) {
                    if self.exact.contains(&(Kind::Number, n.to_string())) {
                        return true;
                    }
                }
                let Some(first) = word.form.chars().next() else {
                    return false;
                };
                self.starts
                    .get(&first)
                    .into_iter()
                    .flatten()
                    .any(|other| same_stem(&word.form, other))
            }
            Kind::Paired => {
                let chars: Vec<char> = word.form.chars().collect();
                if word.name {
                    // A name with what is joined to it.
                    let own: String = chars.iter().collect();
                    return self
                        .starts
                        .get(&chars[0])
                        .into_iter()
                        .flatten()
                        .any(|other| other.starts_with(&own));
                }
                if chars.len() > 1 && self.pairs.contains(&[chars[0], chars[1]]) {
                    return true;
                }
                // A word of one syllable, with or without a particle.
                let bare = one_syllable(&word.form);
                bare && self
                    .starts
                    .get(&chars[0])
                    .is_some_and(|others| others.iter().any(|other| one_syllable(other)))
            }
        }
    }
}

/// The numbers a word stands for besides itself.
fn spelled(word: &Word) -> Vec<String> {
    let n = match word.kind {
        Kind::Letters => number_word(&word.form),
        Kind::Paired => korean_number(&word.form),
        Kind::Number => None,
    };
    // `sat` in a hasty note may be the day.
    let day = match word.form.as_str() {
        "sat" => Some("day saturday"),
        "sun" => Some("day sunday"),
        "wed" => Some("day wednesday"),
        _ => None,
    };
    n.map(|n| n.to_string())
        .into_iter()
        .chain(day.map(str::to_string))
        .collect()
}

fn number_word(word: &str) -> Option<u32> {
    const WORDS: [&str; 13] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "eleven", "twelve",
    ];
    if let Some(i) = WORDS.iter().position(|w| *w == word) {
        return Some(i as u32);
    }
    Some(match word {
        "first" | "once" => 1,
        "second" | "twice" | "couple" => 2,
        "third" => 3,
        "fifteen" => 15,
        "twenty" => 20,
        "thirty" | "half" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        "hundred" => 100,
        "dozen" | "noon" => 12,
        _ => return None,
    })
}

fn korean_number(word: &str) -> Option<u32> {
    const WORDS: [(&str, u32); 24] = [
        ("하나", 1),
        ("한", 1),
        ("첫", 1),
        ("둘", 2),
        ("두", 2),
        ("셋", 3),
        ("세", 3),
        ("넷", 4),
        ("네", 4),
        ("다섯", 5),
        ("여섯", 6),
        ("일곱", 7),
        ("여덟", 8),
        ("아홉", 9),
        ("열", 10),
        ("스무", 20),
        ("스물", 20),
        ("서른", 30),
        ("반", 30),
        ("하루", 1),
        ("이틀", 2),
        ("사흘", 3),
        ("나흘", 4),
        ("보름", 15),
    ];
    WORDS
        .iter()
        .find(|(w, _)| word.starts_with(w))
        .map(|(_, n)| *n)
}

/// A sentence without spaces and marks.
fn joined(text: &str) -> String {
    let text = nfc(text).to_lowercase();
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// What a word is without an ending: `closing`, `closed` and `close` are `clos`.
fn stem(word: &str) -> &str {
    for ending in ["ing", "ied", "ies", "ed", "es", "ly", "y", "s", "e"] {
        if let Some(rest) = word.strip_suffix(ending).filter(|r| r.len() >= 2) {
            return rest;
        }
    }
    word
}

/// Whether two words are forms of one: `adjust`, `adjusted`.
fn same_stem(a: &str, b: &str) -> bool {
    let shared = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let short = a.chars().count().min(b.chars().count());
    stem(a) == stem(b) || shared >= 4 && shared + 1 >= short || shared >= 5 && shared + 2 >= short
}

// ---- reading sentences ------------------------------------------------------------------------

/// Words that a note is called by.
const ENGLISH_NOTES: [&str; 10] = [
    "notes", "note", "meeting", "mtg", "minutes", "recap", "log", "memo", "agenda", "summary",
];
const KOREAN_NOTES: [&str; 7] = ["메모", "기록", "회의", "모임", "받아쓰기", "정리", "일지"];

/// The sentences of a text that was handed in.
pub(super) fn units_of_text(text: &str) -> Vec<Unit> {
    let mut units = units_of_document(text);
    // In a conversation, who says a line is not what is said: `Ana: are we done?`
    let speaker = |unit: &Unit| {
        let (label, _) = unit.text.split_once(':')?;
        (!label.is_empty() && label.chars().count() <= 20 && label.split_whitespace().count() <= 2)
            .then(|| label.to_string())
    };
    // In a note where lines start in lower case, a capital there is a name's.
    let starts: Vec<char> = text
        .lines()
        .filter_map(|l| bare(l).chars().next())
        .collect();
    let small = starts.iter().filter(|c| c.is_lowercase()).count();
    if small * 2 >= starts.len() && small > 0 {
        for word in units.iter_mut().filter_map(|u| u.words.first_mut()) {
            word.name |= !word.light
                && word.kind == Kind::Letters
                && word.raw.starts_with(char::is_uppercase);
        }
    }
    // What a note is called says nothing of what is in it.
    let first = text.lines().position(|l| !l.trim().is_empty());
    let title = |u: &Unit| {
        let called = |w: &Word| {
            let form = w.form.as_str();
            ENGLISH_NOTES.contains(&form) || KOREAN_NOTES.iter().any(|n| form.starts_with(n))
        };
        let number =
            |w: &Word| w.kind == Kind::Number && w.raw.starts_with(|c: char| c.is_ascii_digit());
        u.words.len() <= 7 && u.words.iter().any(called) && !u.words.iter().any(number)
    };
    if let Some(unit) = units
        .first_mut()
        .filter(|u| Some(u.line - 1) == first && title(u))
    {
        unit.heading = true;
    }
    let mut lines: HashMap<String, usize> = HashMap::new();
    for label in units.iter().filter_map(speaker) {
        *lines.entry(label).or_insert(0) += 1;
    }
    for unit in &mut units {
        let Some(label) = speaker(unit).filter(|l| lines[l] >= 2) else {
            continue;
        };
        let own = words_of(&label).words.len();
        for word in unit.words.iter_mut().take(own) {
            word.light = true;
            word.name = false;
        }
    }
    units
}

/// The sentences of a document, headings included.
pub(super) fn units_of_document(text: &str) -> Vec<Unit> {
    let text = text.trim_start_matches('\u{feff}');
    let reading = crate::read_document(text, 0);
    let skip = reading
        .front_matter
        .filter(|r| r.start == 0)
        .map_or(0, |r| text[..r.end].matches('\n').count() + 1);
    let headings: HashSet<usize> = reading.headings.iter().map(|h| h.line).collect();
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate().skip(skip) {
        for sentence in sentences(bare(line)) {
            let Words { words, titles } = words_of(sentence);
            if words.is_empty() {
                continue;
            }
            out.push(Unit {
                line: i + 1,
                text: sentence.to_string(),
                heading: headings.contains(&(i + 1)),
                only_links: only_links(sentence),
                dates: dates(&words),
                words,
                titles,
            });
        }
    }
    out
}

/// A heading, or a path, as the words it is made of.
pub(super) fn name_of(text: &str) -> Unit {
    let text = text.strip_suffix(".md").unwrap_or(text);
    Unit {
        line: 0,
        text: text.to_string(),
        heading: true,
        only_links: false,
        words: words_of(text).words,
        titles: Vec::new(),
        dates: Vec::new(),
    }
}

/// A line without the marks that make it a heading, a list item or a quote.
fn bare(line: &str) -> &str {
    let mut rest = line.trim();
    loop {
        let next = rest
            .trim_start_matches(['#', '>'])
            .trim_start_matches("- [ ] ")
            .trim_start_matches("- [x] ")
            .trim_start_matches("- ")
            .trim_start_matches("* ")
            .trim_start_matches("+ ")
            .trim_start();
        // `3. ` counts the items of a list.
        let digits = next.len() - next.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let next = match next[digits..].strip_prefix(". ") {
            Some(item) if (1..=2).contains(&digits) => item.trim_start(),
            _ => match next.strip_prefix('(').and_then(|n| n.split_once(')')) {
                // So does `(3) `.
                Some((n, item)) if n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit()) => {
                    item.trim_start()
                }
                _ => next,
            },
        };
        if next == rest {
            return rest;
        }
        rest = next;
    }
}

fn sentences(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let ends = match c {
            '。' | '！' | '？' => true,
            '.' | '!' | '?' | '…' => chars.peek().is_some_and(|(_, n)| n.is_whitespace()),
            _ => false,
        };
        // `3. ` counts and does not end anything.
        let counts = c == '.' && line[from..i].trim().chars().all(|c| c.is_ascii_digit());
        if ends && !counts {
            let end = i + c.len_utf8();
            out.push(line[from..end].trim());
            from = end;
        }
    }
    out.push(line[from..].trim());
    out.retain(|s| !s.is_empty());
    out
}

fn only_links(sentence: &str) -> bool {
    let mut rest = sentence;
    let mut any = false;
    let mut between = String::new();
    while let Some(open) = rest.find("[[") {
        let Some(close) = rest[open..].find("]]") else {
            break;
        };
        any = true;
        between.push_str(&rest[..open]);
        rest = &rest[open + close + 2..];
    }
    between.push_str(rest);
    any && !between.chars().any(char::is_alphanumeric)
}

struct Words {
    words: Vec<Word>,
    titles: Vec<(String, usize)>,
}

/// Each day that stands beside a month, as `12-20`.
fn dates(words: &[Word]) -> Vec<(String, usize)> {
    let month = |w: &Word| {
        w.kind == Kind::Number
            && w.raw.starts_with(char::is_alphabetic)
            && !w.form.starts_with("day")
    };
    let digits = |w: &Word| {
        w.kind == Kind::Number && w.raw.chars().all(|c| c.is_ascii_digit()) && w.raw.len() <= 2
    };
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let next = |n: usize| words.get(i + n);
        match (next(1), next(2), next(3)) {
            // 20 December, December 20
            (Some(m), ..) if digits(w) && month(m) => {
                out.push((format!("{}-{}", m.form, w.form), i))
            }
            (Some(d), ..) if month(w) && digits(d) => {
                out.push((format!("{}-{}", w.form, d.form), i + 1))
            }
            // 12월 20일
            (Some(m), Some(d), Some(e))
                if digits(w) && m.raw.starts_with('월') && digits(d) && e.raw.starts_with('일') =>
            {
                out.push((format!("{}-{}", w.form, d.form), i + 2));
            }
            _ => {}
        }
    }
    out
}

/// Whether what is in quotes reads as a name and not as something said.
fn is_title(chars: &[char]) -> bool {
    let text: String = chars.iter().collect();
    let words = text.split_whitespace().count();
    let said = ["다", "요", "죠", "까", "지", ".", "!", "?"]
        .iter()
        .any(|e| text.trim().ends_with(e));
    let first = text.trim().chars().next().unwrap_or(' ');
    (1..=5).contains(&words)
        && !said
        && (is_paired(first) || first.is_uppercase() || first.is_ascii_digit())
}

/// The number that starts here in tens of thousands, thousands and hundreds (4만 5천 is 45,000), and where it ends.
fn in_myriads(chars: &[char], start: usize) -> Option<(u64, usize)> {
    let (mut sum, mut end, mut i, mut below) = (0, None, start, u64::MAX);
    loop {
        let digits = chars[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let unit = match chars.get(i + digits) {
            Some('만') => 10_000,
            Some('천') => 1_000,
            Some('백') => 100,
            _ => break,
        };
        let number: String = chars[i..i + digits].iter().collect();
        let Some(n) = number
            .parse::<u64>()
            .ok()
            .filter(|n| *n < 10_000 && unit < below)
        else {
            break;
        };
        (sum, below, i) = (sum + n * unit, unit, i + digits + 1);
        end = Some((sum, i));
        i += usize::from(chars.get(i) == Some(&' '));
    }
    end
}

/// What a part of a Korean sentence ends with.
const ENDS: [&str; 5] = ["고", "지만", "는데", "은데", "니까"];

fn words_of(sentence: &str) -> Words {
    let text = nfc(sentence);
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Word> = Vec::new();
    let mut i = 0;
    let mut titles = Vec::new();
    // A Latin word with a capital in a Korean sentence is a name wherever it stands.
    let mixed = chars.iter().any(|c| is_paired(*c));
    // What a link leads to is a place of the hierarchy, not a thing said.
    let mut linked = false;
    // Whether a capital here only says that a sentence starts.
    let mut opening = true;
    let mut part = 0;
    while i < chars.len() {
        let c = chars[i];
        if !c.is_alphanumeric() {
            linked = match c {
                '[' if i > 0 && chars[i - 1] == '[' => true,
                ']' | '|' => false,
                _ => linked,
            };
            let closing = match c {
                '"' => Some('"'),
                // Not the one in `Nonna's`.
                '\'' if i == 0 || !chars[i - 1].is_alphanumeric() => Some('\''),
                '‘' => Some('’'),
                '“' => Some('”'),
                '«' => Some('»'),
                '《' => Some('》'),
                '「' => Some('」'),
                '『' => Some('』'),
                '〈' => Some('〉'),
                _ => None,
            };
            if let Some(end) =
                closing.and_then(|q| chars[i + 1..].iter().take(60).position(|c| *c == q))
            {
                let inside = &chars[i + 1..i + 1 + end];
                if is_title(inside) {
                    titles.push((joined(&inside.iter().collect::<String>()), out.len()));
                }
            }
            opening |= matches!(c, ':' | '(');
            part += usize::from(matches!(
                c,
                ',' | ';' | '(' | ')' | '/' | '.' | '!' | '?' | '—' | '–'
            ));
            i += 1;
            continue;
        }
        let start = i;
        let kind = if c.is_ascii_digit() {
            Kind::Number
        } else if is_paired(c) {
            Kind::Paired
        } else {
            Kind::Letters
        };
        let goes_on = |c: char| match kind {
            Kind::Number => c.is_ascii_digit(),
            Kind::Paired => is_paired(c),
            Kind::Letters => c.is_alphanumeric() && !c.is_ascii_digit() && !is_paired(c),
        };
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            let joins = match kind {
                // 1,200 and 3.5 are one number.
                Kind::Number => {
                    c == ','
                        && chars[i + 1..]
                            .iter()
                            .take(3)
                            .filter(|c| c.is_ascii_digit())
                            .count()
                            == 3
                        || c == '.' && next.is_some_and(|n| n.is_ascii_digit())
                }
                Kind::Letters => {
                    matches!(c, '\'' | '’') && next.is_some_and(|n| n.is_ascii_alphabetic())
                }
                Kind::Paired => false,
            };
            if !goes_on(c) && !joins {
                break;
            }
            i += 1;
        }
        let raw: String = chars[start..i].iter().collect();
        if let Some((sum, end)) = (kind == Kind::Number)
            .then(|| in_myriads(&chars, start))
            .flatten()
        {
            i = end;
            let mut w = word(kind, sum.to_string(), false);
            w.raw = chars[start..i].iter().collect();
            w.part = part;
            out.push(w);
            continue;
        }
        let ends = kind == Kind::Paired
            && raw.chars().count() > 1
            && ENDS.iter().any(|e| raw.ends_with(e));
        let mut w = word(kind, raw, opening && !mixed);
        w.part = part;
        // 6개월, 95분인데: what is counted, joined to its number.
        if kind == Kind::Paired && start > 0 && chars[start - 1].is_ascii_digit() && !w.name {
            w.light = w.kind != Kind::Number;
        }
        if linked {
            w.light = true;
            w.name = false;
        }
        out.push(w);
        part += usize::from(ends);
        opening = false;
    }
    // `4 march`: beside a day, it is the month however it is written.
    for i in 0..out.len() {
        let day = |j: usize| {
            out.get(j).is_some_and(|w: &Word| {
                w.kind == Kind::Number
                    && w.raw.len() <= 2
                    && w.raw.parse().is_ok_and(|n: u32| (1..=31).contains(&n))
            })
        };
        if out[i].kind != Kind::Letters || !(day(i + 1) || i > 0 && day(i - 1)) {
            continue;
        }
        let month = ["march", "mar", "may", "dec"].contains(&out[i].form.as_str());
        if let (true, Some(month)) = (month, calendar(&out[i].form, "M")) {
            out[i] = Word {
                kind: Kind::Number,
                form: month,
                light: false,
                name: false,
                ..out[i].clone()
            };
        }
    }
    titles.retain(|(_, at)| *at < out.len());
    Words { words: out, titles }
}

fn word(kind: Kind, raw: String, opening: bool) -> Word {
    let lower = raw.to_lowercase().replace('’', "'");
    match kind {
        Kind::Number => {
            let plain = raw.replace(',', "");
            let form = plain.trim_start_matches('0');
            let form = if form.is_empty() || form.starts_with('.') {
                format!("0{form}")
            } else {
                form.to_string()
            };
            Word {
                kind,
                form,
                raw,
                light: false,
                name: false,
                part: 0,
            }
        }
        Kind::Letters => {
            let form = lower.split('\'').next().unwrap_or_default().to_string();
            if let Some(day) = calendar(&form, &raw) {
                return Word {
                    kind: Kind::Number,
                    form: day,
                    raw,
                    light: false,
                    name: false,
                    part: 0,
                };
            }
            let light = is_light_english(&form) || form.chars().count() < 2;
            let capital = raw.chars().next().is_some_and(char::is_uppercase);
            Word {
                kind,
                light,
                name: !light && capital && !opening,
                part: 0,
                form,
                raw,
            }
        }
        Kind::Paired => {
            let chars: Vec<char> = raw.chars().collect();
            if let Some(day) = korean_day(&chars) {
                return Word {
                    kind: Kind::Number,
                    form: day,
                    raw,
                    light: false,
                    name: false,
                    part: 0,
                };
            }
            // 민수 씨, 민수씨한테: the name is what comes before.
            let called = chars
                .iter()
                .position(|c| *c == '씨')
                .filter(|i| (2..=4).contains(i));
            let form: String = called.map_or_else(|| raw.clone(), |i| chars[..i].iter().collect());
            Word {
                kind,
                light: called.is_none() && is_light_korean(&raw),
                name: called.is_some(),
                part: 0,
                form,
                raw,
            }
        }
    }
}

/// A day of the week or a month, in one spelling.
fn calendar(form: &str, raw: &str) -> Option<String> {
    const DAYS: [&str; 7] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let short = |full: &str| {
        full == form
            || form.len() >= 3 && form.len() <= 5 && full.starts_with(form)
            || form.strip_suffix('s') == Some(full)
    };
    if let Some(day) = DAYS.iter().find(|d| short(d)) {
        // `sun`, `sat` and `wed` are words too.
        let word = matches!(form, "sun" | "sat" | "wed") && raw.starts_with(char::is_lowercase);
        return (!word).then(|| format!("day {day}"));
    }
    let month = MONTHS.iter().position(|m| short(m))?;
    // `may`, `march` and `mar` are words when they are not written as a name.
    let word =
        matches!(form, "may" | "march" | "mar" | "dec") && raw.starts_with(char::is_lowercase);
    (!word).then(|| (month + 1).to_string())
}

fn korean_day(chars: &[char]) -> Option<String> {
    let first = chars.first()?;
    let day = "월화수목금토일".chars().position(|d| d == *first)?;
    let named = matches!(chars.get(1..3), Some(['요', '일'])) || chars.get(1) == Some(&'욜');
    const DAYS: [&str; 7] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ];
    named.then(|| format!("day {}", DAYS[day]))
}
