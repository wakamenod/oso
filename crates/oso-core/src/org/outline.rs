//! A document's outline, for [`Outline`]: its headings with their `:VISIBILITY:`, its blocks,
//! its src blocks with their language, its drawers and its `#+STARTUP` words, from one pass of
//! the line parser.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::ops::Range;

use properties::Properties;

use super::Element;
use super::parse::Parse;
use crate::rope::Rope;

pub(crate) mod level;
mod properties;

/// A heading in an [`Outline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headline {
    /// Its line, without the line break.
    pub line: Range<usize>,
    /// How many stars it has.
    pub level: usize,
    /// Whether its own tags hold `ARCHIVE`, which keeps its subtree folded as Org's cycling
    /// keeps it.
    pub archived: bool,
    /// With two blank lines or more right before it, the one before the last, without its line
    /// break: where `org-cycle-separator-lines` shows a blank line from.
    pub(crate) separator: Option<Range<usize>>,
    /// The value of the `:VISIBILITY:` property in its own property drawer, the last if there
    /// are several, which sets how its subtree opens (`folded`, `children`, `content`, `all`).
    pub visibility: Option<Range<usize>>,
}

/// A block or a drawer in an [`Outline`]: lines that an opening line and a closing line hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    /// From the start of its opening line to the end of its closing line, without that
    /// line's break.
    pub range: Range<usize>,
    /// The end of its opening line, before the line break.
    pub opening_end: usize,
}

impl Container {
    /// What Org hides when it folds it: from the end of its opening line to the end of its
    /// closing line, so that the opening line shows.
    pub fn fold(&self) -> Range<usize> {
        self.opening_end..self.range.end
    }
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

/// A document's headings, blocks and drawers, in the order they start, and its `#+STARTUP`
/// words. Offsets are bytes in the rope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    /// The headings: every line of stars and a space, as Emacs's outline reads them, as no
    /// block or drawer holds one.
    pub headings: Vec<Headline>,
    /// The blocks, each closed by its `#+end_NAME`, src blocks too, an outer one before those
    /// it holds.
    pub blocks: Vec<Container>,
    /// The src blocks, each closed by its `#+end_src`.
    pub src_blocks: Vec<SrcBlock>,
    /// The drawers, each from its `:NAME:` line to its `:END:` line.
    pub drawers: Vec<Container>,
    /// What each `#+STARTUP:` line says after its colon, in order.
    pub startup: Vec<Range<usize>>,
    /// Where the line of a `:VISIBILITY:` property starts in the property drawer at the top of
    /// the document, before any heading, which Org refuses as it opens the file.
    pub top_visibility: Option<usize>,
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
        let mut drawer: Option<(usize, usize)> = None;
        // The last two lines read, if they were blank: spaces and tabs only.
        let mut blank: [Option<Range<usize>>; 2] = [None, None];
        // The blocks open around the line read, as indices in `outline.blocks`.
        let mut open_blocks: Vec<usize> = Vec::new();
        let mut properties = Properties::default();
        while let Some((range, element)) = parse.next() {
            let separator = note_blank(&mut blank, parse.text(), &range);
            let (seen, at) = (element.clone(), range.clone());
            match element {
                Element::Heading { level, tags, .. } => {
                    let archived = tags.is_some_and(|tags| {
                        let text = &parse.text()[tags.start - range.start..tags.end - range.start];
                        text.split(':').any(|tag| tag == "ARCHIVE")
                    });
                    outline.headings.push(Headline {
                        line: range,
                        level,
                        archived,
                        separator,
                        visibility: None,
                    });
                }
                Element::Keyword => {
                    if let Some(value) = startup_value(parse.text()) {
                        outline
                            .startup
                            .push(range.start + value.start..range.start + value.end);
                    }
                }
                Element::BlockBegin => {
                    // Its place among the blocks, before those it holds; its end comes with
                    // its closing line.
                    open_blocks.push(outline.blocks.len());
                    outline.blocks.push(Container {
                        range: range.clone(),
                        opening_end: range.end,
                    });
                    src = src_language(parse.text()).map(|language| {
                        (
                            range.start,
                            parse.line.next,
                            language.map(|l| range.start + l.start..range.start + l.end),
                        )
                    });
                }
                Element::BlockEnd => {
                    if let Some(block) = open_blocks.pop().and_then(|at| outline.blocks.get_mut(at))
                    {
                        block.range.end = range.end;
                    }
                    if let Some((start, body, language)) = src.take() {
                        outline.src_blocks.push(SrcBlock {
                            range: start..range.end,
                            body: body..range.start,
                            language,
                        });
                    }
                }
                Element::DrawerBegin => drawer = Some((range.start, range.end)),
                Element::DrawerEnd => {
                    if let Some((start, opening_end)) = drawer.take() {
                        outline.drawers.push(Container {
                            range: start..range.end,
                            opening_end,
                        });
                    }
                }
                _ => {}
            }
            properties.line(&mut outline, &at, &seen, parse.text());
        }
        // A block that nothing closed, which the parser does not open, is no block.
        outline
            .blocks
            .retain(|block| block.range.end > block.opening_end);
        (outline, parse.work())
    }
}

/// Notes whether `line`, at `range`, is blank, spaces and tabs only, in `blank`, the last two
/// lines read; and gives the one before the last of two blank lines right before it.
fn note_blank(
    blank: &mut [Option<Range<usize>>; 2],
    line: &str,
    range: &Range<usize>,
) -> Option<Range<usize>> {
    let separator = match blank {
        [Some(before), Some(_)] => Some(before.clone()),
        _ => None,
    };
    if line.bytes().all(|byte| byte == b' ' || byte == b'\t') {
        *blank = [blank[1].take(), Some(range.clone())];
    } else {
        *blank = [None, None];
    }
    separator
}

/// If `line` is a `#+STARTUP:` keyword, the bytes of what it says after the colon. The key's
/// case does not count, as in Org.
fn startup_value(line: &str) -> Option<Range<usize>> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let key = line.get(indent..indent + "#+startup:".len())?;
    key.eq_ignore_ascii_case("#+startup:")
        .then_some(indent + key.len()..line.len())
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
