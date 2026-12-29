//! Lines of the folder that a plan says a little differently, where the text gives no reason to.
//!
//! Whoever changes one line of a section writes the others again, and a word, a quote or a rule
//! may change on the way. Such a line has nearly all of its words, so it counts neither as gone
//! nor as added.

use std::collections::{HashMap, HashSet};

use super::light::{is_light_english, is_light_korean};
use super::same_form;

/// A line that was changed, or a line without words that is not there any more.
pub(super) struct Change {
    pub line: usize,
    pub was: String,
    pub at: Option<usize>,
    pub now: Option<String>,
}

/// Two lines are one line, changed, when this part of their words is the same.
const SAME: f64 = 0.7;
/// The text is about a line when it has this part of its words.
const ABOUT: f64 = 0.25;
/// The characters to show beside what differs.
const AROUND: usize = 30;

struct Row<'a> {
    line: usize,
    text: &'a str,
    form: String,
    words: Vec<String>,
}

/// The lines of the old text that the new one has with another word or sign, though the text that
/// is filed has none of the words that differ. `elsewhere` are the lines, in one form, that the
/// plan writes in any document.
pub(super) fn changes(
    old: &str,
    new: &str,
    source: &str,
    elsewhere: &HashSet<String>,
) -> Vec<Change> {
    let (old, new) = (rows(old), rows(new));
    let (was, is) = (count(&old), count(&new));
    let left: Vec<&Row> = without(&old, &is);
    let come: Vec<&Row> = without(&new, &was);
    let mut having: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, row) in come.iter().enumerate() {
        for word in row.words.iter().collect::<HashSet<_>>() {
            having.entry(word).or_default().push(i);
        }
    }
    let mut taken = HashSet::new();
    let mut out = Vec::new();
    for row in left {
        if row.words.is_empty() {
            // A rule, or the fence of a code block.
            if !is_table_rule(&row.form) {
                out.push(Change {
                    line: row.line,
                    was: row.text.trim().to_string(),
                    at: None,
                    now: None,
                });
            }
            continue;
        }
        let mut shared: HashMap<usize, usize> = HashMap::new();
        for word in row.words.iter().collect::<HashSet<_>>() {
            for i in having.get(word.as_str()).into_iter().flatten() {
                *shared.entry(*i).or_default() += 1;
            }
        }
        // Of lines that share as much, the first.
        let best = shared
            .into_iter()
            .filter(|(i, _)| !taken.contains(i))
            .max_by_key(|(i, n)| (*n, std::cmp::Reverse(*i)))
            .map(|(i, _)| (i, come[i]));
        let Some((i, now)) = best else { continue };
        let (lost, got) = differing(&row.words, &now.words);
        let all = row.words.len() + now.words.len();
        if ((all - lost.len() - got.len()) as f64) < SAME * all as f64 {
            continue;
        }
        taken.insert(i);
        if elsewhere.contains(&row.form)
            || without_marks(row.text) == without_marks(now.text)
            || !is_unasked(row, now, &lost, &got, source)
        {
            continue;
        }
        let (was, now_text) = around(row.text.trim(), now.text.trim());
        out.push(Change {
            line: row.line,
            was,
            at: Some(now.line),
            now: Some(now_text),
        });
    }
    out
}

/// Whether the text gives no reason for the words that differ. What it tells is often put in words of
/// one's own, so a line it is about may change in any.
fn is_unasked(row: &Row, now: &Row, lost: &[&str], got: &[&str], source: &str) -> bool {
    if lost.is_empty() && got.is_empty() {
        return true;
    }
    // More was said, and all that was there still is.
    if lost.is_empty() || lost.iter().chain(got).any(|w| is_told(w, source)) {
        return false;
    }
    let tags = |row: &Row| row.form.matches(" #").count();
    if got.is_empty() && tags(now) < tags(row) {
        return true;
    }
    let weighty = |w: &&String| !is_light_english(w) && !is_light_korean(w);
    let words: Vec<_> = row.words.iter().filter(weighty).collect();
    let told = words.iter().filter(|w| is_told(w, source)).count();
    // One of words that say little, as `What is it like?`, is about nothing in the text.
    words.is_empty() || (told as f64) < ABOUT * words.len() as f64
}

/// The lines of a text in the form they are compared in.
pub(super) fn forms(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().map(same_form)
}

fn rows(text: &str) -> Vec<Row<'_>> {
    text.lines()
        .enumerate()
        .map(|(i, text)| {
            let form = same_form(text);
            let words = form
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect();
            Row {
                line: i + 1,
                text,
                form,
                words,
            }
        })
        .filter(|r| !r.form.is_empty())
        .collect()
}

fn count<'a>(rows: &'a [Row]) -> HashMap<&'a str, usize> {
    let mut all = HashMap::new();
    for row in rows {
        *all.entry(row.form.as_str()).or_default() += 1;
    }
    all
}

/// The rows that the other text does not have, or has fewer times.
fn without<'a, 'b>(rows: &'b [Row<'a>], other: &HashMap<&str, usize>) -> Vec<&'b Row<'a>> {
    let mut other = other.clone();
    rows.iter()
        .filter(|row| match other.get_mut(row.form.as_str()) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .collect()
}

/// The words that only the one line has, and those that only the other has.
fn differing<'a>(a: &'a [String], b: &'a [String]) -> (Vec<&'a str>, Vec<&'a str>) {
    let only = |a: &'a [String], b: &'a [String]| {
        let mut left: HashMap<&str, usize> = HashMap::new();
        for w in b {
            *left.entry(w).or_default() += 1;
        }
        a.iter()
            .map(String::as_str)
            .filter(|w| match left.get_mut(w) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .collect::<Vec<_>>()
    };
    (only(a, b), only(b, a))
}

/// Whether the text has this word, in some form.
fn is_told(word: &str, source: &str) -> bool {
    if is_light_english(word) || is_light_korean(word) {
        return false;
    }
    if word.chars().any(|c| c.is_ascii_digit()) || word.is_ascii() && word.len() < 4 {
        return source
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(word));
    }
    // An ending or a particle may differ.
    let n = word.chars().count();
    let stem: String = word.chars().take((n * 2).div_ceil(3).max(2)).collect();
    source.contains(&stem)
}

/// `|---|:-:|`: its width says nothing.
fn is_table_rule(form: &str) -> bool {
    form.contains('|') && form.contains('-')
}

/// A line without what may differ and say the same: spaces, the brackets of a link, and the mark or
/// number a list item starts with.
fn without_marks(line: &str) -> String {
    let line = same_form(line);
    let line = line.trim_start_matches(['-', '*', '+', ' ']);
    let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let line = match number.strip_prefix(['.', ')']) {
        Some(rest) if number.len() < line.len() => rest,
        _ => line,
    };
    line.replace("[[", "")
        .replace("]]", "")
        .split_whitespace()
        .collect()
}

/// Of two lines, the part that differs and a little beside it.
fn around(a: &str, b: &str) -> (String, String) {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let most = a.len().min(b.len()) - start;
    let end = (0..most)
        .take_while(|i| a[a.len() - 1 - i] == b[b.len() - 1 - i])
        .count();
    let cut = |text: &[char]| {
        let from = start.saturating_sub(AROUND);
        let to = (text.len() - end + AROUND).min(text.len());
        // What differs at both ends of a long line is not shown in full.
        let shown: String = text[from..to].iter().take(240).collect();
        let before = if from > 0 { "…" } else { "" };
        let after = if from + shown.chars().count() < text.len() {
            "…"
        } else {
            ""
        };
        format!("{before}{shown}{after}")
    };
    (cut(&a), cut(&b))
}
