//! What stands around each line a list's search found (ADR 0368, "Finding the place again").
//!
//! Must not depend on: `app`, winit or the UI thread; this reads what it is handed.
//!
//! - It hashes only the lines beside one found, and each block's last line, whose next line comes
//!   with the next block.

use std::ops::Range;

use oso_core::decode::BOM;
use oso_core::editor::{LineHash, LineHasher, Neighbours, ResultLine};

/// The lines around those found in one file, whose blocks it is handed in order.
pub(super) struct Near<'a> {
    hasher: &'a LineHasher,
    /// Where each line found since the last block starts in the file, in order.
    found: Vec<u64>,
    /// The last line of the blocks before.
    last: Option<LineHash>,
    /// The last block's last line was found: the line after it is still to come.
    waits: bool,
}

/// The line of `block` that starts at `start`, with no `\n`.
fn line_at(block: &[u8], start: usize) -> &[u8] {
    let rest = &block[start..];
    let end = rest.iter().position(|&byte| byte == b'\n');
    &rest[..end.unwrap_or(rest.len())]
}

/// The line of `block` that ends before `end`, which is after its line break.
fn line_before(block: &[u8], end: usize) -> &[u8] {
    let line = &block[..end - 1];
    let start = line.iter().rposition(|&byte| byte == b'\n');
    &line[start.map_or(0, |at| at + 1)..]
}

impl<'a> Near<'a> {
    pub(super) fn new(hasher: &'a LineHasher) -> Self {
        Self {
            hasher,
            found: Vec::new(),
            last: None,
            waits: false,
        }
    }

    /// The line that starts at `offset` in the file was found.
    pub(super) fn found(&mut self, offset: u64) {
        self.found.push(offset);
    }

    /// The whole lines of `block`, from `offset` in the file, were searched, and `lines` are the
    /// ones found in the file so far: they get what stands around them.
    pub(super) fn searched(&mut self, block: &[u8], offset: u64, lines: &mut [ResultLine]) {
        if block.is_empty() {
            return;
        }
        // A buffer has no byte order mark.
        let mark = if offset == 0 && block.starts_with(BOM) {
            BOM.len()
        } else {
            0
        };
        let hash = |range: Range<usize>| self.hasher.of(&block[range]);
        let before = lines.len() - self.found.len();
        if std::mem::take(&mut self.waits)
            && let Some(line) = before.checked_sub(1).and_then(|last| lines.get_mut(last))
        {
            line.followed_by(self.hasher.of(line_at(block, 0)));
        }
        for (line, start) in lines[before..].iter_mut().zip(self.found.drain(..)) {
            let start = usize::try_from(start - offset).unwrap_or(0);
            let next = start + line_at(block, start).len() + 1;
            let above = if start == 0 {
                self.last
            } else {
                let above = line_before(block, start);
                let from = start - 1 - above.len();
                Some(hash(
                    if from == 0 {
                        mark.min(above.len())
                    } else {
                        from
                    }..start - 1,
                ))
            };
            line.stands_between(Neighbours {
                before: above,
                after: (next < block.len()).then(|| self.hasher.of(line_at(block, next))),
            });
            self.waits = next == block.len();
        }
        let end = block.len() - usize::from(block.ends_with(b"\n"));
        let start = end
            - block[..end]
                .iter()
                .rev()
                .take_while(|&&byte| byte != b'\n')
                .count();
        self.last = Some(hash(if start == 0 { mark.min(end) } else { start }..end));
    }
}

#[cfg(test)]
#[path = "near_tests.rs"]
mod tests;
