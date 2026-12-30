//! Where a defun ends, by its head's rule (ADR 0190, Q2): after a bracket group or a `;` in the
//! languages of braces, before the next head of its level in sections, at its `\end` in a
//! LaTeX environment, by indentation in Python (ADR 0347), at its `;` in SQL (ADR 0348), and past
//! its last equation in Haskell (ADR 0375, `haskell`), and before the next item in OCaml (ADR 0378,
//! `ocaml`).
//!
//! Must not depend on: `window` or `word`; it reads text and runs over a display snapshot.

use super::lines::{LineAt, LinesAhead};
use super::{ByLines, Found, indent, line_after};
use crate::motion::WalkBudget;
use crate::sexp::ScanError;
use crate::sexp::heads::{self, Ends};
use crate::sexp::read::{self, Ahead};

/// The longest `$tag$` read, in bytes: a longer one opens nothing.
const MAX_TAG: usize = 62;

impl ByLines<'_> {
    /// Where the defun of `found` ends.
    pub(super) fn end_of(
        &mut self,
        found: &Found,
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        match &found.head.ends {
            Ends::Braces => self.end_of_code(found, &['{'], &[';'], true, budget),
            Ends::Value => self.end_of_code(found, &['{', '['], &[','], true, budget),
            Ends::Group => self.end_of_code(found, &['(', '[', '{'], &[], false, budget),
            Ends::Level => self.end_of_level(found, budget),
            Ends::Indented => self.end_of_indented(found, budget),
            Ends::Declaration => self.end_of_declaration(found, budget),
            Ends::Item => self.end_of_item(found, budget),
            Ends::Statement => self.end_of_statement(found, budget),
            Ends::Env(name) => self.end_of_env(found, name, budget),
            Ends::AtEnd => self.end_at_end(found, budget),
        }
    }

    /// The end of a defun of code: past the line of the bracket group from the first of
    /// `groups` outside brackets, or of the first of `ends` outside them. With `line_stops`,
    /// before a blank line or the next head, if either comes first, or before the line of a
    /// closer of what holds it.
    fn end_of_code(
        &mut self,
        found: &Found,
        groups: &[char],
        ends: &[char],
        line_stops: bool,
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        let syntax = self.syntax;
        let display = syntax.display;
        let table = syntax.table;
        let (mut depth, mut group) = (0usize, false);
        let mut line = found.line;
        let mut from = found.at;
        loop {
            // A line break outside brackets, after which the next line decides.
            let newline = {
                let mut reader = Ahead::new(&syntax, from, budget)?;
                loop {
                    let Some((at, c)) = reader.code_char()? else {
                        return Ok(display.len());
                    };
                    if c == '\n' {
                        line = at + 1;
                        if depth == 0 && line_stops {
                            break at + 1;
                        }
                    } else if read::is_opener(table, c, None) {
                        group |= depth == 0 && groups.contains(&c);
                        depth += 1;
                    } else if read::is_closer(table, c) {
                        if depth == 0 {
                            // What holds it closes: it ends before the closer's line.
                            return Ok(if line > found.line {
                                line
                            } else {
                                line_after(display, found.line)
                            });
                        }
                        depth -= 1;
                        if depth == 0 && group {
                            return Ok(Self::past_line(&mut reader)?.unwrap_or(display.len()));
                        }
                    } else if depth == 0 && ends.contains(&c) {
                        return Ok(Self::past_line(&mut reader)?.unwrap_or(display.len()));
                    }
                }
            };
            let mut lines = LinesAhead::new(display, newline);
            let Some(next) = lines.next(budget)? else {
                return Ok(newline);
            };
            if next.blank {
                return Ok(newline);
            }
            if let Some(head) = self.head_of(next, lines.text(), budget)? {
                return self.above(&head, newline, budget);
            }
            from = newline;
        }
    }

    /// The end of an SQL statement: past the line of its `;`, outside brackets and outside
    /// `$tag$ … $tag$`, or the text's end without one. A body between `BEGIN` and `END` with no
    /// such tag ends at its first `;`: the reader of ADR 0348's step 3 knows better.
    fn end_of_statement(
        &mut self,
        found: &Found,
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        let syntax = self.syntax;
        let mut reader = Ahead::new(&syntax, found.at, budget)?;
        let mut depth = 0usize;
        // The tag that is open, with its two `$`, and the one being read.
        let (mut open, mut tag) = (String::new(), String::new());
        while let Some((_, c)) = reader.code_char()? {
            if !tag.is_empty() && (c.is_alphanumeric() || c == '_') && tag.len() < MAX_TAG {
                tag.push(c);
                continue;
            }
            if c == '$' {
                tag.push(c);
                if tag.len() == 1 {
                    continue;
                }
                if open.is_empty() {
                    open = std::mem::take(&mut tag);
                } else if open == tag {
                    open.clear();
                    tag.clear();
                } else {
                    // This `$` may start the tag that closes it.
                    tag.truncate(1);
                }
                continue;
            }
            tag.clear();
            if !open.is_empty() {
                continue;
            }
            if read::is_opener(syntax.table, c, None) {
                depth += 1;
            } else if read::is_closer(syntax.table, c) {
                depth = depth.saturating_sub(1);
            } else if c == ';' && depth == 0 {
                return Ok(Self::past_line(&mut reader)?.unwrap_or(syntax.display.len()));
            }
        }
        Ok(syntax.display.len())
    }

    /// Past the next line break `reader` reads, or `None` at the end.
    fn past_line(reader: &mut Ahead<'_, '_>) -> Result<Option<usize>, ScanError> {
        while let Some((at, c)) = reader.code_char()? {
            if c == '\n' {
                return Ok(Some(at + 1));
            }
        }
        Ok(None)
    }

    /// The end of a section: before the next head of its level or a higher one, and before
    /// the blank lines and the comment just above that head.
    fn end_of_level(&mut self, found: &Found, budget: &mut WalkBudget) -> Result<usize, ScanError> {
        let display = self.syntax.display;
        let mut lines = LinesAhead::new(display, found.line);
        let Some(first) = lines.next(budget)? else {
            return Ok(display.len());
        };
        let mut kept = first.end;
        // Where a run of comment lines with nothing between them and here starts, and what
        // was kept before it.
        let mut comments: Option<usize> = None;
        while let Some(line) = lines.next(budget)? {
            if line.blank {
                comments = None;
                continue;
            }
            if let Some(next) = self.head_of(line, lines.text(), budget)?
                && next.head.level <= found.head.level
            {
                return Ok(comments.unwrap_or(kept));
            }
            if self.is_above(line, lines.text(), budget)? {
                comments.get_or_insert(kept);
            } else {
                comments = None;
            }
            kept = line.end;
        }
        Ok(kept)
    }

    /// The end of a block told by its indentation: past its last line that is not blank, before
    /// the first line that starts a statement no deeper than its head. A line in a bracket or
    /// after one that ends with a backslash starts none, nor does a comment, which is the
    /// block's only when it is deeper than the head. A string over lines is not seen, as each of
    /// its lines is a run of its own: the definitions query knows better.
    fn end_of_indented(
        &mut self,
        found: &Found,
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        let syntax = self.syntax;
        let mut lines = LinesAhead::new(syntax.display, found.line);
        let (mut depth, mut kept) = (0usize, found.line);
        let mut goes_on = true;
        while let Some(line) = lines.next(budget)? {
            let blanks = indent(lines.text());
            let deeper = depth > 0 || goes_on || blanks > found.head.indent;
            if !line.blank && !deeper && lines.text().get(blanks) != Some(&b'#') {
                break;
            }
            if !line.blank && deeper {
                kept = line.end;
            }
            (depth, goes_on) = self.after_line(line, depth, budget)?;
        }
        Ok(kept)
    }

    /// How many brackets are open after `line`, `depth` of them before it, and whether a
    /// backslash of code joins the next line to it.
    fn after_line(
        &self,
        line: LineAt,
        mut depth: usize,
        budget: &mut WalkBudget,
    ) -> Result<(usize, bool), ScanError> {
        let syntax = self.syntax;
        // Where a backslash just read ends: a comment's is not code, so it joins nothing.
        let mut backslash = None;
        let mut reader = Ahead::new(&syntax, line.start, budget)?;
        while let Some((at, c)) = reader.code_char()? {
            if at >= line.end {
                break;
            }
            match c {
                '\n' => return Ok((depth, backslash == Some(at))),
                '\\' => backslash = Some(at + 1),
                '\r' if backslash == Some(at) => backslash = Some(at + 1),
                _ => {}
            }
            if read::is_opener(syntax.table, c, None) {
                depth += 1;
            } else if read::is_closer(syntax.table, c) {
                depth = depth.saturating_sub(1);
            }
        }
        Ok((depth, false))
    }

    /// The end of what an Objective-C `@end` closes: past its line, or before the next that has one
    /// of its own, when this one's is not written yet.
    fn end_at_end(&mut self, found: &Found, budget: &mut WalkBudget) -> Result<usize, ScanError> {
        let display = self.syntax.display;
        let mut lines = LinesAhead::new(display, found.line);
        while let Some(line) = lines.next(budget)? {
            if heads::objc_is_end(lines.text()) {
                return Ok(line.end);
            }
            if line.start > found.line
                && let Some(next) = self.head_of(line, lines.text(), budget)?
                && next.head.level == 0
            {
                return self.above(&next, found.line, budget);
            }
        }
        Ok(display.len())
    }

    /// The end of a LaTeX environment: past the line of the `\end{name}` that closes it.
    fn end_of_env(
        &mut self,
        found: &Found,
        name: &[u8],
        budget: &mut WalkBudget,
    ) -> Result<usize, ScanError> {
        let begin = [b"\\begin{".as_slice(), name, b"}"].concat();
        let end = [b"\\end{".as_slice(), name, b"}"].concat();
        let display = self.syntax.display;
        let mut lines = LinesAhead::new(display, found.line);
        let mut depth = 0usize;
        while let Some(line) = lines.next(budget)? {
            let text = lines.text();
            let mut at = 0;
            while at < text.len() {
                let rest = &text[at..];
                if rest[0] == b'%'
                    && text[..at].iter().rev().take_while(|&&b| b == b'\\').count() % 2 == 0
                {
                    break;
                }
                if rest.starts_with(&begin) {
                    depth += 1;
                    at += begin.len();
                } else if rest.starts_with(&end) {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Ok(line.end);
                    }
                    at += end.len();
                } else {
                    at += 1;
                }
            }
        }
        Ok(display.len())
    }
}
