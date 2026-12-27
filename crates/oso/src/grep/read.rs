//! Reading one file for a project's search (ADR 0114): in blocks cut at a line's end, each
//! matched against the search's query.
//!
//! Must not depend on: `app`, winit or the UI thread; this reads what it is given, and opens
//! nothing.

use std::io::Read;
use std::ops::Range;

use oso_core::project::{BLOCK, LineHit, LineQuery, MAX_LINE};

/// What takes the matching lines of a file.
pub(crate) trait Hit {
    /// Takes a line: its number from 1, the offset of its start in the file, its bytes and where
    /// its first match is. It says whether to go on.
    fn hit(&mut self, line: usize, offset: u64, bytes: &[u8], first: Range<usize>) -> bool;

    /// The whole lines of `block`, from `offset` in the file, were searched, and their matching
    /// ones taken.
    fn searched(&mut self, _block: &[u8], _offset: u64) {}

    /// Whether a query of nothing, or of what a line must not hold only, finds every line that is
    /// not empty.
    fn lists_every_line(&self) -> bool {
        false
    }
}

impl<F: FnMut(usize, u64, &[u8], Range<usize>) -> bool> Hit for F {
    fn hit(&mut self, line: usize, offset: u64, bytes: &[u8], first: Range<usize>) -> bool {
        self(line, offset, bytes, first)
    }
}

/// The most bytes a searcher's block keeps between files; one grown for a long line gives the
/// rest back.
const KEPT_BLOCK: usize = 4 * BLOCK;

/// Reads `file` into `block`, a buffer the searcher keeps from file to file, in blocks of
/// [`BLOCK`] bytes cut at a line's end, handing each line that matches `query` to `hit`, until
/// `hit` says no more or `live` says the search is over, which is asked before each block. A
/// line longer than a block grows it, up to [`MAX_LINE`]; past that the rest of the file is
/// skipped. A NUL byte stops the file, keeping the lines before its own. `false` if reading
/// failed, so that the search says it left some out.
pub(crate) fn search_file(
    mut file: impl Read,
    query: &LineQuery,
    live: &dyn Fn() -> bool,
    hit: &mut dyn Hit,
    block: &mut Vec<u8>,
) -> bool {
    block.clear();
    let read = read_blocks(&mut file, query, live, hit, block);
    block.clear();
    if block.capacity() > KEPT_BLOCK {
        block.shrink_to(BLOCK);
    }
    read
}

fn read_blocks(
    file: &mut impl Read,
    query: &LineQuery,
    live: &dyn Fn() -> bool,
    hit: &mut dyn Hit,
    block: &mut Vec<u8>,
) -> bool {
    // The number of the block's first line, from 1.
    let mut first_line = 1;
    // The offset of the block's first byte in the file.
    let mut start: u64 = 0;
    let mut ended = false;
    // How much of the block was looked at for a NUL and a line break.
    let mut scanned = 0;
    loop {
        if !live() {
            return true;
        }
        // Read until the block holds a whole block's bytes past what was carried, or the file
        // ends. It never holds more than the longest line read, so a longer one never fits.
        // Reading to the end of a bound fills the buffer without clearing it first.
        let wanted = (block.len() + BLOCK).min(MAX_LINE) - block.len();
        if !ended && wanted > 0 {
            match (&mut *file).take(wanted as u64).read_to_end(block) {
                Ok(read) => ended = read < wanted,
                Err(_) => return false,
            }
        }
        // A NUL stops the file: only the lines before its own are searched. What was looked at
        // already holds neither a NUL nor a line break.
        let nul = block[scanned..]
            .contains(&0)
            .then(|| block[scanned..].iter().position(|&byte| byte == 0))
            .flatten()
            .map(|at| scanned + at);
        let (searched, last) = match nul {
            Some(at) => {
                let newline = block[..at].iter().rposition(|&byte| byte == b'\n');
                (newline.map_or(0, |newline| newline + 1), true)
            }
            None if ended => (block.len(), true),
            None => match block[scanned..].iter().rposition(|&byte| byte == b'\n') {
                Some(newline) => (scanned + newline + 1, false),
                // One line longer than a block: it grows, up to its bound.
                None if block.len() < MAX_LINE => {
                    scanned = block.len();
                    continue;
                }
                None => return true,
            },
        };
        let mut more = true;
        let every = hit.lists_every_line();
        let take = |found: LineHit| {
            if more {
                let bytes = &block[found.range.clone()];
                let offset = start + found.range.start as u64;
                more = hit.hit(first_line + found.line, offset, bytes, found.first);
            }
        };
        let breaks = if every {
            query.find_listed_in_block(&block[..searched], take)
        } else {
            query.find_in_block(&block[..searched], take)
        };
        hit.searched(&block[..searched], start);
        if last || !more {
            return true;
        }
        first_line += breaks;
        start += searched as u64;
        block.drain(..searched);
        scanned = block.len();
    }
}
