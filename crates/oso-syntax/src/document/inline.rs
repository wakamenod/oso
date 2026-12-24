//! Markdown's nested text: which of the nodes Markdown's injection query finds the inline
//! grammar parses, and which are fenced code another grammar parses ([`super::fence`]); the
//! parsing and painting are [`super::nested`]'s (ADR 0111).
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and the block tree, and runs
//! only on the worker.
//!
//! - An inline node longer than [`MAX_INLINE_BYTES`] stays plain: the inline grammar recurses as
//!   links nest, and deeply nested inline links overflow a thread's stack, which aborts the
//!   process (ADR 0111, as built).
//! - The grammar knows only ASCII's punctuation, and takes a star after a Chinese, Japanese or
//!   Korean letter for one that closes. In strong text it is given commas for the letter before
//!   a star that opens ([`stand_ins`]).

use std::borrow::Cow;
use std::ops::Range;

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::is_upright;
use tree_sitter::Node;

use super::fence;
use super::nested::{Found, own_ranges};

/// The longest inline node parsed, in bytes. A 16 KiB node of the worst nesting found needs
/// about 512 KiB of stack, and step 4 gives the worker 8 MiB (ADR 0111, as built).
pub(crate) const MAX_INLINE_BYTES: usize = 16 << 10;

/// What another grammar parses of `node`, which Markdown's injection query found: a fence's
/// code, an inline node short enough, or nothing.
pub(super) fn found<'tree>(text: &Rope, node: Node<'tree>) -> Found<'tree> {
    if let Some((content, language)) = fence::injectable(text, node) {
        Found::Code(own_ranges(content), language)
    } else if node.kind() == fence::KIND || node.byte_range().len() > MAX_INLINE_BYTES {
        // A fence no grammar parses here, or an inline node too long.
        Found::Skip
    } else {
        Found::Inline(node)
    }
}

/// The letters of `ranges`, an inline node's, that the grammar is given as punctuation
/// ([`reader`]): one no font slants, right before a single star that opens emphasis inside
/// strong text, with no blank between them. The grammar takes that star for one that closes,
/// as it is not after a blank or a mark of ASCII's, and then finds no strong text at all.
///
/// Which stars are open is counted, not parsed: a wrong count gives the look of today. A letter
/// right after a star stays, as the grammar opens nothing between a letter and a mark.
pub(super) fn stand_ins(text: &Rope, ranges: &[tree_sitter::Range]) -> Vec<Range<usize>> {
    let (Some(first), Some(last)) = (ranges.first(), ranges.last()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let (mut strong, mut emphasis) = (false, false);
    // The two characters before the run of stars, and the run.
    let (mut before, mut last_char) = (' ', ' ');
    let mut stars = 0_usize;
    let mut at = first.start_byte;
    let chunks = text.chunks_in_range(at..last.end_byte);
    for c in chunks.flat_map(str::chars).chain([' ']) {
        if c == '*' {
            stars += 1;
        } else {
            if stars == 1 && strong && !emphasis && before != '*' && is_upright(last_char) {
                let end = at - 1;
                found.push(end - last_char.len_utf8()..end);
            }
            strong ^= stars >= 2;
            emphasis ^= stars % 2 == 1;
            before = if stars > 0 { '*' } else { last_char };
            last_char = c;
            stars = 0;
        }
        at += c.len_utf8();
    }
    found
}

/// As [`super::reader`], with a comma for each byte of `stand_ins`, in order: as many bytes, so
/// that every node is where it is in `text`.
pub(super) fn reader<'text>(
    text: &'text Rope,
    tail: &'static str,
    stand_ins: &'text [Range<usize>],
) -> impl FnMut(usize, tree_sitter::Point) -> Cow<'text, [u8]> + 'text {
    let mut read = super::reader(text, tail);
    move |byte, point| {
        // The parser may ask from inside a letter it was given as commas.
        let start = text.clip_offset(byte, Bias::Left);
        let chunk = read(start, point).get(byte - start..).unwrap_or_default();
        let end = byte + chunk.len();
        let next = stand_ins.partition_point(|letter| letter.end <= byte);
        let mut given = Cow::Borrowed(chunk);
        for letter in stand_ins[next..]
            .iter()
            .take_while(|letter| letter.start < end)
        {
            let part = letter.start.max(byte) - byte..letter.end.min(end) - byte;
            given.to_mut()[part].fill(b',');
        }
        given
    }
}
