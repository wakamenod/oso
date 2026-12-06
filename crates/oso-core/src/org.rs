//! Org's syntax, read line by line (ADR 0228): each line's kind, a line's inline markup, and a
//! document's outline of headings, src blocks and drawers, for highlighting, folding and
//! tangling to share.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs: reading Org
//! here evaluates nothing, fetches nothing and reads no file.
//!
//! Hand-written from Org's syntax document and its observed behaviour; no Org Lisp is copied.
//! Every function is linear in the text it reads, whatever the text: a block or drawer that a
//! line opens is closed by the first matching line before the next heading, found through an
//! index that is read forward once (see `scan`), and a line's markup is found by cursors that
//! only move forward (see `markup`).

use std::ops::Range;

use crate::rope::Rope;

pub(crate) mod conceal;
pub(crate) mod element;
mod line;
mod list;
mod markup;
mod outline;
mod parse;
mod reader;
mod scan;
pub mod tangle;
mod visibility;

pub(crate) use list::cycle::{ItemCycle, cycle_item_indentation};
pub(crate) use list::write::line_edits;
pub(crate) use outline::level::cycle_level;

pub use markup::{Inline, inline};
pub use outline::{Container, Headline, Outline, SrcBlock};
#[cfg(test)]
pub(crate) use visibility::state_folds;
pub use visibility::{
    Cycle, Cycled, Detail, Hidden, Shown, Startup, Visibility, cycle, cycle_item, global_folds,
    show_context,
};

/// The most bytes of an Org src block that is highlighted as its language, its `#+begin_src`
/// and `#+end_src` lines included (ADR 0228): a larger one stays plain. A block at 64 KiB took
/// up to 16 ms, past half the worker's slice, which can stop a document as too slow (step 4).
pub const MAX_SRC_BYTES: usize = 32 * 1024;

/// The kind of one line of Org. Offsets are bytes in the rope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Element {
    /// A heading: `*`s at the line's start, then a space.
    Heading {
        /// How many stars it has.
        level: usize,
        /// Its TODO keyword, `TODO` or `DONE`, Org's defaults; `#+TODO` lines are not read.
        todo: Option<Range<usize>>,
        /// Its tags at the line's end, `:a:b:`, colons included.
        tags: Option<Range<usize>>,
    },
    /// `#+KEY: VALUE`.
    Keyword,
    /// `#+begin_NAME` of a block closed by its `#+end_NAME` before the next heading.
    BlockBegin,
    /// The `#+end_NAME` that closes a block.
    BlockEnd,
    /// `:NAME:` of a drawer closed by `:END:` before the next heading.
    DrawerBegin,
    /// The `:END:` that closes a drawer.
    DrawerEnd,
    /// `:KEY: VALUE` in a properties drawer.
    Property,
    /// A list item's first line: `-`, `+`, an indented `*`, `N.` or `N)`, then white space.
    ListItem,
    /// A table's row: `|` first.
    TableRow,
    /// A comment: `#` then a space, or alone.
    Comment,
    /// Anything else: a paragraph's line, a blank line, a line in a src, example, export,
    /// comment or verse block, and a block's or drawer's opening line that nothing closes.
    Text,
}

/// The lines of `rope` that `range` touches, each with its kind, in order: a line's range is
/// without its line break, an empty range gives the line it is in, and a range to the end of
/// the text gives the empty line after a last line break.
///
/// The line `range` starts in is read as outside every block and drawer, so a caller starting
/// in one starts at its opening line, or at a heading. A line's kind then depends only on the
/// text: what closes a block or drawer is looked for past `range`'s end, up to the next heading,
/// as Org does. So one call may read on to the next heading, or to the end of a text with none:
/// a caller that reads a document in pieces reads its blocks from one [`Outline`] of it.
pub fn lines(
    rope: &Rope,
    range: Range<usize>,
) -> impl Iterator<Item = (Range<usize>, Element)> + '_ {
    let start = rope.clip_offset(range.start, crate::sum_tree::Bias::Left);
    let start = rope.line_start(rope.offset_to_point(start).row);
    // A range to the end takes in the empty line after a last line break.
    let end = if range.end >= rope.len() {
        usize::MAX
    } else {
        range.end
    };
    parse::Parse::new(rope, start, end)
}

#[cfg(test)]
mod cost_tests;
#[cfg(test)]
mod markup_tests;
#[cfg(test)]
mod tests;
