//! A document's outline, for [`Outline`]: its headings, its src blocks with their language,
//! and its drawers, from one pass of the line parser.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::ops::Range;

use super::Element;
use super::parse::Parse;
use crate::rope::Rope;

/// A heading in an [`Outline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headline {
    /// Its line, without the line break.
    pub line: Range<usize>,
    /// How many stars it has.
    pub level: usize,
}

/// A src block in an [`Outline`]: `#+begin_src`, its body and `#+end_src`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SrcBlock {
    /// From the start of its `#+begin_src` line to the end of its `#+end_src` line, without
    /// that line's break: what [`super::MAX_SRC_BYTES`] measures.
    pub range: Range<usize>,
    /// Its lines between the two, each with its line break.
    pub body: Range<usize>,
    /// The word after `#+begin_src`, if there is one, as Org reads it: it names the block's
    /// language.
    pub language: Option<Range<usize>>,
}

/// A document's headings, src blocks and drawers, in the order they start. Offsets are bytes in
/// the rope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    /// The headings.
    pub headings: Vec<Headline>,
    /// The src blocks, each closed by its `#+end_src`.
    pub src_blocks: Vec<SrcBlock>,
    /// The drawers, each from the start of its `:NAME:` line to the end of its `:END:` line.
    pub drawers: Vec<Range<usize>>,
}

impl Outline {
    /// The outline of the whole of `rope`. It reads the text once.
    pub fn new(rope: &Rope) -> Self {
        Self::counted(rope).0
    }

    /// The outline, and the work done for the tests.
    pub(super) fn counted(rope: &Rope) -> (Self, usize) {
        let mut outline = Self::default();
        let mut parse = Parse::new(rope, 0, rope.len());
        // A src block opened and not yet closed: raw blocks hold no block, so the next end
        // closes it.
        let mut src: Option<(usize, usize, Option<Range<usize>>)> = None;
        let mut drawer: Option<usize> = None;
        while let Some((range, element)) = parse.next() {
            match element {
                Element::Heading { level, .. } => {
                    outline.headings.push(Headline { line: range, level })
                }
                Element::BlockBegin => {
                    src = src_language(parse.text()).map(|language| {
                        (
                            range.start,
                            parse.line.next,
                            language.map(|l| range.start + l.start..range.start + l.end),
                        )
                    });
                }
                Element::BlockEnd => {
                    if let Some((start, body, language)) = src.take() {
                        outline.src_blocks.push(SrcBlock {
                            range: start..range.end,
                            body: body..range.start,
                            language,
                        });
                    }
                }
                Element::DrawerBegin => drawer = Some(range.start),
                Element::DrawerEnd => {
                    if let Some(start) = drawer.take() {
                        outline.drawers.push(start..range.end);
                    }
                }
                _ => {}
            }
        }
        (outline, parse.work())
    }
}

/// If `line` opens a src block, its language word's bytes in the line, if it has one.
#[expect(
    clippy::option_option,
    reason = "whether the line opens a src block, then whether it names a language"
)]
fn src_language(line: &str) -> Option<Option<Range<usize>>> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let rest = &line[indent..];
    let head = rest.get(.."#+begin_src".len())?;
    if !head.eq_ignore_ascii_case("#+begin_src") {
        return None;
    }
    let after = indent + head.len();
    // The name ends here, or it is another block's, such as `#+begin_srcx`.
    match line.as_bytes().get(after) {
        None => return Some(None),
        Some(byte) if byte.is_ascii_whitespace() => {}
        Some(_) => return None,
    }
    let start = line.len() - line[after..].trim_start().len();
    let len = line[start..]
        .find(char::is_whitespace)
        .unwrap_or(line.len() - start);
    Some((len > 0).then_some(start..start + len))
}
