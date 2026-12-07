//! Blocks as Org's fontification reads them (`org-fontify-meta-lines-and-blocks`), for the
//! glyphs it leaves out of src, export and example blocks (ADR 0240) and the band drawn behind
//! them (ADR 0228, step 13).
//!
//! Must not depend on: `org`, `buffer` or the renderer.
//!
//! This differs from the lesser blocks `org-indent-mode` reads ([`super::LESSER`]):
//!
//! - A block opens at `#+begin_NAME`, NAME its letters, any case, after leading blanks, and
//!   whatever follows them. It runs to the first later line that is a heading, or stars and
//!   other whitespace (a tab, the line's end, U+00A0), or `#+end_NAME` with no letter or digit
//!   after NAME; it opens nothing if none comes.
//! - Blocks do not nest: a `#+begin_` inside one is its text. Past a `#+begin_` that ends
//!   nowhere, no block opens: Org's matcher gives up there for the rest of what it fontifies,
//!   the whole buffer here, a stretch of it on Emacs's screen (ADR 0240).
//! - Org takes the display properties off a src, export or example block from its first line
//!   to its last, so that a heading that ends one keeps no glyph.

use std::ops::Range;

use super::{Bytes, LinePrefixes, MOST_RUNS, Run};
use crate::sum_tree::Bias;

/// The blocks Org fontifies as their own text, `org-protecting-blocks`.
const PROTECTING: [&str; 3] = ["src", "export", "example"];

/// A `#+begin_NAME` or `#+end_NAME` line as Org's fontification reads it: its name's letters,
/// lowercased, hashed, as a name may be any word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Font {
    name: u64,
    end: bool,
}

impl Font {
    /// The block line `head`, a line's first bytes past its leading blanks, is, if it is one.
    pub(super) fn read(head: &[u8]) -> Option<Self> {
        let rest = head.strip_prefix(b"#+")?;
        let starts = |word: &str| {
            let len = word.len();
            (rest.len() >= len && rest[..len].eq_ignore_ascii_case(word.as_bytes())).then_some(len)
        };
        let (end, rest) = match (starts("begin_"), starts("end_")) {
            (Some(len), _) => (false, &rest[len..]),
            (_, Some(len)) => (true, &rest[len..]),
            _ => return None,
        };
        let letters = rest
            .iter()
            .take_while(|byte| byte.is_ascii_alphabetic())
            .count();
        // An end's name ends a word; a digit goes on with it.
        let ends_word = !rest.get(letters).is_some_and(u8::is_ascii_digit);
        (letters > 0 && (!end || ends_word)).then(|| Self {
            name: hash(&rest[..letters]),
            end,
        })
    }

    fn protecting(self) -> bool {
        PROTECTING
            .iter()
            .any(|name| hash(name.as_bytes()) == self.name)
    }
}

/// FNV-1a of `name`'s letters, lowercased.
fn hash(name: &[u8]) -> u64 {
    name.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(0x0100_0000_01b3)
    })
}

impl LinePrefixes {
    /// Whether the line that starts at `start` is in a src, export or example block as Org
    /// fontifies it, or is a heading that ends one. O(log n) plus the block lines of its
    /// section, at most [`MOST_RUNS`] runs, and those after it to its block's end.
    pub(crate) fn in_protecting_block(&self, start: usize) -> bool {
        let mut back = self.tree.cursor::<Bytes>();
        back.seek(&Bytes(start), Bias::Right);
        // A heading ends any block open before it.
        let heading = matches!(back.item(), Some(Run::Heading { .. })) && back.start().0 == start;
        let mut marks = Vec::new();
        for _ in 0..MOST_RUNS {
            if !back.prev() {
                break;
            }
            match back.item() {
                Some(Run::Heading { .. } | Run::Stop(_)) | None => break,
                Some(&Run::Block { font, .. }) => marks.extend(font),
                Some(Run::Gap(_)) => {}
            }
        }
        marks.reverse();
        let mut open: Option<Font> = None;
        for (index, mark) in marks.iter().enumerate() {
            match open {
                Some(begin) if mark.end && mark.name == begin.name => open = None,
                None if !mark.end => {
                    let closes = |other: &Font| other.end && other.name == mark.name;
                    let ends = heading
                        || marks[index + 1..].iter().any(closes)
                        || self.ends_after(start, mark.name);
                    if !ends {
                        // Org's fontification reads no block past one that ends nowhere.
                        return false;
                    }
                    open = Some(*mark);
                }
                _ => {}
            }
        }
        open.is_some_and(Font::protecting)
    }

    /// The src, export and example blocks as Org fontifies them that meet `range`, in order: each
    /// from its `#+begin_NAME` line's start to past its `#+end_NAME` line, or to the heading or
    /// stop that ends it, which is no line of it. O(log n) plus the runs from the section
    /// before `range` to its end, at most [`MOST_RUNS`] of them back and twice that ahead.
    pub(crate) fn protecting_blocks(&self, range: Range<usize>) -> Vec<Range<usize>> {
        // Back to where the section starts: a heading or a stop ends any block open before it.
        let mut back = self.tree.cursor::<Bytes>();
        back.seek(&Bytes(range.start), Bias::Right);
        let mut from = back.start().0;
        for _ in 0..MOST_RUNS {
            if !back.prev() {
                break;
            }
            from = back.start().0;
            if matches!(back.item(), Some(Run::Heading { .. } | Run::Stop(_))) {
                break;
            }
        }
        let mut blocks = Vec::new();
        let mut keep = |begin: Font, block: Range<usize>| {
            if begin.protecting() && block.start < range.end && block.end > range.start {
                blocks.push(block);
            }
        };
        let mut ahead = self.tree.cursor::<Bytes>();
        ahead.seek(&Bytes(from), Bias::Right);
        let mut open: Option<(Font, usize)> = None;
        for _ in 0..MOST_RUNS.saturating_mul(2) {
            let (Some(&run), at) = (ahead.item(), ahead.start().0) else {
                break;
            };
            if at >= range.end && open.is_none() {
                break;
            }
            match run {
                Run::Heading { .. } | Run::Stop(_) => {
                    if let Some((begin, start)) = open.take() {
                        keep(begin, start..at);
                    }
                }
                Run::Block {
                    font: Some(font),
                    bytes,
                    ..
                } => match open {
                    Some((begin, start)) if font.end && font.name == begin.name => {
                        open = None;
                        keep(begin, start..at + bytes);
                    }
                    None if !font.end => {
                        // Org's fontification reads no block past one that ends nowhere.
                        if !self.ends_after(at + bytes, font.name) {
                            break;
                        }
                        open = Some((font, at));
                    }
                    _ => {}
                },
                Run::Gap(_) | Run::Block { .. } => {}
            }
            ahead.next();
        }
        blocks
    }

    /// Whether a heading, or a `#+end_NAME` of block `name`, comes after the line at `start`.
    fn ends_after(&self, start: usize, name: u64) -> bool {
        let mut ahead = self.tree.cursor::<Bytes>();
        ahead.seek(&Bytes(start), Bias::Right);
        for _ in 0..MOST_RUNS {
            match ahead.item() {
                None => return false,
                Some(Run::Heading { .. } | Run::Stop(_)) => return true,
                Some(Run::Block {
                    font: Some(font), ..
                }) if font.end && font.name == name => return true,
                _ => ahead.next(),
            }
        }
        false
    }
}
