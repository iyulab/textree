//! How much room a text takes, in estimated tokens.
//!
//! A character count cannot stand for tokens: a word of English is about one token for four
//! letters, while a Hangul or Han character is often a token of its own. The estimate weighs
//! characters by kind, and mostly comes out high.

use serde::Serialize;

/// One estimated token is this many units.
const TOKEN: usize = 6;

fn weight(c: char) -> usize {
    match c {
        'a'..='z' | 'A'..='Z' => 2,
        ' ' => 1,
        '0'..='9' => 6,
        _ if c.is_ascii() => 3,
        _ => 6,
    }
}

/// Estimated tokens of a text.
pub fn tokens(text: &str) -> usize {
    text.chars().map(weight).sum::<usize>().div_ceil(TOKEN)
}

/// Units of a character inside a JSON string.
pub(super) fn json_units(c: char) -> usize {
    match c {
        '"' | '\\' => 6,
        '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 5,
        // \u00XX
        c if (c as u32) < 0x20 => 3 + 2 + 4 * 6,
        c => weight(c),
    }
}

/// Room left for parts of an answer, counted on their JSON.
pub(super) struct Room {
    left: usize,
}

impl Room {
    pub fn new(max_tokens: usize) -> Self {
        Room {
            left: max_tokens.saturating_mul(TOKEN),
        }
    }

    pub fn units_of<T: Serialize>(value: &T) -> usize {
        let json = serde_json::to_string(value).unwrap_or_default();
        // A comma goes between it and the next part.
        json.chars().map(weight).sum::<usize>() + 3
    }

    pub fn left(&self) -> usize {
        self.left
    }

    /// Takes room for a part, or says there is none and takes nothing.
    pub fn take<T: Serialize>(&mut self, value: &T) -> bool {
        self.take_units(Self::units_of(value))
    }

    pub fn take_units(&mut self, units: usize) -> bool {
        match self.left.checked_sub(units) {
            Some(left) => {
                self.left = left;
                true
            }
            None => false,
        }
    }

    /// A part of the room that is left, to be spent on its own.
    pub fn share(&self, of: usize) -> Room {
        Room {
            left: self.left / of,
        }
    }
}
