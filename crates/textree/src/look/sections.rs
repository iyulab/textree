//! The sections of a document, and how one is named. Reading and editing go through the same
//! rule, so a section that can be read by a name is the one an edit by that name changes.

use crate::path::{fold, nfc};
use crate::read::Heading;

/// Where a section is in the text (byte offsets into the text without a byte order mark).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Section {
    /// Where its heading line starts (0 for the text before the first heading).
    pub start: usize,
    /// Where its body starts.
    pub body: usize,
    /// The next heading of the same or a higher level, or the end of the text.
    pub end: usize,
    /// The next heading of any level: the end of the text that is the section's own.
    pub own_end: usize,
    /// The headings above it and its own, outermost first. Empty for the text before the first.
    pub trail: Vec<String>,
    pub line: usize,
    /// The level of its heading; 0 for the text before the first.
    pub level: u8,
}

/// Why a heading names no section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unnamed {
    Missing,
    Several(Vec<usize>),
}

impl Unnamed {
    pub fn in_document(&self, path: &str, heading: &str) -> String {
        match self {
            Unnamed::Missing => format!("no heading {heading:?} in {path}"),
            Unnamed::Several(lines) => {
                let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
                format!(
                    "{path} has more than one heading {heading:?} (lines {}); name one that is unique",
                    lines.join(", ")
                )
            }
        }
    }
}

/// Every section in order. Text before the first heading comes first, if it is not blank.
/// Headings inside block quotes and list items do not start sections.
pub(crate) fn all(text: &str, offset: usize, headings: &[Heading]) -> Vec<Section> {
    let headings: Vec<&Heading> = headings.iter().filter(|h| !h.nested).collect();
    let mut out = Vec::with_capacity(headings.len() + 1);
    let first = headings
        .first()
        .map_or(text.len(), |h| line_start(text, h.range.start - offset));
    if !text[..first].trim().is_empty() {
        out.push(Section {
            start: 0,
            body: 0,
            end: first,
            own_end: first,
            trail: Vec::new(),
            line: 1,
            level: 0,
        });
    }
    let mut above: Vec<(u8, String)> = Vec::new();
    for (i, h) in headings.iter().enumerate() {
        above.retain(|(level, _)| *level < h.level);
        above.push((h.level, h.text.trim().to_string()));
        let at = |next: &&Heading| line_start(text, next.range.start - offset);
        let heading_end = h.range.end - offset;
        let body = text[heading_end..]
            .find('\n')
            .map_or(text.len(), |n| heading_end + n + 1);
        let own_end = headings.get(i + 1).map_or(text.len(), at);
        let end = headings[i + 1..]
            .iter()
            .find(|next| next.level <= h.level)
            .map_or(text.len(), at);
        out.push(Section {
            start: line_start(text, h.range.start - offset),
            body,
            end: end.max(body),
            own_end: own_end.max(body),
            trail: above.iter().map(|(_, t)| t.clone()).collect(),
            line: h.line,
            level: h.level,
        });
    }
    out
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |n| n + 1)
}

/// The section under a heading, named by the heading's text: as written, else without regard to
/// case. Two headings with that text name nothing.
pub(crate) fn named(
    text: &str,
    offset: usize,
    headings: &[Heading],
    heading: &str,
) -> Result<Section, Unnamed> {
    let sections = all(text, offset, headings);
    let own = |s: &Section| s.trail.last().cloned();
    let pick = |same: &dyn Fn(&str) -> bool| -> Vec<Section> {
        sections
            .iter()
            .filter(|s| own(s).is_some_and(|t| same(&t)))
            .cloned()
            .collect()
    };
    let wanted = nfc(heading.trim());
    let mut found = pick(&|t| nfc(t) == wanted);
    if found.is_empty() {
        let folded = fold(heading.trim());
        found = pick(&|t| fold(t) == folded);
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(Unnamed::Missing),
        _ => Err(Unnamed::Several(found.iter().map(|s| s.line).collect())),
    }
}

/// The section a line is in: the last one that starts at or before it.
pub(crate) fn at_line(sections: &[Section], line: usize) -> Option<&Section> {
    sections.iter().rev().find(|s| s.line <= line)
}
