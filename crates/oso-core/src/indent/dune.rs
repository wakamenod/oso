//! The indentation rules of dune's files (ADR 0378, step 6), as `dune format` writes: a line in a list goes one column
//! in from the innermost open bracket.
//!
//! Must not depend on: `buffer`, or the tree highlighting parses; it reads the text itself.
//!
//! - What is a bracket, a string or a comment, the reader that the colours come from tells.
//! - It is one column whatever the setting, as `dune format` has no other.
//! - A line that starts with a `)` stands under the bracket it closes. A new one goes one column in, though the `)` of
//!   a typed pair follows the cursor, as text comes there.
//! - Strings that start with `"\|` or `"\>`, one a line, stand under the first of them, and so does a `)` below them.
//! - A line in a string over lines keeps its indentation.
//! - A string may hold any line, so no line proves where a pass can start: the rules read from the file's
//!   start, and past [`super::LINE_LOOKBACK`] a line gets the fallback's answer. Files that a person writes are far shorter.

use super::pass::{Columns, Head, Lexer, MAX_DEPTH, lead};
use super::{Answer, Settings};
use crate::dune::{Part, State, Text};

pub(super) struct Dune {
    settings: Settings,
    state: State,
    /// The column of each bracket open, and how many more are.
    brackets: Vec<usize>,
    deeper: usize,
    /// The column of the string to the line's end that ended the line before.
    block: Option<usize>,
}

impl Lexer for Dune {
    fn fresh(settings: Settings) -> Self {
        Self {
            settings,
            state: State::default(),
            brackets: Vec::new(),
            deeper: 0,
            block: None,
        }
    }

    const HAS_ANCHORS: bool = false;

    fn is_anchor(_line: &[u8]) -> bool {
        false
    }

    fn is_inside(&self) -> bool {
        self.state.is_in_string()
    }

    fn line(&mut self, text: &str, indent: usize) {
        let tab = self.settings.tab_width();
        let (blanks, _) = lead([text], tab);
        // In a string the command moves nothing.
        let mut columns = Columns::new(text, blanks, indent, tab);
        self.block = None;
        let (brackets, deeper, block) = (&mut self.brackets, &mut self.deeper, &mut self.block);
        self.state.scan(text, |range, part| match part {
            Part::Open(_) if brackets.len() < MAX_DEPTH => brackets.push(columns.at(range.start)),
            Part::Open(_) => *deeper += 1,
            Part::Close(_) if *deeper > 0 => *deeper -= 1,
            Part::Close(_) => {
                brackets.pop();
            }
            Part::Text(Text::Block | Text::Raw) => *block = Some(columns.at(range.start)),
            Part::Text(Text::Quoted) | Part::Comment | Part::Word(_) => {}
        });
    }

    fn answer(&self, head: &Head, new: bool) -> Option<Answer> {
        if self.state.is_in_string() {
            return Some(Answer::Keep);
        }
        if self.deeper > 0 {
            return None;
        }
        let text = head.text();
        if let Some(column) = self.block
            && [&b"\"\\|"[..], b"\"\\>", b")"]
                .iter()
                .any(|start| text.starts_with(start))
        {
            return Some(Answer::Column(column));
        }
        let further = usize::from(new || head.first() != Some(b')'));
        let column = self.brackets.last().map_or(0, |column| column + further);
        Some(Answer::Column(column))
    }
}
