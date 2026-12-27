//! Sentences a plan writes into a document that has a line saying so already.
//!
//! A text that repeats what the folder has next to something new is often filed whole. The line that
//! has it may be a row of a table, whose header says half of it.

use super::wording::{self, Pool, Unit};

/// A line that stays, with what it is read under.
struct Row {
    line: usize,
    text: String,
    said: Pool,
    whole: Pool,
}

/// The lines of one document that a plan leaves as they are.
pub(super) struct Rows(Vec<Row>);

impl Rows {
    /// Takes the text a document will have, and tells by their number which of its lines were there.
    pub fn of(text: &str, was_there: impl Fn(usize) -> bool) -> Rows {
        let lines: Vec<&str> = text.lines().collect();
        let units = wording::units_of_document(text);
        let rows = units
            .chunk_by(|a, b| a.line == b.line)
            .filter(|units| was_there(units[0].line) && !units[0].is_heading())
            .map(|units| {
                let line = units[0].line;
                let header = header_of(&lines, line - 1).map(wording::name_of);
                Row {
                    line,
                    text: lines[line - 1].trim().to_string(),
                    said: Pool::of(units.iter()),
                    whole: Pool::of(units.iter().chain(&header)),
                }
            });
        Rows(rows.collect())
    }

    /// The first line that says what a sentence says, and its text.
    pub fn saying(&self, unit: &Unit) -> Option<(usize, &str)> {
        self.0
            .iter()
            .find(|row| unit.is_repeated_in(&row.said, &row.whole))
            .map(|row| (row.line, row.text.as_str()))
    }
}

/// The header of the table that a line is a row of.
fn header_of<'a>(lines: &[&'a str], at: usize) -> Option<&'a str> {
    let is_row = |l: &&str| l.trim_start().starts_with('|');
    let first = at - lines[..at].iter().rev().take_while(|l| is_row(l)).count();
    (is_row(&lines[at]) && first < at).then(|| lines[first])
}
