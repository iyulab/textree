//! Reading a document, or one section of it, a page at a time.

use serde::Serialize;

use super::sections::{self, Section};
use super::size::{self, Room};
use super::{check_room, document_path, too_small, words, LookError};
use crate::path::nfc;
use crate::port::content_version;
use crate::Snapshot;

/// What to read.
#[derive(Clone, Debug, Default)]
pub struct PageRequest {
    pub path: String,
    /// Only the section under this heading, with the sections under it.
    pub section: Option<String>,
    /// Only the section this line is in — how a section is named when its heading is not unique.
    pub line: Option<usize>,
    /// The page after an earlier one: its `next`.
    pub next: Option<String>,
    pub max_tokens: usize,
}

/// A heading of what is being read, with how much there is under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OutlineEntry {
    pub line: usize,
    pub level: u8,
    pub heading: String,
    pub size: usize,
}

/// A page. The texts of the pages, one after another, are the text that was asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub path: String,
    /// The headings that lead to the section, when only one is read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub section: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// The line the page starts on.
    pub line: usize,
    pub text: String,
    /// Estimated tokens of what comes after this page, when something does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<usize>,
    /// What to give to read on. It holds as long as the document does not change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// On the first of several pages: the headings of the whole, as many levels as fit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<OutlineEntry>,
    /// Headings the outline leaves out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_left: Option<usize>,
}

/// Where a page after the first starts: position, end of what is read, version of the document.
struct Cursor {
    at: usize,
    end: usize,
    version: String,
}

impl Cursor {
    fn write(&self) -> String {
        format!("{}-{}-{}", self.at, self.end, self.version)
    }

    fn read(text: &str) -> Option<Cursor> {
        let mut parts = text.trim().splitn(3, '-');
        Some(Cursor {
            at: parts.next()?.parse().ok()?,
            end: parts.next()?.parse().ok()?,
            version: parts.next()?.to_string(),
        })
    }
}

/// Reads a page.
pub fn read(snapshot: &Snapshot, request: &PageRequest) -> Result<Page, LookError> {
    check_room(request.max_tokens)?;
    let path = document_path(snapshot, &request.path)?;
    let (path, text, offset, reading) = snapshot.document(&path).ok_or_else(too_small)?;
    let version = content_version(text.as_bytes())
        .trim_start_matches("fnv1a64:")
        .to_string();
    let sections = sections::all(text, offset, &reading.headings);

    let ways = [
        request.section.is_some(),
        request.line.is_some(),
        request.next.is_some(),
    ];
    if ways.iter().filter(|w| **w).count() > 1 {
        return Err(LookError::Usage(
            "give one of section, line and next".to_string(),
        ));
    }
    let mut section: Option<Section> = None;
    let (start, end) = if let Some(next) = &request.next {
        let wrong = || LookError::Usage(format!("next: not a place to read on from: {next}"));
        let cursor = Cursor::read(next).ok_or_else(wrong)?;
        if cursor.version != version {
            return Err(LookError::Stale(path.to_string()));
        }
        let whole = cursor.at < cursor.end
            && text.is_char_boundary(cursor.at)
            && text.is_char_boundary(cursor.end)
            && cursor.end <= text.len();
        if !whole {
            return Err(wrong());
        }
        (cursor.at, cursor.end)
    } else {
        if let Some(heading) = &request.section {
            section = Some(
                sections::named(text, offset, &reading.headings, heading).map_err(|why| {
                    let hint = match why {
                        sections::Unnamed::Several(_) => ", or give its line",
                        sections::Unnamed::Missing => "",
                    };
                    LookError::Usage(why.in_document(path, heading) + hint)
                })?,
            );
        } else if let Some(line) = request.line {
            let lines = text.lines().count().max(1);
            if line == 0 || line > lines {
                return Err(LookError::Usage(format!(
                    "line: {path} has lines 1 to {lines}"
                )));
            }
            section = sections::at_line(&sections, line).cloned();
        }
        match &section {
            Some(s) => (s.start, s.end),
            None => (0, text.len()),
        }
    };

    let first = request.next.is_none();
    let mut tags: Vec<String> = Vec::new();
    if first && section.is_none() {
        for t in &reading.tags {
            let tag = nfc(&t.tag);
            if !tags.contains(&tag) {
                tags.push(tag);
            }
        }
    }
    let mut page = Page {
        path: path.to_string(),
        section: section.map(|s| s.trail).unwrap_or_default(),
        tags,
        line: text[..start].matches('\n').count() + 1,
        text: String::new(),
        left: None,
        next: None,
        outline: Vec::new(),
        outline_left: None,
    };
    let mut room = Room::new(request.max_tokens);
    // Everything around the text, with the largest numbers it can carry.
    let around = Page {
        left: Some(text.len()),
        next: Some(
            Cursor {
                at: text.len(),
                end: text.len(),
                version: version.clone(),
            }
            .write(),
        ),
        outline_left: Some(text.len()),
        ..page.clone()
    };
    while !room.take(&around_with(&around, &page.tags)) {
        // A document with more tags than room still has a text to read.
        if page.tags.pop().is_none() {
            return Err(too_small());
        }
    }
    if units(&text[start..end]) <= room.left() {
        page.text = text[start..end].to_string();
        return Ok(page);
    }
    if first {
        outline(&mut page, &sections, text, start, end, &mut room);
    }
    let cut = cut(&text[start..end], room.left());
    if cut == 0 {
        return Err(too_small());
    }
    let at = start + cut;
    page.text = text[start..at].to_string();
    page.left = Some(size::tokens(&text[at..end]));
    page.next = Some(Cursor { at, end, version }.write());
    Ok(page)
}

fn around_with(around: &Page, tags: &[String]) -> Page {
    Page {
        tags: tags.to_vec(),
        ..around.clone()
    }
}

fn units(text: &str) -> usize {
    text.chars().map(size::json_units).sum()
}

/// The outline of a range, down to the deepest level at which all of it takes at most a quarter
/// of the room. When that leaves fewer than two headings (one title over many chapters), the
/// first headings of the next level that do fit.
fn outline(
    page: &mut Page,
    sections: &[Section],
    text: &str,
    start: usize,
    end: usize,
    room: &mut Room,
) {
    let inside: Vec<&Section> = sections
        .iter()
        .filter(|s| s.level > 0 && s.start >= start && s.start < end)
        .collect();
    if inside.len() < 2 {
        return;
    }
    let entry = |s: &Section| OutlineEntry {
        line: s.line,
        level: s.level,
        heading: s.trail.last().cloned().unwrap_or_default(),
        size: size::tokens(&text[s.start..s.end]),
    };
    let mut levels: Vec<u8> = inside.iter().map(|s| s.level).collect();
    levels.sort_unstable();
    levels.dedup();
    let share = room.share(4).left();
    for deepest in levels.iter().rev() {
        let entries: Vec<OutlineEntry> = inside
            .iter()
            .filter(|s| s.level <= *deepest)
            .map(|s| entry(s))
            .collect();
        let cost: usize = entries.iter().map(Room::units_of).sum();
        if cost <= share {
            page.outline = entries;
            break;
        }
    }
    if page.outline.len() < 2 {
        let shallowest = levels
            .iter()
            .find(|l| inside.iter().filter(|s| s.level <= **l).count() >= 2);
        let mut part = room.share(4);
        page.outline.clear();
        for s in inside.iter().filter(|s| Some(&s.level) <= shallowest) {
            let entry = entry(s);
            if !part.take(&entry) {
                break;
            }
            page.outline.push(entry);
        }
    }
    let cost: usize = page.outline.iter().map(Room::units_of).sum();
    // The key and the brackets around them.
    room.take_units(cost + 30);
    let left = inside.len() - page.outline.len();
    page.outline_left = (left > 0).then_some(left);
}

/// How much of a text fits: up to the last blank line in the second half of what fits, else the
/// last line end there, else the last space, else between two characters.
fn cut(text: &str, room: usize) -> usize {
    let mut used = 0;
    let mut fits = 0;
    for (i, c) in text.char_indices() {
        used += size::json_units(c);
        if used > room {
            break;
        }
        fits = i + c.len_utf8();
    }
    let half = {
        let mut half = fits / 2;
        while !text.is_char_boundary(half) {
            half += 1;
        }
        half
    };
    let late = &text[half..fits];
    for mark in ["\n\n", "\n\r\n", "\n", " "] {
        if let Some(at) = late.rfind(mark) {
            return half + at + mark.len();
        }
    }
    let mut at = fits;
    while at > 0 && text[at..].chars().next().is_some_and(words::continues) {
        at -= text[..at].chars().next_back().map_or(0, char::len_utf8);
    }
    if at == 0 {
        fits
    } else {
        at
    }
}
