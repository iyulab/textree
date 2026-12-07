//! The terms two texts are compared by.
//!
//! * A run of letters and digits is one term, in lower case, normalization form C, with an
//!   English plural ending taken off.
//! * Hangul, Han and kana are written without spaces between words, or with endings joined to
//!   them, so a run of them is cut into pairs of characters that overlap. The first character of a run is also a term of its own kind,
//!   so a word of one character is found where it starts a run.

use std::collections::BTreeSet;

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::{is_nfc_quick, IsNormalized};

use crate::path::{fold, nfc};

/// A term and where it was read from (byte offsets into the text as given).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Term {
    pub term: String,
    pub start: usize,
    pub end: usize,
    /// The first character of a run, not a pair.
    pub opening: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Paired,
    Other,
}

fn class(c: char) -> Class {
    match c as u32 {
        0x1100..=0x11FF | 0x3130..=0x318F | 0xA960..=0xA97F | 0xAC00..=0xD7FF => Class::Paired,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => Class::Paired,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF => Class::Paired,
        _ if c.is_alphanumeric() => Class::Word,
        _ => Class::Other,
    }
}

/// Whether a character belongs to a script that [`terms`] cuts into pairs.
pub(super) fn is_paired(c: char) -> bool {
    class(c) == Class::Paired
}

/// Characters of a piece in normalization form C, each with the bytes it came from.
fn composed(text: &str, start: usize, end: usize) -> Vec<(char, usize, usize)> {
    let piece = &text[start..end];
    if is_nfc_quick(piece.chars()) == IsNormalized::Yes {
        return piece
            .char_indices()
            .map(|(i, c)| (c, start + i, start + i + c.len_utf8()))
            .collect();
    }
    let mut out: Vec<(char, usize, usize)> = Vec::new();
    let mut from = 0;
    let mut cuts: Vec<usize> = piece
        .char_indices()
        .filter(|(_, c)| !continues(*c))
        .map(|(i, _)| i)
        .collect();
    cuts.push(piece.len());
    for cut in cuts {
        if cut > from {
            for c in nfc(&piece[from..cut]).chars() {
                out.push((c, start + from, start + cut));
            }
        }
        from = cut;
    }
    out
}

/// Whether a character is written onto the one before it: a combining mark, or a medial or final
/// Hangul letter of a decomposed syllable.
pub(super) fn continues(c: char) -> bool {
    is_combining_mark(c) || matches!(c as u32, 0x1160..=0x11FF)
}

/// Every term of a text, in order.
pub(super) fn terms(text: &str) -> Vec<Term> {
    let mut out = Vec::new();
    let mut run: Option<(Class, usize)> = None;
    let close = |run: &mut Option<(Class, usize)>, end: usize, out: &mut Vec<Term>| {
        if let Some((kind, start)) = run.take() {
            push_run(text, kind, start, end, out);
        }
    };
    for (i, c) in text.char_indices() {
        let kind = match (&run, continues(c)) {
            (Some((kind, _)), true) => *kind,
            _ => class(c),
        };
        if run.as_ref().is_some_and(|(k, _)| *k != kind) {
            close(&mut run, i, &mut out);
        }
        if kind != Class::Other && run.is_none() {
            run = Some((kind, i));
        }
    }
    close(&mut run, text.len(), &mut out);
    out
}

fn push_run(text: &str, kind: Class, start: usize, end: usize, out: &mut Vec<Term>) {
    if kind == Class::Word {
        out.push(Term {
            term: singular(fold(&text[start..end])),
            start,
            end,
            opening: false,
        });
        return;
    }
    let chars = composed(text, start, end);
    if let Some((c, s, e)) = chars.first() {
        out.push(Term {
            term: c.to_string(),
            start: *s,
            end: *e,
            opening: true,
        });
    }
    for pair in chars.windows(2) {
        out.push(Term {
            term: [pair[0].0, pair[1].0].iter().collect(),
            start: pair[0].1,
            end: pair[1].2,
            opening: false,
        });
    }
}

/// English plurals: `stories` → `story`, `notes` → `note`; `glass` and `bus` stay.
fn singular(word: String) -> String {
    let n = word.len();
    if n < 4 || !word.is_ascii() || !word.ends_with('s') {
        return word;
    }
    if word.ends_with("ies") && n > 4 {
        return format!("{}y", &word[..n - 3]);
    }
    if word.ends_with("ss") || word.ends_with("us") || word.ends_with("is") {
        return word;
    }
    word[..n - 1].to_string()
}

/// The distinct terms to look for. The first character of a run counts only when it is the whole
/// run: otherwise the pairs say more.
pub(super) fn wanted(text: &str) -> BTreeSet<String> {
    let all = terms(text);
    let mut out = BTreeSet::new();
    for (i, t) in all.iter().enumerate() {
        let alone = !all
            .get(i + 1)
            .is_some_and(|next| !next.opening && next.start == t.start && t.opening);
        if !t.opening || alone {
            out.insert(t.term.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<String> {
        wanted(text).into_iter().collect()
    }

    #[test]
    fn words_are_folded_and_plurals_meet_their_singular() {
        assert_eq!(list("Notes, NOTE; stories"), ["note", "story"]);
        assert_eq!(list("glass bus"), ["bus", "glass"]);
        assert_eq!(list("Café"), list("CAFE\u{301}"));
    }

    #[test]
    fn hangul_is_paired_in_either_normalization_form() {
        use unicode_normalization::UnicodeNormalization;
        let decomposed: String = "물주기".nfd().collect();
        assert_eq!(list("물주기"), ["물주", "주기"]);
        assert_eq!(list(&decomposed), ["물주", "주기"]);
        let spans: Vec<_> = terms(&decomposed)
            .iter()
            .map(|t| (t.start, t.end))
            .collect();
        assert_eq!(spans.last().map(|s| s.1), Some(decomposed.len()));
    }

    #[test]
    fn a_word_of_one_character_is_found_where_it_starts_a_run() {
        assert_eq!(list("물"), ["물"]);
        assert!(terms("물을 준다").iter().any(|t| t.term == "물"));
    }
}
