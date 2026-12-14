//! The stream log (ADR 0312, section 3): every line of a session in one count, kept in memory
//! until no owner can need it.
//!
//! Must not depend on: `serve` or `start`; it holds lines and numbers, and parses none.
//!
//! - A line is kept while it is unacked, pinned, or at or past the floor. One that is acked,
//!   unpinned and below the floor goes at once.
//! - Past [`LOG_BOUND`] bytes, acked and unpinned lines at or past the floor go too, oldest
//!   first, and a gap takes the place of each run that went. Unacked and pinned lines never go:
//!   when they alone fill the bound, the log is full, and the host stops reading `claude`'s
//!   output until an ack.
//! - Standard error keeps its last [`KEPT_STDERR`] bytes, whatever was acked, and is never
//!   pinned.
//! - The end is pinned as it is logged, past the pins' limit if need be: the next owner must
//!   learn how `claude` ended.

use std::collections::{BTreeSet, VecDeque};

use crate::limits::{KEPT_STDERR, LOG_BOUND, MAX_PINS};
use crate::wire::{Kind, Line};

#[cfg(test)]
mod tests;

/// The stream log.
#[derive(Debug)]
pub(crate) struct Log {
    /// The lines kept, by their numbers, rising.
    lines: VecDeque<Line>,
    /// The number the next line gets; the first is 1.
    next: u64,
    /// Every line up to this one is applied by an owner; 0 for none.
    acked: u64,
    /// The first line of the turn under way; 0 keeps every line.
    floor: u64,
    pins: BTreeSet<u64>,
    /// The bytes of the lines kept.
    bytes: usize,
    /// The bytes of standard error kept.
    stderr: usize,
    /// The most bytes kept: [`LOG_BOUND`], less in tests.
    bound: usize,
}

impl Log {
    pub(crate) fn new() -> Self {
        Self::bounded(LOG_BOUND)
    }

    pub(crate) fn bounded(bound: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            next: 1,
            acked: 0,
            floor: 0,
            pins: BTreeSet::new(),
            bytes: 0,
            stderr: 0,
            bound,
        }
    }

    /// Logs a line of `kind`, and returns it as logged.
    pub(crate) fn push(&mut self, kind: Kind, bytes: Vec<u8>) -> Line {
        let line = Line {
            seq: self.next,
            kind,
            bytes,
        };
        self.next += 1;
        self.bytes += line.bytes.len();
        if matches!(kind, Kind::End(_)) {
            self.pins.insert(line.seq);
        }
        self.lines.push_back(line.clone());
        self.trim();
        line
    }

    /// Every line up to `seq` is applied. A number past the last line counts as the last.
    pub(crate) fn ack(&mut self, seq: u64) {
        self.acked = self.acked.max(seq.min(self.next - 1));
        self.trim();
    }

    /// Keeps the line `seq` for the next owner. False if it is not kept, is standard error, or
    /// the pins are full.
    pub(crate) fn pin(&mut self, seq: u64) -> bool {
        let pinnable = self
            .find(seq)
            .is_some_and(|at| self.lines[at].kind != Kind::Err);
        if !pinnable || (self.pins.len() >= MAX_PINS && !self.pins.contains(&seq)) {
            return false;
        }
        self.pins.insert(seq);
        true
    }

    pub(crate) fn unpin(&mut self, seq: u64) {
        self.pins.remove(&seq);
        self.trim();
    }

    /// Sets the floor: `seq` and every later line are kept.
    pub(crate) fn set_floor(&mut self, seq: u64) {
        self.floor = seq;
        self.trim();
    }

    pub(crate) fn floor(&self) -> u64 {
        self.floor
    }

    pub(crate) fn pins(&self) -> Vec<u64> {
        self.pins.iter().copied().collect()
    }

    /// Whether only lines that must stay fill the bound: reading `claude`'s output waits.
    pub(crate) fn full(&self) -> bool {
        self.bytes >= self.bound
    }

    /// Whether every line logged, its end too, is acked.
    pub(crate) fn all_acked(&self) -> bool {
        self.acked + 1 >= self.next
    }

    /// What a new owner is given: every line kept, rising.
    pub(crate) fn replay(&self) -> impl Iterator<Item = &Line> {
        self.lines.iter()
    }

    fn find(&self, seq: u64) -> Option<usize> {
        self.lines.binary_search_by_key(&seq, |line| line.seq).ok()
    }

    /// Drops what no owner can need, then what the bounds take.
    fn trim(&mut self) {
        let (acked, floor) = (self.acked, self.floor);
        let pins = &self.pins;
        let mut dropped = 0;
        self.lines.retain(|line| {
            let keep = line.seq > acked || pins.contains(&line.seq) || line.seq >= floor;
            if !keep {
                dropped += line.bytes.len();
            }
            keep
        });
        self.bytes -= dropped;
        self.recount_stderr();
        self.trim_stderr();
        self.trim_to_bound();
        self.recount_stderr();
    }

    fn recount_stderr(&mut self) {
        self.stderr = self
            .lines
            .iter()
            .filter(|line| line.kind == Kind::Err)
            .map(|line| line.bytes.len())
            .sum();
    }

    /// Standard error past its share goes, oldest first, acked or not.
    fn trim_stderr(&mut self) {
        while self.stderr > KEPT_STDERR {
            let Some(at) = self.lines.iter().position(|line| line.kind == Kind::Err) else {
                break;
            };
            let gone = self.lines.remove(at).map_or(0, |line| line.bytes.len());
            self.stderr -= gone;
            self.bytes -= gone;
        }
    }

    /// Past the bound, acked and unpinned lines go, oldest first, each run as one gap.
    fn trim_to_bound(&mut self) {
        let mut at = 0;
        while self.bytes > self.bound && at < self.lines.len() {
            let line = &self.lines[at];
            let droppable = line.seq <= self.acked
                && !self.pins.contains(&line.seq)
                && !matches!(line.kind, Kind::Gap { .. } | Kind::End(_));
            if !droppable {
                at += 1;
                continue;
            }
            let gone = std::mem::take(&mut self.lines[at].bytes).len();
            self.bytes -= gone;
            let merged = at > 0
                && matches!(self.lines[at - 1].kind, Kind::Gap { .. })
                && self.lines[at - 1].seq <= self.acked;
            if merged {
                self.lines.remove(at);
                if let Kind::Gap { lines, bytes } = &mut self.lines[at - 1].kind {
                    *lines += 1;
                    *bytes += gone as u64;
                }
            } else {
                self.lines[at].kind = Kind::Gap {
                    lines: 1,
                    bytes: gone as u64,
                };
                at += 1;
            }
        }
    }
}
