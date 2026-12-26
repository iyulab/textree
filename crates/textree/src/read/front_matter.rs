//! The string values of a front matter block, and how text inside each kind is written.
//!
//! This is not a YAML parser. It knows enough of the block to tell a string from what looks like
//! one: `related: "[[soil]]"` is a string, `related: [[soil]]` is a list in a list.

use std::ops::Range;

/// How a string value is written, which says what has to be escaped in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quoting {
    /// Without quotes, or as a block of text (`|`, `>`): every character stands for itself.
    Plain,
    /// `'…'`: a quote is written twice.
    Single,
    /// `"…"`: a backslash escapes.
    Double,
}

impl Quoting {
    /// The text a piece of the value stands for.
    pub(crate) fn read(self, raw: &str) -> String {
        match self {
            Quoting::Plain => raw.to_string(),
            Quoting::Single => raw.replace("''", "'"),
            Quoting::Double => unescape(raw),
        }
    }

    /// How a text is written inside such a value.
    pub(crate) fn write(self, text: &str) -> String {
        match self {
            Quoting::Plain => text.to_string(),
            Quoting::Single => text.replace('\'', "''"),
            Quoting::Double => text.replace('\\', "\\\\").replace('"', "\\\""),
        }
    }
}

fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let digits = match chars.next() {
            Some('x') => 2,
            Some('u') => 4,
            Some('U') => 8,
            Some('t') => {
                out.push('\t');
                continue;
            }
            Some('n') => {
                out.push('\n');
                continue;
            }
            Some('_') => {
                out.push('\u{a0}');
                continue;
            }
            Some(other) => {
                out.push(other);
                continue;
            }
            None => break,
        };
        let code: String = chars.by_ref().take(digits).collect();
        out.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
    }
    out
}

/// Where the text of each string value sits (without its quotes), in order. `block` is the whole
/// block in `text`, with the lines that open and close it.
pub(crate) fn strings(text: &str, block: Range<usize>) -> Vec<(Range<usize>, Quoting)> {
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut at = block.start;
    for line in text[block].split_inclusive('\n') {
        lines.push(at..at + line.trim_end_matches(['\n', '\r']).len());
        at += line.len();
    }
    // The first line opens the block and the last one closes it.
    let end = match lines.last() {
        Some(last) if lines.len() > 1 && matches!(text[last.clone()].trim(), "---" | "...") => {
            last.start
        }
        _ => at,
    };
    let mut scan = Scan {
        text,
        end,
        out: Vec::new(),
    };
    let mut i = 1;
    while i < lines.len() && lines[i].start < end {
        let after = scan.line(&lines, i);
        i += 1;
        while i < lines.len() && lines[i].start < after {
            i += 1;
        }
    }
    scan.out
}

struct Scan<'a> {
    text: &'a str,
    end: usize,
    out: Vec<(Range<usize>, Quoting)>,
}

impl Scan<'_> {
    fn indent(&self, line: &Range<usize>) -> usize {
        let line = &self.text[line.clone()];
        line.len() - line.trim_start_matches(' ').len()
    }

    /// Reads the entry that starts on a line; returns where it ends.
    fn line(&mut self, lines: &[Range<usize>], i: usize) -> usize {
        let line = lines[i].clone();
        let mut at = line.start + self.indent(&line);
        // How far the lines of a value have to be indented to belong to it.
        let mut parent = self.indent(&line);
        while self.text[at..line.end].starts_with("- ") {
            parent = at - line.start;
            at += 2;
            at += self.blanks(at, line.end);
        }
        if let Some(value) = self.after_key(at, line.end) {
            parent = at - line.start;
            at = value;
        }
        loop {
            at += self.blanks(at, line.end);
            // An anchor or a tag stands before the value.
            let rest = &self.text[at..line.end];
            if !rest.starts_with(['&', '!']) {
                break;
            }
            at += rest.find([' ', '\t']).unwrap_or(rest.len());
        }
        let rest = &self.text[at..line.end];
        match rest.chars().next() {
            None | Some('#') => line.end,
            Some('"' | '\'') => self.quoted(at),
            Some('[' | '{') => self.collection(at),
            Some(first) => {
                let block = first == '|' || first == '>';
                if !block {
                    self.plain(at..line.end);
                }
                let mut last = line.end;
                for next in &lines[i + 1..] {
                    let blank = self.text[next.clone()].trim().is_empty();
                    if next.start >= self.end || (!blank && self.indent(next) <= parent) {
                        break;
                    }
                    if block {
                        self.out.push((next.clone(), Quoting::Plain));
                    } else {
                        self.plain(next.clone());
                    }
                    last = next.end;
                }
                last
            }
        }
    }

    fn blanks(&self, at: usize, end: usize) -> usize {
        let rest = &self.text[at..end];
        rest.len() - rest.trim_start_matches([' ', '\t']).len()
    }

    /// Where the value starts when a key comes first.
    fn after_key(&self, at: usize, end: usize) -> Option<usize> {
        let rest = &self.text[at..end];
        let from = match rest.chars().next()? {
            '"' | '\'' => super::closing_quote(rest)?,
            '[' | '{' | '#' => return None,
            _ => 0,
        };
        let mut searched = from;
        while let Some(colon) = rest[searched..].find(':') {
            let after = searched + colon + 1;
            if from > 0 && !rest[from..after - 1].trim().is_empty() {
                return None;
            }
            if rest[after..].is_empty() || rest[after..].starts_with([' ', '\t']) {
                return Some(at + after);
            }
            searched = after;
        }
        None
    }

    /// A value without quotes, up to a comment.
    fn plain(&mut self, span: Range<usize>) {
        let line = &self.text[span.clone()];
        // A comment ends it, and so does what would make it a key.
        let end = if line.trim_start().starts_with('#') {
            0
        } else {
            [" #", "\t#", ": "]
                .iter()
                .filter_map(|stop| line.find(stop))
                .min()
                .unwrap_or(line.len())
        };
        self.out
            .push((span.start..span.start + end, Quoting::Plain));
    }

    /// A value in quotes; returns where it ends.
    fn quoted(&mut self, at: usize) -> usize {
        let rest = &self.text[at..self.end];
        let Some(len) = super::closing_quote(rest) else {
            return self.end;
        };
        let quoting = if rest.starts_with('"') {
            Quoting::Double
        } else {
            Quoting::Single
        };
        self.out.push((at + 1..at + len - 1, quoting));
        at + len
    }

    /// A list or a map in brackets; returns where it ends. Text without quotes cannot hold
    /// brackets there, so only what is quoted can hold a link.
    fn collection(&mut self, from: usize) -> usize {
        let bytes = self.text.as_bytes();
        let (mut at, mut depth) = (from, 0usize);
        while at < self.end {
            match bytes[at] {
                b'[' | b'{' => depth += 1,
                b']' | b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return at + 1;
                    }
                }
                b'"' | b'\'' if opens(bytes, at) => {
                    let end = self.quoted(at);
                    // A quoted key is not a value.
                    if self.text[end..self.end].trim_start().starts_with(':') {
                        self.out.pop();
                    }
                    at = end;
                    continue;
                }
                b'#' if matches!(bytes[at - 1], b' ' | b'\t' | b'\n') => {
                    at += self.text[at..self.end].find('\n').unwrap_or(self.end - at);
                    continue;
                }
                _ => {}
            }
            at += 1;
        }
        self.end
    }
}

/// Whether a quote opens a value and is not an apostrophe in one.
fn opens(bytes: &[u8], at: usize) -> bool {
    let before = bytes[..at]
        .iter()
        .rev()
        .find(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r'));
    matches!(before, Some(b'[' | b'{' | b',' | b':'))
}
