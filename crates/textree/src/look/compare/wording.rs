//! Sentences and their words, compared loosely: a word may have another ending, a number may be
//! written out, but a number, a date or a name has to be there.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use super::super::words::is_paired;
use super::alike;
use super::clauses::{clauses, Clause};
use super::light::{is_light_english, is_light_korean, is_particle, one_syllable};
use crate::path::nfc;

/// What a word is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    /// A number, or a day of the week or a month.
    Number,
    /// Letters of a script that is written with spaces between words.
    Letters,
    /// Hangul, Han or kana.
    Paired,
}

#[derive(Clone, Debug)]
pub(super) struct Word {
    pub kind: Kind,
    /// Folded, without a common ending.
    form: String,
    pub raw: String,
    /// Says nothing by itself (`the`, `그리고`).
    light: bool,
    /// Written as a name: in quotes, with a capital inside a sentence, or as a linked document.
    pub name: bool,
    /// Which part of its sentence it is in, between commas and the like.
    pub part: usize,
    /// Where it starts and ends, in characters.
    at: (usize, usize),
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
    /// What may be one: `1/14`, which is also a part of something.
    maybe_dates: Vec<String>,
}

/// The words a sentence is looked for in.
pub(super) struct Pool {
    exact: [HashSet<String>; 3],
    /// Words by their first character.
    starts: HashMap<char, Vec<String>>,
    /// Pairs of characters inside words of [`Kind::Paired`].
    pairs: HashSet<[char; 2]>,
    texts: Vec<String>,
    /// The sentences without spaces and marks, once a title is looked for.
    joined: OnceCell<Vec<String>>,
    dates: HashSet<String>,
    /// Numbers that are only there as a day.
    days: HashSet<String>,
    /// Hours said after noon, so that `7 pm` is also 19.
    evening: bool,
    /// The hours of what is written as a time.
    hours: HashSet<u32>,
    /// Hours of twelve that are not said to be in the morning: 열 시 is 10 or 22.
    either: HashSet<u32>,
    /// The groups of words that say the same which it has a word of, in Korean and in English.
    alike: [HashSet<usize>; 2],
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
    /// A heading with a day that is in neither pool.
    dated: bool,
    parts: Vec<Part>,
}

/// A sentence is found when at least this part of its words is.
const KEPT: f64 = 0.41;
/// A line is told as the place of a sentence when it has at least this part of what the sentence says.
const SURE: f64 = 0.34;
/// By how many of its words a clause is told.
const TOLD_BY: usize = 4;
/// The same where the mark is at the end, as in Korean: what stands before may belong to the rest.
const TOLD_BY_ITS_END: usize = 2;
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
        // Two words of a part are easily said in others; two that are all of a sentence are looked at.
        let several = self.parts.iter().filter(|p| p.counted > 0).count() > 1;
        let few = if several { FEW } else { 2 };
        let gone = |p: &Part| p.own == 0 && p.open >= 1 && p.counted >= few;
        // One word of three may be there by chance.
        let thin = self.own <= 1 && self.open >= 2 && self.counted == FEW;
        !self.quiet && (self.is_gap() || thin || self.parts.iter().any(gone))
    }

    /// The one part of a sentence that is not there, when the others are.
    pub fn lost_part(&self) -> Option<usize> {
        let gone = |p: &Part| p.own == 0 && p.open >= 1 && p.counted >= 2;
        let mut all = (0..self.parts.len()).filter(|i| gone(&self.parts[*i]));
        let one = all.next().filter(|_| all.next().is_none())?;
        let rest = |i: usize, p: &Part| i == one || p.counted == 0 || p.own > 0 && p.open <= p.own;
        (self.own > 0 && self.parts.iter().enumerate().all(|(i, p)| rest(i, p))).then_some(one)
    }

    /// Whether a written sentence says something the text does not.
    pub fn is_new(&self) -> bool {
        // One that stands beside a sentence that is found leads over to it, or goes on about it.
        let bare = self.alone && self.own == 0 && self.open >= 2;
        self.dated || !self.quiet && (self.is_gap() || bare)
    }

    /// Whether a number, a date or a name is not there.
    pub fn is_firm(&self) -> bool {
        self.firm || self.dated
    }

    fn is_gap(&self) -> bool {
        self.firm || self.open >= FEW && self.found() < KEPT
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

    /// What [`Unit::is_there`] cannot do without: any form of a word starts with the same two characters.
    pub fn needs(&self) -> Needs {
        let starts = self.words.iter().filter_map(|w| {
            let free = match w.kind {
                // Hours, and what is also written in words, have more than one form.
                Kind::Number => !w.form.parse().is_ok_and(|n: u32| {
                    (24..1_000).contains(&n) && n % 100 != 0 && !(n < 70 && n % 10 == 0)
                }),
                Kind::Letters => {
                    number_word(&w.form).is_some()
                        || !w.name && !alike::of_english(&w.form).is_empty()
                }
                Kind::Paired => {
                    !w.name
                        && (one_syllable(&w.form)
                            || korean_number(&w.form).is_some()
                            || !alike::of_korean(&w.form).is_empty())
                }
            };
            let mut chars = w.form.chars().flat_map(small);
            let start = [chars.next()?, chars.next()?];
            (!w.light && !free).then_some((start, w.name || w.kind == Kind::Number))
        });
        Needs {
            starts: starts.collect(),
            counted: self.words.iter().filter(|w| !w.light).count(),
        }
    }

    /// Whether what a document has is the sentence itself in other words. Stops at the first sign that
    /// it is not, since most places that share a word with a sentence are not it.
    pub fn is_there(&self, pool: &Pool) -> bool {
        let looked_for = |w: &&Word| {
            !w.light && !(w.kind == Kind::Paired && !w.name && pool.has_number(&w.form))
        };
        let counted = self.words.iter().filter(|w| !w.light).count();
        let mut open = 0;
        for word in self.words.iter().filter(looked_for) {
            if pool.has(word) {
                continue;
            }
            open += 1;
            if word.kind == Kind::Number || word.name || open * 4 > counted {
                return false;
            }
        }
        let gaps = self.gaps(pool, None, None);
        !gaps.firm && (gaps.open == 0 || gaps.found() >= 0.75)
    }

    /// Whether these sentences, with this pool of their words, say this one again and do not only have its
    /// words: few words, and numbers alone, are in a long text by chance.
    pub fn is_said_in(&self, others: &[Unit], pool: &Pool) -> bool {
        let size = |u: &Unit| u.words.iter().filter(|w| !w.light).count();
        let own = size(self);
        let most = if own < FEW { own + 2 } else { own * 3 };
        let tells = |w: &Word| !w.light && w.kind != Kind::Number && pool.has(w);
        others.iter().map(size).sum::<usize>() <= most
            && self.words.iter().any(tells)
            && self.is_there(pool)
    }

    /// Whether a line, read with what it stands under, has this sentence. The line has to have two of the
    /// words by itself, a name among them: a number that two lines share says little.
    pub fn is_repeated_in(&self, line: &Pool, with_header: &Pool) -> bool {
        let own: Vec<&Word> = self.words.iter().filter(|w| !w.light).collect();
        let there: Vec<_> = own.iter().filter(|w| line.has(w)).collect();
        own.len() >= FEW
            && there.len() >= 2
            && there.iter().any(|w| w.name)
            && !self.heading
            && !self.only_links
            && self.is_there(with_header)
    }

    /// The parts of it that say when it holds, or why.
    pub fn clauses(&self) -> Vec<Clause> {
        if self.heading || self.only_links {
            return Vec::new();
        }
        // Who says it is not what is said.
        let label = self
            .text
            .split_once(':')
            .filter(|(l, rest)| rest.starts_with(' ') && l.split_whitespace().count() <= 2)
            .map_or(0, |(l, _)| words_of(l).words.len());
        let text: Vec<char> = nfc(&self.text).chars().collect();
        let mut dashes = 0;
        let mut last = 0;
        let parts: Vec<usize> = self
            .words
            .iter()
            .map(|w| {
                // `on leaving - 2 are missing`, `비 오면 → 다음 주`
                let gap = &text[last.min(w.at.0)..w.at.0];
                dashes += usize::from(
                    gap.iter().any(|c| matches!(c, '→' | '=' | ':'))
                        || gap.windows(2).any(|g| g == [' ', '-']),
                );
                last = w.at.1;
                w.part + dashes
            })
            .collect();
        clauses(&self.words, &parts, label)
    }

    /// One of its parts as it is written, without the mark it starts with.
    pub fn text_of_part(&self, part: usize) -> String {
        let of = || self.words.iter().filter(|w| w.part == part);
        let (Some(first), Some(last)) = (of().next(), of().next_back()) else {
            return String::new();
        };
        let (from, to) = (first.at.0, last.at.1);
        nfc(&self.text).chars().skip(from).take(to - from).collect()
    }

    /// A clause as it is written.
    pub fn text_of(&self, clause: &Clause) -> String {
        let Some(last) = clause.to.checked_sub(1) else {
            return String::new();
        };
        let (from, to) = (self.words[clause.from].at.0, self.words[last].at.1);
        nfc(&self.text).chars().skip(from).take(to - from).collect()
    }

    /// Whether what is left of a Korean clause is the word that marks it, and that says nothing else.
    pub fn is_only_a_mark(&self, clause: &Clause) -> bool {
        const MARKS: [&str; 6] = ["한해", "한해서", "까지", "까지만", "시까지", "시부터"];
        let last = &self.words[clause.mark.0];
        clause.to - clause.from == 1 && MARKS.contains(&last.raw.as_str())
    }

    /// Which of the words that a clause is told by are in a pool, and how many there are. In Korean the
    /// clause ends with what marks it, and may start with what belongs to the rest.
    pub fn trimmed(&self, clause: &Clause, pool: &Pool) -> Clause {
        let mut out = *clause;
        let there = |w: &Word| w.light || pool.has(w) || pool.has_number(&w.form);
        while out.from < clause.mark.0 && there(&self.words[out.from]) {
            out.from += 1;
        }
        // Nothing of it is missing but what marks it.
        if out.from == clause.mark.0
            && clause.mark.0 > clause.from
            && clause.to - clause.mark.0 == 1
        {
            let mark = &self.words[clause.mark.0];
            if mark.light {
                return *clause;
            }
        }
        out
    }

    pub fn found_of(&self, clause: &Clause, pool: &Pool) -> (usize, usize) {
        let own: Vec<&Word> = self.words[clause.from..clause.to]
            .iter()
            .filter(|w| !w.light)
            .collect();
        let back = clause.mark.0 > clause.from;
        let k = TOLD_BY_ITS_END;
        let near = if back {
            &own[own.len().saturating_sub(k)..]
        } else {
            &own[..own.len().min(TOLD_BY)]
        };
        let has = |w: &&&Word| pool.has(w) || w.kind == Kind::Paired && pool.has_number(&w.form);
        // A day or an hour that is not there is not said in another way.
        if near.iter().any(|w| w.kind == Kind::Number && !pool.has(w)) {
            return (0, near.len());
        }
        (near.iter().filter(has).count(), near.len())
    }

    /// Whether a clause ends with what marks it and that word is not in a pool.
    pub fn ends_open(&self, clause: &Clause, pool: &Pool) -> bool {
        let last = &self.words[clause.mark.0];
        clause.mark.0 > clause.from && !last.light && !pool.has(last)
    }

    /// The words of a clause that are not in a pool.
    pub fn open_of(&self, clause: &Clause, pool: &Pool) -> Vec<String> {
        self.words[clause.from..clause.to]
            .iter()
            .filter(|w| !w.light && !pool.has(w))
            .map(|w| w.raw.clone())
            .collect()
    }

    /// How many words it has that say something and are not in a pool.
    pub fn own_words(&self, pool: &Pool) -> usize {
        self.words
            .iter()
            .filter(|w| !w.light && !pool.has(w))
            .count()
    }

    /// How many words that say something it has, and how many of them are in a pool.
    pub fn shared_with(&self, pool: &Pool) -> (usize, usize) {
        let own = || self.words.iter().filter(|w| !w.light);
        let has = |w: &&Word| pool.has(w) || w.kind == Kind::Paired && pool.has_number(&w.form);
        (own().count(), own().filter(has).count())
    }

    /// Whether it is a list of links, also one that ends in `and [[d]]`.
    pub fn is_list_of_links(&self) -> bool {
        self.only_links || {
            let text = between_links(&self.text);
            let mut words = text.split(|c: char| !c.is_alphanumeric());
            text != self.text && words.all(|w| ["", "and", "및", "와", "과"].contains(&w))
        }
    }

    pub fn is_korean(&self) -> bool {
        self.words.iter().any(|w| w.kind == Kind::Paired)
    }

    pub fn is_heading(&self) -> bool {
        self.heading
    }

    /// Whether another sentence is this one with something changed.
    pub fn is_taken_up_by(&self, pool: &Pool) -> bool {
        let gaps = self.gaps(pool, None, None);
        gaps.counted == 0 || gaps.found() >= KEPT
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
            dated: false,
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
            .filter(|(t, _)| !either(&|p| p.has_title(t)));
        let dates = self
            .dates
            .iter()
            .filter(|(d, _)| !either(&|p| p.dates.contains(d)));
        // The words of a heading are the writer's own, but not a day.
        if self.heading && dates.clone().next().is_some() {
            out.dated = true;
            out.words.clear();
        }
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

/// The pairs of characters in a text, read without cutting it into words. It may say that a pair is there
/// that is not, never the other way round.
pub(super) struct Pairs([u64; 512]);

impl Pairs {
    pub fn of(text: &str) -> Pairs {
        let mut out = Pairs([0; 512]);
        let mut last = None;
        for c in nfc(text).chars().flat_map(small) {
            if let Some(last) = last.replace(c) {
                let (at, bit) = Pairs::place([last, c]);
                out.0[at] |= bit;
            }
        }
        out
    }

    fn has(&self, pair: [char; 2]) -> bool {
        let (at, bit) = Pairs::place(pair);
        self.0[at] & bit != 0
    }

    fn place([a, b]: [char; 2]) -> (usize, u64) {
        let n = (a as u32)
            .wrapping_mul(0x9E37_79B1)
            .wrapping_add(b as u32)
            .wrapping_mul(0x85EB_CA6B)
            >> 17;
        ((n >> 6) as usize, 1 << (n & 63))
    }
}

/// A character in lower case, with one form of the Greek letter that has two.
fn small(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase().map(|c| if c == 'ς' { 'σ' } else { c })
}

/// What a sentence needs of a place that has it: see [`Unit::needs`].
pub(super) struct Needs {
    /// How words start, and whether the sentence is not there without that word.
    starts: Vec<([char; 2], bool)>,
    counted: usize,
}

impl Needs {
    /// Whether a place with these pairs may have the sentence. When not, it does not.
    pub fn may_be_in(&self, pairs: &Pairs) -> bool {
        let mut open = 0;
        for (start, firm) in &self.starts {
            if !pairs.has(*start) {
                open += 1;
                if *firm || open * 4 > self.counted {
                    return false;
                }
            }
        }
        true
    }
}

/// How much of the shorter of two sentences is in the other, more for more words. The pool is that of
/// the second sentence alone.
pub(super) fn overlap(a: &Unit, b: &Unit, pool: &Pool) -> f64 {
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

/// A line that a plan writes, as a place for the sentences of a text.
pub(super) struct Line {
    pub said: Pool,
    /// The words of the document and the headings it stands under.
    pub over: Pool,
    pub document: usize,
    pub heading: bool,
    /// It only lists links, as for what is in a folder.
    pub lists_links: bool,
}

/// For each sentence, which line it is in, and which part of its words is there. A word that few lines have
/// tells more than one that many have. `None` when what a line shares with the sentence may be there by
/// chance.
pub(super) fn nearest(given: &[Unit], lines: &[Line]) -> Vec<Option<(f64, usize)>> {
    let shared: Vec<Vec<Share>> = given.iter().map(|unit| shares(unit, lines)).collect();
    let best = |of: &dyn Fn(usize) -> f64| {
        (0..lines.len())
            .filter(|i| of(*i) > 0.0)
            .max_by(|a, b| of(*a).total_cmp(&of(*b)).then(b.cmp(a)))
    };
    let alone: Vec<Option<usize>> = shared.iter().map(|s| best(&|i| s[i].share)).collect();
    // What stands in one line of the text is about one thing, and mostly goes to one place.
    let beside = |n: usize, i: usize| {
        let mut near = 0.0;
        for other in [n.checked_sub(1), Some(n + 1)].into_iter().flatten() {
            let Some(Some(at)) = alone.get(other) else {
                continue;
            };
            if given[other].line != given[n].line || shared[other][*at].share < SURE {
                continue;
            }
            near += if *at == i {
                0.06
            } else if lines[*at].document == lines[i].document {
                0.03
            } else {
                0.0
            };
        }
        near
    };
    (0..given.len())
        .map(|n| {
            let of = &shared[n];
            let i = best(&|i| match of[i].share {
                s if s > 0.0 => s + beside(n, i),
                s => s,
            })?;
            // It may be there for another reason, unless what stands beside it went there too.
            let told = !of[i].by_chance || of[i].exact && beside(n, i) > 0.0;
            (of[i].share >= SURE && told).then_some((of[i].part, i))
        })
        .collect()
}

/// What a line has of a sentence.
struct Share {
    /// How much of what it says.
    share: f64,
    /// Which part of its words, with those of the document and the headings.
    part: f64,
    /// All that the line itself has is one word that other lines have too, or words that are easily others.
    by_chance: bool,
    /// One of its words is there in the same form, or in Korean with another ending.
    exact: bool,
}

/// What each line has of a sentence.
fn shares(unit: &Unit, lines: &[Line]) -> Vec<Share> {
    let mut all = 0.0;
    let mut counted = 0;
    let mut own = vec![0.0; lines.len()];
    let mut over = vec![0.0; lines.len()];
    let mut words = vec![0; lines.len()];
    let mut said = vec![0; lines.len()];
    let mut exact = vec![false; lines.len()];
    let mut telling = vec![false; lines.len()];
    // `2) ` counts the items of a note.
    let marks = unit.text.trim_start_matches(|c: char| c.is_ascii_digit());
    let skip = usize::from(marks.len() < unit.text.len() && marks.starts_with(')'));
    for (n, word) in unit.words.iter().enumerate().skip(skip) {
        let has: Vec<bool> = lines.iter().map(|l| l.said.has(word)).collect();
        let above: Vec<bool> = lines
            .iter()
            .map(|l| l.over.has(word) || l.over.has_part(word))
            .collect();
        let users = has.iter().zip(&above).filter(|(a, b)| **a || **b).count();
        let kind = match word {
            // Tells between lines that are as good.
            w if w.light => 0.1,
            w if w.name || w.kind == Kind::Number => 1.5,
            // One syllable is easily another word.
            w if w.kind == Kind::Paired && one_syllable(&w.form) => 0.7,
            _ => 1.0,
        };
        let rare = match users {
            // Said in another way, wherever it is.
            0 => 1.0,
            n => (1.0 + lines.len() as f64 / n as f64).ln(),
        };
        let weight = kind * rare;
        if !word.light {
            all += weight;
            counted += 1;
        }
        let dated = unit.dates.iter().any(|(_, at)| *at == n);
        for i in 0..lines.len() {
            // 30 minutes are not the 30th of June.
            let part = if lines[i].said.is_day(word) && !dated {
                0.4
            } else {
                1.0
            };
            own[i] += if has[i] { part * weight } else { 0.0 };
            words[i] += i32::from(!word.light && (has[i] || above[i]));
            // Many lines have the day of a note, and what it is called is nothing of its own.
            said[i] += i32::from(!word.light && has[i] && !dated && !calls_a_note(word));
            // Korean words that say little by themselves are long enough to tell a line that stands beside.
            exact[i] |= has[i]
                && match word.kind {
                    Kind::Paired => !word.light || word.form.chars().count() > 2,
                    _ => !word.light && lines[i].said.is(word.kind, &word.form),
                };
            if !word.light && has[i] {
                let it = &lines[i].said;
                telling[i] |= users == 1 && !lines[i].lists_links && it.has_for_sure(word);
            }
            over[i] += match (has[i], above[i]) {
                (true, true) => 0.15 * weight,
                (false, true) => 0.6 * weight,
                _ => 0.0,
            };
        }
    }
    let share = |i: usize| match own[i] {
        // Only words that say nothing by themselves.
        n if n < 0.4 || words[i] == 0 => 0.0,
        // One word of many, however few lines have it.
        _ if words[i] * 4 < counted => 0.0,
        // A heading only says what comes under it.
        n if lines[i].heading => 0.85 * n / all,
        // Of two that have the same, the one that says less besides.
        n => (n + over[i]) / all + 0.1 * n / (all + lines[i].said.size()),
    };
    (0..lines.len())
        .map(|i| Share {
            share: share(i),
            part: f64::from(words[i]) / f64::from(counted.max(1)),
            exact: exact[i],
            by_chance: !telling[i] && (said[i] < 2 || said[i] == 2 && !exact[i]),
        })
        .collect()
}

impl Pool {
    pub fn of<'a>(units: impl Iterator<Item = &'a Unit>) -> Pool {
        let mut pool = Pool {
            exact: Default::default(),
            starts: HashMap::new(),
            pairs: HashSet::new(),
            texts: Vec::new(),
            joined: OnceCell::new(),
            dates: HashSet::new(),
            days: HashSet::new(),
            evening: false,
            hours: HashSet::new(),
            either: HashSet::new(),
            alike: [HashSet::new(), HashSet::new()],
        };
        let mut all = Vec::new();
        let mut plain = HashSet::new();
        for unit in units {
            for (i, word) in unit.words.iter().enumerate() {
                if unit.dates.iter().any(|(_, at)| *at == i) {
                    pool.days.insert(word.form.clone());
                } else if word.kind == Kind::Number {
                    plain.insert(&word.form);
                }
            }
            pool.texts.push(unit.text.clone());
            pool.dates.extend(unit.dates.iter().map(|(d, _)| d.clone()));
            pool.dates.extend(unit.maybe_dates.iter().cloned());
            pool.either.extend(hours_of_twelve(&unit.words));
            all.extend(&unit.words);
        }
        pool.days.retain(|n| !plain.contains(n));
        for word in all {
            if pool.is(word.kind, &word.form) {
                continue;
            }
            pool.exact[word.kind as usize].insert(word.form.clone());
            if word.kind == Kind::Number {
                pool.hours.extend(hour_of(&word.form).map(|t| t.0));
            }
            for n in spelled(word) {
                pool.exact[Kind::Number as usize].insert(n);
            }
            match word.kind {
                Kind::Paired => pool.alike[0].extend(alike::of_korean(&word.form)),
                Kind::Letters => pool.alike[1].extend(alike::of_english(&word.form)),
                Kind::Number => {}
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

    fn has_title(&self, title: &str) -> bool {
        let all = || self.texts.iter().map(|t| joined(t)).collect::<Vec<_>>();
        self.joined
            .get_or_init(all)
            .iter()
            .any(|j| j.contains(title))
    }

    fn is_day(&self, word: &Word) -> bool {
        word.kind == Kind::Number && self.days.contains(&word.form)
    }

    /// Whether a word that is there is not easily another one: as it is, and no small number.
    fn has_for_sure(&self, word: &Word) -> bool {
        match word.kind {
            Kind::Number => word.form.len() > 1 && self.is(word.kind, &word.form),
            Kind::Letters => self.is(word.kind, &word.form),
            Kind::Paired => word.form.chars().count() > 1,
        }
    }

    /// How many words are there.
    fn size(&self) -> f64 {
        self.exact.iter().map(HashSet::len).sum::<usize>() as f64
    }

    /// Whether a word is joined to one that is there: 주차 and 무료주차.
    fn has_part(&self, word: &Word) -> bool {
        let joined = |form: &String| form.chars().count() > 1 && word.form.contains(form);
        word.kind == Kind::Paired && self.exact[Kind::Paired as usize].iter().any(joined)
    }

    /// Whether a word of a kind is there as it is.
    fn is(&self, kind: Kind, form: &str) -> bool {
        self.exact[kind as usize].contains(form)
    }

    /// Whether a Korean number word is there as a number.
    fn has_number(&self, word: &str) -> bool {
        korean_number(word)
            .is_some_and(|n| self.is(Kind::Number, &n.to_string()) || self.has_hour(n))
    }

    /// Whether an hour is there as one after noon: three, and 15:00.
    fn has_hour(&self, n: u32) -> bool {
        (1..12).contains(&n) && self.hours.contains(&(n + 12))
    }

    /// Whether a word is there, in Korean with whatever ending.
    fn says(&self, word: &str) -> bool {
        self.is(Kind::Letters, word)
            || word.chars().next().is_some_and(|c| {
                let all = self.starts.get(&c).into_iter().flatten();
                is_paired(c) && all.into_iter().any(|w| w.starts_with(word))
            })
    }

    fn has(&self, word: &Word) -> bool {
        if self.is(word.kind, &word.form) {
            return true;
        }
        match word.kind {
            Kind::Number => {
                let there = |n: u32| self.is(Kind::Number, &n.to_string());
                if let Some((hour, minutes)) = hour_of(&word.form) {
                    let other = if hour > 12 { hour - 12 } else { hour + 12 };
                    return (there(hour) || there(other)) && (minutes == 0 || there(minutes));
                }
                let Ok(n) = word.form.parse::<u32>() else {
                    return false;
                };
                // 0명, `nobody came`
                if n == 0 {
                    return ["없", "영하", "no", "none", "nobody", "zero"]
                        .iter()
                        .any(|w| self.says(w));
                }
                (13..24).contains(&n) && self.evening && there(n - 12)
                    || n > 12 && self.either.contains(&(n - 12))
                    || (1..12).contains(&n) && there(n + 12)
            }
            Kind::Letters => {
                if let Some(n) = number_word(&word.form) {
                    if self.is(Kind::Number, &n.to_string()) || self.has_hour(n) {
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
                    || !word.name
                        && alike::of_english(&word.form)
                            .iter()
                            .any(|g| self.alike[1].contains(g))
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
                let days = days_of(&word.form);
                if !days.is_empty() && days.iter().all(|d| self.is(Kind::Number, d)) {
                    return true;
                }
                if alike::of_korean(&word.form)
                    .iter()
                    .any(|g| self.alike[0].contains(g))
                {
                    return true;
                }
                let bare = one_syllable(&word.form);
                bare && self
                    .starts
                    .get(&chars[0])
                    .is_some_and(|others| others.iter().any(|other| one_syllable(other)))
            }
        }
    }
}

/// The days of the week that a Korean word is made of: 월수금, 화목은.
fn days_of(word: &str) -> Vec<String> {
    let days: Vec<usize> = word.chars().map_while(day_of_week).collect();
    let rest: String = word.chars().skip(days.len()).collect();
    let in_order = days.len() > 1 && days.windows(2).all(|d| d[0] < d[1]);
    if !in_order || !(rest.is_empty() || is_particle(&rest)) {
        return Vec::new();
    }
    days.into_iter().map(day_form).collect()
}

/// The hours a sentence says of twelve, unless they are in the morning.
fn hours_of_twelve(words: &[Word]) -> Vec<u32> {
    let hour = |rest: &str| {
        let rest = rest.strip_prefix('시');
        rest.is_some_and(|r| r.is_empty() || is_particle(r) || r.starts_with(['반', '쯤']))
    };
    let mut out = Vec::new();
    for (i, word) in words.iter().enumerate() {
        let n = match word.kind {
            Kind::Number => word.form.parse().ok(),
            Kind::Paired => korean_number(&word.form),
            Kind::Letters => None,
        };
        let after = words.get(i + 1).is_some_and(|w| hour(&w.raw));
        // 열시에
        let within = || {
            let mut rest = word.raw.char_indices().map(|(at, _)| &word.raw[at..]);
            word.kind == Kind::Paired && rest.any(hour)
        };
        let morning = i > 0
            && ["오전", "아침", "새벽"]
                .iter()
                .any(|m| words[i - 1].raw.starts_with(m));
        if let Some(n) = n.filter(|n| (1..12).contains(n)) {
            if !morning && (after || within()) {
                out.push(n);
            }
        }
    }
    out
}

/// The numbers a word stands for besides itself.
fn spelled(word: &Word) -> Vec<String> {
    let n = match word.kind {
        Kind::Letters => number_word(&word.form),
        Kind::Paired => korean_number(&word.form),
        Kind::Number => {
            return hour_of(&word.form).map_or(Vec::new(), |(hour, minutes)| {
                let minutes = (minutes > 0).then(|| minutes.to_string());
                std::iter::once(hour.to_string()).chain(minutes).collect()
            })
        }
    };
    // `sat` in a hasty note may be the day.
    let day = match word.form.as_str() {
        "sat" => Some("day saturday"),
        "sun" => Some("day sunday"),
        "wed" => Some("day wednesday"),
        // 50%
        "half" | "절반" | "반" => Some("50"),
        _ => None,
    };
    let days = match word.kind {
        Kind::Paired => days_of(&word.form),
        _ => Vec::new(),
    };
    n.map(|n| n.to_string())
        .into_iter()
        .chain(day.map(str::to_string))
        .chain(days)
        .collect()
}

/// The hour and the minutes of a number written as a time: 10.15, which 10:15 is read as too.
fn hour_of(form: &str) -> Option<(u32, u32)> {
    let (hour, minutes) = form.split_once('.')?;
    let (hour, minutes) = (
        hour.parse().ok()?,
        minutes.parse().ok().filter(|_| minutes.len() == 2)?,
    );
    (hour <= 24 && minutes < 60).then_some((hour, minutes))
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
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" | "quarter" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        "twenty" => 20,
        "thirty" | "half" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        "hundred" => 100,
        "dozen" | "noon" => 12,
        _ => return None,
    })
}

fn korean_number(word: &str) -> Option<u32> {
    const WORDS: [(&str, u32); 32] = [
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
        ("마흔", 40),
        ("쉰", 50),
        ("예순", 60),
        ("반", 30),
        ("하루", 1),
        ("이틀", 2),
        ("사흘", 3),
        ("나흘", 4),
        ("닷새", 5),
        ("엿새", 6),
        ("이레", 7),
        ("여드레", 8),
        ("아흐레", 9),
        ("보름", 15),
    ];
    // 백열두
    if let Some(rest) = word.strip_prefix('백') {
        let native = ["열", "스물", "스무", "서른", "마흔", "쉰", "예순"];
        if native.iter().any(|w| rest.starts_with(w)) {
            return korean_number(rest).map(|n| 100 + n);
        }
    }
    let find = |word: &str| WORDS.iter().find(|(w, _)| word.starts_with(w));
    // 열두, 스물다섯
    let tens = [
        ("열", 10),
        ("스물", 20),
        ("서른", 30),
        ("마흔", 40),
        ("쉰", 50),
        ("예순", 60),
    ];
    if let Some((rest, n)) = tens
        .iter()
        .find_map(|(w, n)| Some((word.strip_prefix(w)?, *n)))
    {
        return Some(n + find(rest).filter(|(_, n)| *n < 10).map_or(0, |(_, n)| *n));
    }
    find(word).map(|(_, n)| *n)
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

fn calls_a_note(word: &Word) -> bool {
    let form = word.form.as_str();
    ENGLISH_NOTES.contains(&form) || KOREAN_NOTES.iter().any(|n| form.starts_with(n))
}

/// The sentences of a text that was handed in.
pub(super) fn units_of_text(text: &str) -> Vec<Unit> {
    let mut units = units_of_document(text);
    // In a conversation, who says a line is not what is said: `Ana: are we done?`
    let speaker = |unit: &Unit| {
        let (label, _) = unit.text.split_once(':')?;
        let label = label.trim_end();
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
        let number =
            |w: &Word| w.kind == Kind::Number && w.raw.starts_with(|c: char| c.is_ascii_digit());
        u.words.len() <= 7 && u.words.iter().any(calls_a_note) && !u.words.iter().any(number)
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
    units_of_lines(text, skip, &headings)
}

/// The sentences of a piece of a document that has no heading and no front matter.
pub(super) fn units_of_block(text: &str) -> Vec<Unit> {
    units_of_lines(text, 0, &HashSet::new())
}

fn units_of_lines(text: &str, skip: usize, headings: &HashSet<usize>) -> Vec<Unit> {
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
                maybe_dates: maybe_dates(sentence, &words),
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
        maybe_dates: Vec::new(),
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
        // `1.3 ` counts them in a list of lists.
        if let Some((n, item)) = next.split_once(' ') {
            let mut parts = n.split('.');
            let counts = |p: &str| (1..=2).contains(&p.len()) && p.parse::<u32>().is_ok();
            if n.contains('.') && parts.all(counts) && item.starts_with(char::is_uppercase) {
                rest = item;
                continue;
            }
        }
        // `3. ` counts the items of a list.
        let digits = next.len() - next.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let item = next[digits..].strip_prefix(". ");
        let next = match item.or_else(|| next[digits..].strip_prefix(") ")) {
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
        let counts = c == '.'
            && (line[from..i].trim().chars().all(|c| c.is_ascii_digit())
                || is_short_for_a_word(&line[from..i], &line[i + 1..]));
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

/// `no. 6`, `p. 12`: a stop that makes a word short where a number follows ends nothing.
fn is_short_for_a_word(before: &str, after: &str) -> bool {
    const SHORT: [&str; 14] = [
        "no", "nos", "nr", "p", "pp", "vol", "ch", "fig", "art", "sec", "ca", "approx", "ver",
        "ext",
    ];
    let last = before
        .rsplit(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default();
    after.trim_start().starts_with(|c: char| c.is_ascii_digit())
        && SHORT.iter().any(|s| s.eq_ignore_ascii_case(last))
}

fn only_links(sentence: &str) -> bool {
    let between = between_links(sentence);
    between != sentence && !between.chars().any(char::is_alphanumeric)
}

/// A sentence without its links.
fn between_links(sentence: &str) -> String {
    let mut rest = sentence;
    let mut between = String::new();
    while let Some(open) = rest.find("[[") {
        let Some(close) = rest[open..].find("]]") else {
            break;
        };
        between.push_str(&rest[..open]);
        rest = &rest[open + close + 2..];
    }
    between.push_str(rest);
    between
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
    let is_year = |w: &Word| {
        w.kind == Kind::Number && w.raw.len() == 4 && w.raw.chars().all(|c| c.is_ascii_digit())
    };
    let mut out = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let next = |n: usize| words.get(i + n);
        match (next(1), next(2), next(3)) {
            // 20 December, December 20
            (Some(m), ..) if digits(w) && month(m) => {
                out.push((format!("{}-{}", m.form, w.form), i))
            }
            // but not the 60 of `3 October, 60 tickets`
            (Some(d), ..) if month(w) && digits(d) && d.at.0 == w.at.1 + 1 => {
                out.push((format!("{}-{}", w.form, d.form), i + 1))
            }
            // 12월 20일
            (Some(m), Some(d), Some(e))
                if digits(w) && m.raw.starts_with('월') && digits(d) && e.raw.starts_with('일') =>
            {
                out.push((format!("{}-{}", w.form, d.form), i + 2));
            }
            // 2026-12-20
            (Some(m), Some(d), _) if is_year(w) && digits(m) && digits(d) => {
                out.push((format!("{}-{}", m.form, d.form), i + 2));
            }
            _ => {}
        }
    }
    out
}

/// Each `1/14` of a Korean sentence, as `1-14`.
fn maybe_dates(sentence: &str, words: &[Word]) -> Vec<String> {
    let chars: Vec<char> = nfc(sentence).chars().collect();
    if !chars.iter().any(|c| is_paired(*c)) {
        return Vec::new();
    }
    let number = |w: &Word, most: u32| {
        let n: Option<u32> = w.form.parse().ok();
        n.filter(|n| w.kind == Kind::Number && (1..=most).contains(n))
    };
    let mut out = Vec::new();
    for pair in words.windows(2) {
        let joined = pair[1].at.0 == pair[0].at.1 + 1 && chars[pair[0].at.1] == '/';
        if let (true, Some(m), Some(d)) = (joined, number(&pair[0], 12), number(&pair[1], 31)) {
            out.push(format!("{m}-{d}"));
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
    // 2만 오천 원
    if let Some((more, at)) = end.and_then(|_| in_korean_words(chars, i, below)) {
        end = Some((sum + more, at));
    }
    end
}

/// What is counted in Korean, as it follows a number written in words.
const COUNTED: [&str; 45] = [
    "켤레",
    "그릇",
    "송이",
    "포기",
    "그루",
    "인분",
    "잔",
    "원",
    "명",
    "개월",
    "개",
    "분",
    "시간",
    "일",
    "월",
    "년",
    "번",
    "권",
    "장",
    "마리",
    "킬로",
    "그램",
    "미터",
    "센티",
    "리터",
    "퍼센트",
    "프로",
    "도",
    "살",
    "대",
    "곳",
    "회",
    "층",
    "주",
    "판",
    "병",
    "상자",
    "묶음",
    "줄",
    "칸",
    "건",
    "쪽",
    "페이지",
    "평",
    "박",
];

/// Whether something counted stands here, by itself or after a space. One syllable that is a number, as
/// 천 and 만 are, is easily another word: 천장, 만일.
fn counts_something(rest: &[char], single: bool) -> bool {
    let joined = rest.first().is_some_and(|c| is_paired(*c));
    let rest = match rest {
        [' ', rest @ ..] => rest,
        rest => rest,
    };
    let word: String = rest.iter().take_while(|c| is_paired(**c)).collect();
    if word.is_empty() {
        return !single && rest.first().is_some_and(char::is_ascii_alphabetic);
    }
    let ends = |tail: &str| {
        let tail = ["마다", "씩", "가량", "정도", "이내"]
            .iter()
            .find_map(|w| tail.strip_prefix(w))
            .unwrap_or(tail);
        tail.is_empty() || is_particle(tail) || ["이상", "이하", "전", "뒤", "후"].contains(&tail)
    };
    COUNTED.iter().any(|unit| {
        let money_or_people = matches!(*unit, "원" | "명");
        word.strip_prefix(unit).is_some_and(|tail| {
            if single {
                money_or_people && ends(tail)
                    || !joined
                        && matches!(
                            *unit,
                            "개" | "권"
                                | "마리"
                                | "장"
                                | "분"
                                | "그램"
                                | "미터"
                                | "킬로"
                                | "리터"
                                | "일"
                        )
                        && ends(tail)
            } else {
                money_or_people || ends(tail)
            }
        })
    })
}

/// The number that starts here in Korean words, below a bound, and where it ends: 천오백 원, 만 이천 원.
fn in_korean_words(chars: &[char], start: usize, bound: u64) -> Option<(u64, usize)> {
    let (mut sum, mut section, mut digit) = (0, 0, None);
    let (mut great, mut small) = (u64::MAX, u64::MAX);
    let mut end = None;
    let mut units = 0;
    let mut i = start;
    while let Some(c) = chars.get(i) {
        let unit = match c {
            '십' => 10,
            '백' => 100,
            '천' => 1_000,
            '만' => 10_000,
            ' ' if i > start && digit.is_none() => {
                i += 1;
                continue;
            }
            _ => {
                let Some(n) = "일이삼사오육칠팔구".chars().position(|d| d == *c) else {
                    break;
                };
                if digit.replace(n as u64 + 1).is_some() {
                    break;
                }
                0
            }
        };
        i += 1;
        units += usize::from(unit > 0);
        match unit {
            0 => {}
            10_000 if great > unit => {
                section += digit.take().unwrap_or(0);
                sum += section.max(1) * unit;
                (section, great, small) = (0, unit, u64::MAX);
            }
            10..=1_000 if small > unit => {
                section += digit.take().unwrap_or(1) * unit;
                small = unit;
            }
            _ => break,
        }
        let all = sum + section + digit.unwrap_or(0);
        let told = sum + section > 0;
        // 만 오천: two of them are a number whatever follows.
        let two = units >= 2 && !chars.get(i).is_some_and(|c| is_paired(*c)) && digit.is_none();
        if told && all < bound && (two || counts_something(&chars[i..], i - start == 1)) {
            end = Some((all, i));
        }
    }
    end
}

/// What is written right after a number.
const UNITS: [&str; 10] = ["kg", "g", "mg", "km", "m", "cm", "mm", "l", "ml", "gsm"];

/// What a part of a Korean sentence ends with.
const ENDS: [&str; 5] = ["고", "지만", "는데", "은데", "니까"];

/// Whether the colon here stands in a time: 10:15, and not 1:200 or 10:15:30.
fn is_time(chars: &[char], start: usize, colon: usize) -> bool {
    let digits = |from: usize| {
        chars[from..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    (1..=2).contains(&(colon - start))
        && digits(start) == colon - start
        && digits(colon + 1) == 2
        && chars.get(colon + 3) != Some(&':')
        && (start == 0 || chars[start - 1] != ':')
}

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
    // Where a number written in words ends.
    let mut counted = 0;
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
                        || c == ':' && is_time(&chars, start, i)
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
        let sum = match kind {
            Kind::Number => in_myriads(&chars, start),
            Kind::Paired if start == 0 || !chars[start - 1].is_alphanumeric() => {
                in_korean_words(&chars, start, u64::MAX)
            }
            _ => None,
        };
        if let Some((sum, end)) = sum {
            i = end;
            counted = end;
            let mut w = word(Kind::Number, sum.to_string(), false);
            w.raw = chars[start..i].iter().collect();
            w.part = part;
            w.at = (start, i);
            out.push(w);
            continue;
        }
        let ends = kind == Kind::Paired
            && raw.chars().count() > 1
            && ENDS.iter().any(|e| raw.ends_with(e));
        let mut w = word(kind, raw, opening && !mixed);
        w.part = part;
        w.at = (start, i);
        // 6개월, 95분인데: what is counted, joined to its number.
        let joined = start > 0 && (chars[start - 1].is_ascii_digit() || start == counted);
        if kind == Kind::Paired && joined && !w.name {
            w.light = w.kind != Kind::Number;
        }
        // 42kg: how it is counted, where another writes 킬로.
        if kind == Kind::Letters && joined && UNITS.contains(&w.form.as_str()) {
            w.light = true;
            w.name = false;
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
    // 금·토만: days beside each other.
    let single = |w: &Word| {
        let mut rest = w.raw.chars();
        let day = rest.next().and_then(day_of_week)?;
        (w.kind == Kind::Paired && (rest.as_str().is_empty() || is_particle(rest.as_str())))
            .then_some(day)
    };
    let beside = |a: &Word, b: &Word| {
        let between: String = chars[a.at.1..b.at.0].iter().collect();
        // 화, 금 and 월 목 are no sentence's words where each is one syllable and nothing more.
        let bare = |w: &Word| w.raw.chars().count() == 1;
        ["·", "/", ",", "ㆍ"].contains(&between.as_str())
            || bare(a) && bare(b) && [", ", " "].contains(&between.as_str())
    };
    for i in 1..out.len() {
        let (a, b) = (single(&out[i - 1]), single(&out[i]));
        // The one before may be a day already.
        let first = a.is_some() || out[i - 1].form.starts_with("day ");
        if let (true, true, Some(b)) = (first, beside(&out[i - 1], &out[i]), b) {
            for (at, day) in [(i - 1, a), (i, Some(b))] {
                if let Some(day) = day {
                    out[at].kind = Kind::Number;
                    out[at].form = day_form(day);
                    out[at].light = false;
                }
            }
        }
    }
    titles.retain(|(_, at)| *at < out.len());
    Words { words: out, titles }
}

fn word(kind: Kind, raw: String, opening: bool) -> Word {
    let lower = raw.to_lowercase().replace('’', "'");
    match kind {
        Kind::Number => {
            let plain = raw.replace(',', "").replace(':', ".");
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
                at: (0, 0),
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
                    at: (0, 0),
                };
            }
            let light = is_light_english(&form) || form.chars().count() < 2;
            let capital = raw.chars().next().is_some_and(char::is_uppercase);
            Word {
                kind,
                light,
                name: !light && capital && !opening,
                part: 0,
                at: (0, 0),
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
                    at: (0, 0),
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
                at: (0, 0),
                form,
                raw,
            }
        }
    }
}

const DAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// A day of the week or a month, in one spelling.
fn calendar(form: &str, raw: &str) -> Option<String> {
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
            || matches!((form, full), ("weds", "wednesday"))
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
    let day = day_of_week(*first)?;
    let named = matches!(chars.get(1..3), Some(['요', '일'])) || chars.get(1) == Some(&'욜');
    named.then(|| day_form(day))
}

fn day_of_week(c: char) -> Option<usize> {
    "월화수목금토일".chars().position(|d| d == c)
}

fn day_form(day: usize) -> String {
    format!("day {}", DAYS[day])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_that_has_a_sentence_is_never_passed_over() {
        let texts = [
            "The fee went from 3만원 to 35,000 on 4 March, Ana says.",
            "Fee is 30000 won, raised in march by ana",
            "Adjusted the closing time; doors close at 19:00",
            "adjusts closing, door closes 7 pm",
            "여섯 명이 흙을 만졌고 물주기는 화요일로 옮겼다.",
            "6명이 흙에서 물주기를 화요일에 했다",
            "ÉCOLE ouverte, ΟΔΟΣ 48",
            "école ouvertes οδός 48",
            "《느린 정원》 48쪽을 다 읽었다",
            "느린정원 48쪽 읽음",
            "twelve chairs and 12 lamps, half left",
            "12 chair, 30 lamp",
        ];
        let mut there = 0;
        for a in texts {
            for b in texts {
                let units = units_of_block(b);
                let pool = Pool::of(units.iter());
                for unit in units_of_text(a) {
                    let found = unit.is_there(&pool);
                    there += usize::from(found);
                    assert!(!found || unit.needs().may_be_in(&Pairs::of(b)), "{a} / {b}");
                }
            }
        }
        assert!(there > texts.len(), "{there}");
    }
}
