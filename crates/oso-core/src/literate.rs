//! Where the code of a literate Haskell file is (ADR 0375, step 7): on the lines that start with `>`, and between
//! `\begin{code}` and `\end{code}`, for highlighting and the commands to share. All else is prose.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs; it reads text.
//!
//! - A range starts after the `>` and the one blank behind it, so that code at the margin has column 0, as in a `.hs`
//!   file. A tab there is indentation, but in a file whose first line of code has one.
//! - The compiler reads a `>` as a blank, so in a file with both forms a block's code is indented by two. Behind code
//!   with a `>`, a block whose first line is indented so has a range for each line, past those two.
//! - A range takes in its line break. Without that, a blank line of code would be no line for a grammar.
//! - A `\begin{code}` that nothing ends holds the rest of the text, and a `>` in it is code.
//! - That prose and a `>` line need a blank line between them is the compiler's to say.
//! - One pass, which reads each byte once.

use std::ops::Range;

/// The most ranges of code told apart, as each costs a parse a little for every token. A line with a `>` is one,
/// and so is all between `\begin{code}` and `\end{code}`. What follows them is left as prose.
pub const MOST_RANGES: usize = 4_000;

pub(crate) const BEGIN: &str = "\\begin{code}";
pub(crate) const END: &str = "\\end{code}";

/// What a literate file is made of, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Literate {
    /// The code: all of it is one text in Haskell.
    pub code: Vec<Range<usize>>,
    /// What tells code from prose: each `>`, `\begin{code}` and `\end{code}`.
    pub marks: Vec<Range<usize>>,
}

/// What a line of a literate file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Prose,
    /// Code that starts at this byte of the line, after its `>`.
    Marked(usize),
    /// A line of a code block, or in it if it is prose by itself.
    Block,
    Begin,
    End,
}

/// What `line` is, where `in_block` says whether a `\begin{code}` before it is open.
#[must_use]
pub fn line(line: &str, in_block: bool) -> Line {
    if in_block {
        return if line.starts_with(END) {
            Line::End
        } else {
            Line::Block
        };
    }
    if line.starts_with(BEGIN) {
        return Line::Begin;
    }
    match line.strip_prefix('>') {
        Some(rest) => Line::Marked(1 + usize::from(rest.starts_with([' ', '\t']))),
        None => Line::Prose,
    }
}

/// The code and the marks of `text`, a literate Haskell file.
#[must_use]
pub fn read(text: &str) -> Literate {
    let mut found = Literate::default();
    // Where the code of the block at hand starts.
    let mut block: Option<usize> = None;
    // Whether a tab is behind the `>` of the first line of code that has text.
    let mut tabbed: Option<bool> = None;
    // Whether the block at hand is indented as code behind a `>` is, once its first line with text tells.
    let mut indented: Option<bool> = None;
    let mut at = 0;
    for whole in text.split_inclusive('\n') {
        if found.code.len() == MOST_RANGES && (block.is_none() || indented == Some(true)) {
            return found;
        }
        let end = at + whole.len();
        match line(whole, block.is_some()) {
            Line::Prose => {}
            Line::Block => {
                if indented.is_none() && !whole.trim_ascii().is_empty() {
                    indented = Some(tabbed == Some(false) && whole.starts_with("  "));
                }
                if indented == Some(true) {
                    let blanks = whole.bytes().take(2).take_while(|&byte| byte == b' ');
                    let from = at + blanks.count();
                    // The text's last line may be those blanks alone.
                    if from < end {
                        found.code.push(from..end);
                    }
                    block = Some(end);
                }
            }
            Line::Marked(mut from) => {
                found.marks.push(at..at + 1);
                let tab = whole[1..].starts_with('\t');
                if tabbed.is_none() && !whole[1..].trim_ascii().is_empty() {
                    tabbed = Some(tab);
                }
                if tab && tabbed == Some(false) {
                    from = 1;
                }
                if from < whole.len() {
                    found.code.push(at + from..end);
                }
            }
            Line::Begin => {
                found.marks.push(at..at + BEGIN.len());
                block = Some(end);
                indented = None;
            }
            Line::End => {
                found.marks.push(at..at + END.len());
                let from = block.take().unwrap_or(at);
                if from < at {
                    found.code.push(from..at);
                }
            }
        }
        at = end;
    }
    if let Some(from) = block.filter(|from| *from < text.len()) {
        found.code.push(from..text.len());
    }
    found
}

#[cfg(test)]
mod tests;
