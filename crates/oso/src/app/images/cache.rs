//! Decoded pixels kept in oso (ADR 0231, step 4d): each picture the view helper gave, by its
//! buffer, the buffer's revision, the box it was asked to fit and its frame, so that a window
//! shown again, a second window at the same size and an animation played again take their
//! pixels from here and ask the helper nothing.
//!
//! Must not depend on: the viewer, the views or the editor; it only keeps pixels and counts
//! their bytes.
//!
//! - One budget, [`BUDGET`], counts every entry, those views show now among them: a view's
//!   picture and its entry share one `Arc`, so nothing is counted twice.
//! - Past it, entries no window drew in the last frame leave first, least recently used first,
//!   then those drawn, least recently used first. An entry larger than the budget is not kept.
//! - Each put gives its pixels a version, from one counter, which a view that shows them gives
//!   the renderer: the same pixels shown again keep their version, so the renderer may use the
//!   texture it kept, and no other pixels ever have it.

use std::collections::HashMap;
use std::sync::Arc;

use oso_core::buffer::BufferId;

/// The bytes of pixels kept in all.
pub(super) const BUDGET: u64 = 256 << 20;

/// What a picture's pixels are kept by: the answer to a decode is the same for these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub(super) buffer: BufferId,
    /// The buffer's revision its file was read at.
    pub(super) revision: u64,
    /// The box it was asked to fit.
    pub(super) asked: (u32, u32),
    pub(super) frame: u32,
}

/// A decoded picture: its size, its premultiplied RGBA and its frame's delay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Pixels {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgba: Arc<[u8]>,
    pub(super) delay_ms: u32,
}

impl Pixels {
    fn bytes(&self) -> u64 {
        self.rgba.len() as u64
    }
}

#[derive(Debug)]
struct Entry {
    pixels: Pixels,
    /// The version the put gave them.
    version: u64,
    /// When it was last put or taken, on the cache's clock.
    used: u64,
    /// The frame a window last drew it in, if one did.
    drawn: Option<u64>,
}

/// The pixels kept, within [`BUDGET`].
#[derive(Debug, Default)]
pub(super) struct Cache {
    entries: HashMap<Key, Entry>,
    bytes: u64,
    /// Counts puts and takes, for least recently used.
    clock: u64,
    /// Counts frames, for what was drawn in the last.
    frame: u64,
    /// The version the last put gave.
    version: u64,
}

impl Cache {
    /// The pixels kept for `key`, if any, and their version.
    pub(super) fn get(&mut self, key: Key) -> Option<(Pixels, u64)> {
        self.clock += 1;
        let entry = self.entries.get_mut(&key)?;
        entry.used = self.clock;
        Some((entry.pixels.clone(), entry.version))
    }

    /// Whether pixels are kept for `key`.
    pub(super) fn holds(&self, key: Key) -> bool {
        self.entries.contains_key(&key)
    }

    /// Keeps `pixels` for `key`, letting others go to stay within [`BUDGET`]; not if they alone
    /// are past it. Returns the version it gives them, a new one, kept or not.
    pub(super) fn put(&mut self, key: Key, pixels: Pixels) -> u64 {
        let version = self.new_version();
        if pixels.bytes() > BUDGET {
            return version;
        }
        self.clock += 1;
        let entry = Entry {
            pixels,
            version,
            used: self.clock,
            drawn: None,
        };
        self.bytes += entry.pixels.bytes();
        if let Some(old) = self.entries.insert(key, entry) {
            self.bytes -= old.pixels.bytes();
        }
        while self.bytes > BUDGET {
            let victim = self
                .entries
                .iter()
                .filter(|(each, _)| **each != key)
                .min_by_key(|(_, entry)| (entry.drawn == Some(self.frame), entry.used))
                .map(|(each, _)| *each);
            let Some(victim) = victim else { break };
            if let Some(gone) = self.entries.remove(&victim) {
                self.bytes -= gone.pixels.bytes();
            }
        }
        version
    }

    /// A version no pixels had, for pixels not put.
    pub(super) const fn new_version(&mut self) -> u64 {
        self.version += 1;
        self.version
    }

    /// A new frame is made: what windows drew in the last one no longer counts as drawn.
    pub(super) fn next_frame(&mut self) {
        self.frame += 1;
    }

    /// A window draws `key`'s pixels in the frame being made.
    pub(super) fn drawn(&mut self, key: Key) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.drawn = Some(self.frame);
        }
    }

    /// How many pictures are kept of `buffer` at `revision`, for agents.
    pub(super) fn count(&self, buffer: BufferId, revision: u64) -> usize {
        let of = |key: &&Key| key.buffer == buffer && key.revision == revision;
        self.entries.keys().filter(of).count()
    }

    /// Keeps only the pixels of buffers at the revision `current` gives, none for one gone.
    pub(super) fn keep(&mut self, current: impl Fn(BufferId) -> Option<u64>) {
        let before = self.entries.len();
        self.entries
            .retain(|key, _| current(key.buffer) == Some(key.revision));
        if self.entries.len() != before {
            self.bytes = self
                .entries
                .values()
                .map(|entry| entry.pixels.bytes())
                .sum();
        }
    }

    /// The bytes kept, for the tests.
    #[cfg(test)]
    pub(super) const fn bytes(&self) -> u64 {
        self.bytes
    }
}

#[cfg(test)]
mod tests;
