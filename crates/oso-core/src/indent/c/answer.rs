//! Where a C or C++ line goes (ADR 0215): a line inside a `/* */` comment as cc-mode lines it
//! up, and one of code by the brackets, statements and bodies the lines before leave open.
//!
//! Must not depend on: `buffer`; it reads the lexer's state.

use super::line::{is_access_label, is_case_label, is_goto_label};
use super::objc::{in_head, in_message, is_access};
use super::{C, Frame, Kind, Statement, Token};
use crate::indent::Answer;
use crate::indent::pass::starts_with_word;

/// The answer for a line inside a `/* */` comment that starts with `text`, as cc-mode lines
/// it up: under the line before if that one started with stars; on the comment's second
/// line, stars with their last under the `*` of `/*`; text under the text after `/*`; and a
/// closing `*/` after text under the `/`.
pub(super) fn comment_line(
    text: &[u8],
    slash: usize,
    after: Option<usize>,
    first: bool,
    star: Option<usize>,
) -> Answer {
    if let Some(column) = star {
        return Answer::Column(column);
    }
    let run = text.iter().take_while(|&&byte| byte == b'*').count();
    if run > 0 {
        let closing = text.starts_with(b"*/");
        if !first && closing {
            return Answer::Column(slash);
        }
        if first {
            let under = if closing { 1 } else { run };
            return Answer::Column((slash + 2).saturating_sub(under).max(slash));
        }
    }
    match after {
        Some(column) => Answer::Column(column),
        None => Answer::Keep,
    }
}

impl<const CPP: bool, const OBJC: bool> C<CPP, OBJC> {
    /// The column a line that starts with `text`, outside any comment or string, goes to.
    pub(super) fn column_for(&self, text: &[u8]) -> usize {
        if OBJC && text.first() == Some(&b'}') {
            return self.brace_column();
        }
        if let Some(frame) = self.open.last()
            && frame.kind.is_list()
        {
            let closer = match frame.kind {
                Kind::Paren => b')',
                Kind::Bracket => b']',
                Kind::Angle => b'>',
                _ => b'}',
            };
            if text.first() == Some(&closer) {
                return frame.close;
            }
            if OBJC && let Some(column) = in_message(frame, text) {
                return column;
            }
            return frame.align.unwrap_or(frame.body);
        }
        let frame = self.level.checked_sub(1).map(|at| &self.open[at]);
        if text.first() == Some(&b'}')
            && let Some(frame) = frame
        {
            return frame.close;
        }
        let statement = self.statement();
        match statement.start {
            None => self.statement_column(frame, text),
            Some(start) => self.continued_column(frame, statement, start, text),
        }
    }

    /// The column of a line that starts a statement, a label or a body's `{`.
    fn statement_column(&self, frame: Option<&Frame>, text: &[u8]) -> usize {
        let statement = self.statement();
        let (subs_from, ifs_from) = frame.map_or((0, 0), |frame| (frame.subs_from, frame.ifs_from));
        let sub = self.subs[subs_from..].last();
        if let Some(sub) = sub
            && text.first() == Some(&b'{')
        {
            return sub.header;
        }
        if starts_with_word(text, b"else")
            && let Some(&column) = self.ifs[ifs_from..].last()
        {
            return column;
        }
        if starts_with_word(text, b"while")
            && let Some(column) = statement.after_do
        {
            return column;
        }
        if let Some(frame) = frame {
            if OBJC && is_case_label(text) && matches!(frame.kind, Kind::Block(_)) {
                return frame.close + self.settings.indent_size();
            }
            let label = match frame.kind {
                Kind::Block(_) => is_case_label(text) || is_goto_label(text),
                Kind::Class => CPP && is_access_label(text),
                _ => false,
            } || (OBJC && is_access(text));
            if label {
                return frame.close;
            }
        }
        sub.map_or_else(|| frame.map_or(0, |frame| frame.body), |sub| sub.body)
    }

    /// The column of a line that goes on with the statement that starts at `start`.
    fn continued_column(
        &self,
        frame: Option<&Frame>,
        statement: &Statement,
        start: usize,
        text: &[u8],
    ) -> usize {
        let size = self.settings.indent_size();
        let declarations =
            frame.is_none_or(|frame| matches!(frame.kind, Kind::Class | Kind::Namespace));
        if (text.starts_with(b"<<") || text.starts_with(b">>"))
            && let Some(column) = statement.stream
        {
            return column;
        }
        if OBJC && statement.parts.on && text.first() != Some(&b'{') {
            return in_head(statement, text, start, size);
        }
        if text.first() == Some(&b'{') {
            // A member function's body, or in a function a brace list after `=`.
            let class = frame.is_some_and(|frame| frame.kind == Kind::Class);
            let list = statement.value && !declarations;
            return if class || list { start + size } else { start };
        }
        if text.first() == Some(&b':') && text.get(1) != Some(&b':') {
            return start + size;
        }
        if text.first() == Some(&b',')
            && let Some(column) = statement.colon_at
        {
            return column;
        }
        if let Some(column) = statement.colon {
            return column;
        }
        // A declaration's next line, as `main()` after `int`, goes with it, unless the line
        // before ended with `,` or `}`, or it has a value.
        if declarations
            && !statement.value
            && !matches!(statement.prev, Token::Comma | Token::Brace)
        {
            return start;
        }
        start + size
    }
}
