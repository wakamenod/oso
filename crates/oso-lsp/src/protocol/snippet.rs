//! What a completion's snippet says (ADR 0379): the text it puts in, and its stops, the places
//! the cursor goes to in turn.
//!
//! Must not depend on: `server`, threads or processes; this reads a server's text, which is
//! untrusted.
//!
//! - Nothing in a snippet is evaluated. No variable gives a value, whatever it names, and the
//!   regular expression of a transform is never run.
//! - What does not read as the protocol's grammar stays in the text as it is written: an opener
//!   with no end, a backslash before a character it does not escape, and the name of a variable
//!   the protocol does not know.
//! - A stop's number given again, bare or with the same text, is another place of that stop. With
//!   a text of its own it is a stop of its own.
//! - A snippet past a bound ([`SNIPPET_PLACES_MAX`] and the others), or with a stop inside itself,
//!   keeps its text and loses its stops: each placeholder's text is there once.
//! - `scan` reads the text into tokens in one pass; this puts them together. Mirrors make a text
//!   longer than what was sent, so its bound is checked as it grows.

mod scan;

use std::collections::BTreeMap;
use std::ops::Range;

use crate::limits::{
    INSERT_TEXT_BYTES_MAX, SNIPPET_NESTING_MAX, SNIPPET_PLACES_MAX, SNIPPET_STOPS_MAX,
};
use scan::{Token, scan};

/// A snippet, read. `Debug` says nothing of its text.
#[derive(Clone, PartialEq, Eq)]
pub struct Snippet {
    /// What it puts in, with each placeholder's text.
    pub text: String,
    /// Its stops in the order the cursor goes to them, each the byte ranges of `text` it has, in
    /// the text's order and apart. There is always one, and the last is where the snippet ends:
    /// `$0`, or the end of the text.
    pub stops: Vec<Vec<Range<usize>>>,
}

impl std::fmt::Debug for Snippet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snippet")
            .field("bytes", &self.text.len())
            .field("stops", &self.stops.len())
            .finish_non_exhaustive()
    }
}

/// Reads `source`, the text of an item whose `insertTextFormat` is a snippet's.
pub fn snippet(source: &str) -> Snippet {
    let tokens = scan(source);
    Filling::of(&tokens)
        .and_then(Filling::fill)
        .unwrap_or_else(|| {
            let text = plain(&tokens);
            let end = text.len();
            Snippet {
                text,
                stops: vec![single(end)],
            }
        })
}

/// One place, empty, at `at`.
fn single(at: usize) -> Vec<Range<usize>> {
    std::iter::once(at..at).collect()
}

/// The text of `tokens` with no stops: each placeholder's text where it is written.
fn plain(tokens: &[Token<'_>]) -> String {
    (tokens.iter())
        .filter_map(|token| match token {
            Token::Text(text) => Some(*text),
            _ => None,
        })
        .collect()
}

/// The text a number's bare places take.
#[derive(Default)]
struct Texts {
    /// The tokens that open and close the first placeholder of the number that has any text.
    first: Option<Range<usize>>,
    /// Its text once worked out, and `Some(None)` while it is being, to find one that holds itself.
    filled: Option<Option<String>>,
}

/// A stop as it is put together: its number, its text, and its places.
struct Stop {
    number: u16,
    text: String,
    places: Vec<Range<usize>>,
}

/// The snippet as it is put together. Each step gives `None` once it is past a bound.
struct Filling<'a> {
    tokens: &'a [Token<'a>],
    /// The numbers used, `$0` as 0.
    numbers: BTreeMap<u16, Texts>,
    text: String,
    stops: Vec<Stop>,
}

impl<'a> Filling<'a> {
    /// Finds which placeholder gives each number its text, within the bounds on stops, places and
    /// nesting.
    fn of(tokens: &'a [Token<'a>]) -> Option<Self> {
        let mut numbers: BTreeMap<u16, Texts> = BTreeMap::new();
        let mut open: Vec<(u16, usize)> = Vec::new();
        let mut places = 0usize;
        for (at, token) in tokens.iter().enumerate() {
            match token {
                Token::Text(_) => {}
                Token::Bare(number) | Token::Open(number) => {
                    places += 1;
                    let inside = open.iter().any(|(outer, _)| outer == number);
                    if places > SNIPPET_PLACES_MAX || inside {
                        return None;
                    }
                    numbers.entry(*number).or_default();
                    if matches!(token, Token::Open(_)) {
                        open.push((*number, at));
                    }
                }
                Token::Close => {
                    let (number, from) = open.pop()?;
                    let has_text = tokens
                        .get(from + 1..at)
                        .is_some_and(|within| !within.is_empty());
                    let texts = numbers.entry(number).or_default();
                    // The first written, though one inside another closes before it.
                    if has_text && texts.first.as_ref().is_none_or(|first| from < first.start) {
                        texts.first = Some(from..at);
                    }
                }
            }
            if open.len() > SNIPPET_NESTING_MAX || numbers.len() > SNIPPET_STOPS_MAX {
                return None;
            }
        }
        Some(Self {
            tokens,
            numbers,
            text: String::new(),
            stops: Vec::new(),
        })
    }

    fn fill(mut self) -> Option<Snippet> {
        let mut open: Vec<(u16, usize)> = Vec::new();
        for token in self.tokens {
            match token {
                Token::Text(text) => push(&mut self.text, text)?,
                Token::Open(number) => open.push((*number, self.text.len())),
                Token::Bare(number) => {
                    let text = self.text_of(*number)?;
                    let start = self.text.len();
                    push(&mut self.text, &text)?;
                    self.place(*number, start)?;
                }
                Token::Close => {
                    let (number, start) = open.pop()?;
                    // `${1:}` is `$1`.
                    if start == self.text.len() {
                        let text = self.text_of(number)?;
                        push(&mut self.text, &text)?;
                    }
                    self.place(number, start)?;
                }
            }
        }
        Some(self.ended())
    }

    /// The text of the first placeholder of `number` that has any, its own mirrors filled in, or
    /// none; `None` if it would hold itself. Each is worked out once, so mirrors of mirrors cost no
    /// more than their text, and one goes no deeper than there are numbers.
    fn text_of(&mut self, number: u16) -> Option<String> {
        let texts = self.numbers.get_mut(&number)?;
        if let Some(filled) = &texts.filled {
            return filled.clone();
        }
        let Some(first) = texts.first.clone() else {
            return Some(String::new());
        };
        texts.filled = Some(None);
        let tokens = self.tokens;
        let mut text = String::new();
        // Where each placeholder inside starts, for one with no text of its own.
        let mut open: Vec<(u16, usize)> = Vec::new();
        for token in tokens.get(first.start + 1..first.end)? {
            match token {
                Token::Text(piece) => push(&mut text, piece)?,
                Token::Open(inner) => open.push((*inner, text.len())),
                Token::Bare(inner) => push(&mut text, &self.text_of(*inner)?)?,
                Token::Close => {
                    let (inner, start) = open.pop()?;
                    if start == text.len() {
                        push(&mut text, &self.text_of(inner)?)?;
                    }
                }
            }
        }
        self.numbers.get_mut(&number)?.filled = Some(Some(text.clone()));
        Some(text)
    }

    /// Notes a place of `number` from `start` to the end of the text so far: one more of the stop
    /// with that number and that text, or else a stop's first.
    fn place(&mut self, number: u16, start: usize) -> Option<()> {
        let place = start..self.text.len();
        let text = self.text.get(place.clone())?;
        let same = (self.stops.iter_mut()).find(|stop| stop.number == number && stop.text == text);
        if let Some(stop) = same {
            stop.places.push(place);
            return Some(());
        }
        if self.stops.len() >= SNIPPET_STOPS_MAX {
            return None;
        }
        self.stops.push(Stop {
            number,
            text: text.to_owned(),
            places: vec![place],
        });
        Some(())
    }

    /// The snippet with its stops in their numbers' order, those of one number as written, and
    /// `$0`'s last.
    fn ended(mut self) -> Snippet {
        // Stops are noted as they close. As written, one around another comes first.
        self.stops.sort_by_key(|stop| {
            let first = stop.places.first();
            let written = first.map(|place| (place.start, std::cmp::Reverse(place.end)));
            (stop.number == 0, stop.number, written)
        });
        let ends = self.stops.last().is_some_and(|stop| stop.number == 0);
        let mut stops: Vec<_> = self.stops.into_iter().map(|stop| stop.places).collect();
        if !ends {
            stops.push(single(self.text.len()));
        }
        Snippet {
            text: self.text,
            stops,
        }
    }
}

/// Adds `more` to `text`, unless that takes it past what a completion inserts.
fn push(text: &mut String, more: &str) -> Option<()> {
    (text.len() + more.len() <= INSERT_TEXT_BYTES_MAX).then(|| text.push_str(more))
}

#[cfg(test)]
mod tests;
