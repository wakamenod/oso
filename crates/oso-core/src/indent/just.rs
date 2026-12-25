//! A Justfile's indentation rules (ADR 0349) and the reader they need: which lines are a
//! recipe's, and which are inside brackets, a string or a backtick block.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it reads the text itself.
//!
//! - A line in brackets is one level in from the line that opened them, and one that starts with
//!   their closer is level with that line.
//! - Every other line keeps its indentation: moved, a line would leave its recipe or join another.
//! - `RET` and `TAB` copy a recipe's own spaces and TABs, so [`places`] gives them as written.
//! - A string may hold any line, so no line proves where a pass can start: the rules read from the
//!   file's start, and past [`super::LINE_LOOKBACK`] a line gets the fallback's answer.

use super::pass::{self, Head, Lexer, MAX_DEPTH};
use super::{Answer, Budget, Line, Settings};
use crate::rope::Rope;

/// The most bytes of a recipe's indentation kept: a recipe deeper than that is not copied.
const MAX_BODY: usize = 256;

/// What the lines before a line make of it, for `RET` and `TAB`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// Inside a string or a backtick block.
    Text,
    /// Inside brackets.
    Brackets,
    /// After a recipe's header, with no line of its body yet.
    Header,
    /// In a recipe, or after it, whose first line has this indentation.
    Body(String),
    /// Anywhere else, or in a recipe too deep to copy.
    Other,
}

/// The recipe that the lines so far leave open.
enum Recipe {
    None,
    Header,
    Body(String),
}

pub(super) struct Just {
    settings: Settings,
    /// The string or backtick block open: its quote, and whether it is tripled.
    quote: Option<(u8, bool)>,
    /// The indentation of the line that opened each bracket open, and how many more are.
    brackets: Vec<usize>,
    deeper: usize,
    /// Whether the statement goes on after a `\`.
    goes_on: bool,
    /// Whether the statement may still be a header: no `:` or `:=` so far.
    may_be_header: bool,
    is_header: bool,
    recipe: Recipe,
}

impl Lexer for Just {
    const MORE: &'static [&'static str] = &[",", "+"];

    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            quote: None,
            brackets: Vec::new(),
            deeper: 0,
            goes_on: false,
            may_be_header: false,
            is_header: false,
            recipe: Recipe::None,
        }
    }

    const HAS_ANCHORS: bool = false;

    fn is_anchor(_line: &[u8]) -> bool {
        false
    }

    fn is_inside(&self) -> bool {
        self.quote.is_some()
    }

    fn line(&mut self, text: &str, indent: usize) {
        let line = text
            .as_bytes()
            .strip_suffix(b"\r")
            .unwrap_or(text.as_bytes());
        if !self.in_statement() {
            let lead = (line.iter())
                .take_while(|byte| matches!(byte, b' ' | b'\t'))
                .count();
            if lead == line.len() {
                return;
            }
            if lead > 0 && !matches!(self.recipe, Recipe::None) {
                if matches!(self.recipe, Recipe::Header) {
                    self.recipe = if lead <= MAX_BODY {
                        Recipe::Body(text[..lead].to_owned())
                    } else {
                        Recipe::None
                    };
                }
                return;
            }
            self.recipe = Recipe::None;
            self.is_header = false;
            // An attribute, as `[group: 'a']`, may hold a colon.
            self.may_be_header = lead == 0 && line[0] != b'[';
        }
        self.goes_on = false;
        self.statement(line, indent);
        if !self.in_statement() && self.is_header {
            self.recipe = Recipe::Header;
        }
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.quote.is_some() {
            return Some(Answer::Keep);
        }
        if self.deeper > 0 {
            return None;
        }
        let level = self.settings.indent_size();
        if let Some(&opened) = self.brackets.last() {
            let closes = matches!(head.first(), Some(b')' | b']' | b'}'));
            return Some(Answer::Column(if closes { opened } else { opened + level }));
        }
        if !new {
            return Some(Answer::Keep);
        }
        Some(match &self.recipe {
            _ if self.goes_on => Answer::Column(level),
            Recipe::None => Answer::Column(0),
            Recipe::Header => Answer::Column(level),
            Recipe::Body(lead) => {
                Answer::Column(pass::lead([lead.as_str()], self.settings.tab_width()).1)
            }
        })
    }
}

impl Just {
    /// Whether the line here goes on with the statement before it.
    fn in_statement(&self) -> bool {
        self.quote.is_some() || self.in_brackets() || self.goes_on
    }

    fn in_brackets(&self) -> bool {
        !self.brackets.is_empty()
    }

    /// Reads `line`, one of a statement's outside a recipe's body.
    fn statement(&mut self, line: &[u8], indent: usize) {
        let mut at = 0;
        while let Some(&byte) = line.get(at) {
            let rest = &line[at..];
            if let Some((quote, tripled)) = self.quote {
                if byte == b'\\' && quote == b'"' {
                    at += 2;
                } else if byte == quote && (!tripled || is_tripled(rest)) {
                    self.quote = None;
                    at += if tripled { 3 } else { 1 };
                } else {
                    at += 1;
                }
                continue;
            }
            at += 1;
            match byte {
                b'#' => return,
                b'\'' | b'"' | b'`' => {
                    let tripled = is_tripled(rest);
                    self.quote = Some((byte, tripled));
                    at += if tripled { 2 } else { 0 };
                }
                b'(' | b'[' | b'{' if self.brackets.len() < MAX_DEPTH => self.brackets.push(indent),
                b'(' | b'[' | b'{' => self.deeper += 1,
                b')' | b']' | b'}' if self.deeper > 0 => self.deeper -= 1,
                b')' | b']' | b'}' => {
                    self.brackets.pop();
                }
                b':' if self.may_be_header && !self.in_brackets() => {
                    self.is_header = line.get(at) != Some(&b'=');
                    self.may_be_header = false;
                }
                b'\\' if line[at..].iter().all(u8::is_ascii_whitespace) => self.goes_on = true,
                _ => {}
            }
        }
    }

    fn place(&self) -> Place {
        if self.quote.is_some() {
            return Place::Text;
        }
        if self.in_brackets() {
            return Place::Brackets;
        }
        match &self.recipe {
            Recipe::Header => Place::Header,
            Recipe::Body(lead) => Place::Body(lead.clone()),
            Recipe::None => Place::Other,
        }
    }
}

/// Whether `text` starts with the same quote three times.
fn is_tripled(text: &[u8]) -> bool {
    matches!(text, [a, b, c, ..] if a == b && b == c)
}

/// What the text before each of `ats`, ascending, makes of a line that starts there, in one
/// pass: none past the reach or the budget.
pub(super) fn places(
    rope: &Rope,
    settings: Settings,
    ats: &[usize],
    budget: &mut Budget,
) -> Vec<Option<Place>> {
    let mut pass = None;
    ats.iter()
        .map(|&at| {
            let reached = pass::pass_at::<Just>(rope, settings, at, pass.take(), false, budget)?;
            let place = reached.lexer.place();
            pass = Some(reached);
            Some(place)
        })
        .collect()
}

pub(super) fn answers(
    rope: &Rope,
    settings: Settings,
    lines: &[Line],
    budget: &mut Budget,
) -> Vec<Answer> {
    pass::answers::<Just>(rope, settings, lines, budget)
}

#[cfg(test)]
mod tests;
