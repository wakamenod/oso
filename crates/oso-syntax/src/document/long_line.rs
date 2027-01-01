//! Long lines: a text with a line longer than [`MAX_LINE_BYTES`] is not parsed, and stays plain
//! (ADR 0147). Such lines are minified or generated code, whose dense tokens make a tree of
//! about 100 times the text, against about 40 for source.
//!
//! Must not depend on: buffers, windows or faces; it sees a rope and splices, and runs only on
//! the worker.
//!
//! - The whole text is looked through once, before a parse from nothing, in one go: so it reads
//!   little of each chunk, which for source is a line or two of about 1 KB.
//! - An edit is checked on the lines it touched only, as no other line changed.

use oso_core::rope::{MAX_CHUNK_BYTES, Rope};
use oso_core::syntax::Splice;

/// The longest line parsed, in bytes, without its line break: a piece's size. Source lines are
/// far shorter, and a minified bundle's run to hundreds of KB (measured in ADR 0147's As built).
pub(crate) const MAX_LINE_BYTES: usize = 16 << 10;

/// Whether some line of `text` is longer than `max` bytes, which is no less than a chunk holds: so
/// a line within a chunk is short, and only what comes before the chunk's first line break and
/// after its last is read.
pub(super) fn any(text: &Rope, max: usize) -> bool {
    debug_assert!(max >= MAX_CHUNK_BYTES, "a line within a chunk is too long");
    let is_break = |byte: &u8| *byte == b'\n';
    let mut run = 0;
    for chunk in text.chunks() {
        let bytes = chunk.as_bytes();
        let first = bytes.iter().position(is_break);
        if run + first.unwrap_or(bytes.len()) > max {
            return true;
        }
        // A chunk with no break was read whole already.
        run = match first.and_then(|_| bytes.iter().rposition(is_break)) {
            Some(last) => bytes.len() - last - 1,
            None => run + bytes.len(),
        };
    }
    false
}

/// Whether a line `splices` touched in `after`, the text they made, is longer than `max` bytes.
/// The splices are ascending and apart, in the text before them.
pub(super) fn touched(after: &Rope, splices: &[Splice], max: usize) -> bool {
    let mut delta = 0isize;
    splices.iter().any(|splice| {
        let start = splice.start.saturating_add_signed(delta).min(after.len());
        delta += splice.new_len as isize - splice.old_len as isize;
        let end = (start + splice.new_len).min(after.len());
        let (first, last) = (
            after.offset_to_point(start).row,
            after.offset_to_point(end).row,
        );
        (first..=last).any(|row| after.line_len(row) > max)
    })
}

#[cfg(test)]
mod tests {
    use oso_core::rope::Rope;
    use oso_core::syntax::Splice;

    use super::{MAX_LINE_BYTES, any, touched};

    #[test]
    fn a_line_past_the_limit_is_found_in_any_chunk() {
        let at_limit = "x".repeat(MAX_LINE_BYTES);
        let any = |text: &str| any(&Rope::from(text), MAX_LINE_BYTES);
        assert!(!any(&format!("a\n{at_limit}\nb")));
        let past = format!("{}\n{at_limit}y\n", "short line\n".repeat(500));
        assert!(any(&past));
        // The last line, with no break after it.
        assert!(any(&format!("a\n{at_limit}y")));
    }

    #[test]
    fn a_line_is_judged_wherever_its_breaks_are_in_the_chunks() {
        for before in [0, 1, 500, 1007, 1008, 1009, 3000] {
            for len in [MAX_LINE_BYTES - 1, MAX_LINE_BYTES, MAX_LINE_BYTES + 1] {
                for after in ["", "\n", "\n\nb\n", "\nshort\nlines\nafter it"] {
                    for filler in ["y\n", "a longer line of source\n"] {
                        let filler = filler.repeat(before / filler.len() + 1);
                        let text = format!("{}\n{}{after}", &filler[..before], "x".repeat(len));
                        let expected = text.split('\n').any(|line| line.len() > MAX_LINE_BYTES);
                        assert_eq!(any(&Rope::from(text.as_str()), MAX_LINE_BYTES), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn an_edit_is_judged_on_the_lines_it_touched() {
        let half = "x".repeat(MAX_LINE_BYTES / 2 + 1);
        let before = format!("{half}\n{half}\n");
        // Deleting the line break between the halves makes one line past the limit.
        let joined = format!("{half}{half}\n");
        let splice = Splice {
            start: half.len(),
            old_len: 1,
            new_len: 0,
        };
        assert!(touched(
            &Rope::from(joined.as_str()),
            &[splice],
            MAX_LINE_BYTES
        ));
        // A key elsewhere touches only short lines.
        let typed = format!("{half}\n{half}\nz");
        let key = Splice {
            start: before.len(),
            old_len: 0,
            new_len: 1,
        };
        assert!(!touched(
            &Rope::from(typed.as_str()),
            &[key],
            MAX_LINE_BYTES
        ));
    }
}
