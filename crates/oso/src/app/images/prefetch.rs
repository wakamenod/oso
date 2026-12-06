//! An animation's frames decoded ahead of its play (ADR 0231, step 4d): when `RET` plays one
//! whose frames, at the size a window shows them, come to at most [`MOST`], the host asks the
//! view helper for each frame the cache does not hold, first to last, one at a time, so that
//! the play, backwards too, and a second animation take them from the cache.
//!
//! Must not depend on: the viewer, the views or the editor; it says what to ask next and takes
//! the answers into the cache.
//!
//! - One animation is decoded ahead at a time, the others waiting their turn, so that the
//!   helper's kept animation only goes forwards.
//! - It stops at the last frame, at an answer with no pixels, or when its buffer is gone or
//!   loaded again.

use std::collections::VecDeque;
use std::path::PathBuf;

use oso_core::buffer::BufferId;
use oso_view::client::{Answer, Ask};

use super::cache::{Cache, Key, Pixels};

/// The most bytes an animation's frames may come to for it to be decoded ahead: half the cache.
pub(super) const MOST: u64 = super::cache::BUDGET / 2;

/// One animation decoded ahead.
#[derive(Debug, Clone)]
pub(super) struct Prefetch {
    /// Its requests' slot.
    pub(super) slot: u64,
    pub(super) buffer: BufferId,
    pub(super) revision: u64,
    pub(super) path: PathBuf,
    /// The box its frames are asked to fit, as the window that plays it asks.
    pub(super) asked: (u32, u32),
    pub(super) frames: u32,
    /// The frame asked for next.
    next: u32,
    /// A request is out.
    waiting: bool,
}

impl Prefetch {
    pub(super) const fn new(
        slot: u64,
        (buffer, revision): (BufferId, u64),
        path: PathBuf,
        asked: (u32, u32),
        frames: u32,
    ) -> Self {
        Self {
            slot,
            buffer,
            revision,
            path,
            asked,
            frames,
            next: 0,
            waiting: false,
        }
    }

    const fn key(&self, frame: u32) -> Key {
        Key {
            buffer: self.buffer,
            revision: self.revision,
            asked: self.asked,
            frame,
        }
    }

    fn same(&self, other: &Self) -> bool {
        (self.buffer, self.revision, self.asked) == (other.buffer, other.revision, other.asked)
    }
}

/// Whether an animation of `frames` frames, each `width` × `height` as a window shows it, may be
/// decoded ahead.
pub(super) fn fits(frames: u32, (width, height): (u32, u32)) -> bool {
    u64::from(frames) * u64::from(width) * u64::from(height) * 4 <= MOST
}

/// The animation decoded ahead, and those waiting their turn.
#[derive(Debug, Default)]
pub(super) struct Prefetches {
    running: Option<Prefetch>,
    queued: VecDeque<Prefetch>,
}

impl Prefetches {
    /// Decodes `prefetch`'s frames ahead, after those before it, unless it is already.
    pub(super) fn start(&mut self, prefetch: Prefetch) {
        let mut all = self.running.iter().chain(&self.queued);
        if !all.any(|each| each.same(&prefetch)) {
            self.queued.push_back(prefetch);
        }
    }

    /// Whether `slot` is one of its requests'.
    pub(super) fn owns(&self, slot: u64) -> bool {
        self.running
            .as_ref()
            .is_some_and(|running| running.slot == slot)
    }

    /// What to ask the helper next, if anything: the next frame `cache` does not hold.
    pub(super) fn next_ask(&mut self, cache: &Cache) -> Option<(u64, PathBuf, Ask)> {
        loop {
            if self.running.is_none() {
                self.running = Some(self.queued.pop_front()?);
            }
            let running = self.running.as_mut()?;
            if running.waiting {
                return None;
            }
            while running.next < running.frames && cache.holds(running.key(running.next)) {
                running.next += 1;
            }
            if running.next < running.frames {
                running.waiting = true;
                let ask = Ask::Decode {
                    max_width: running.asked.0,
                    max_height: running.asked.1,
                    frame: running.next,
                };
                return Some((running.slot, running.path.clone(), ask));
            }
            self.running = None;
        }
    }

    /// Takes in the answer to its request into `cache`; any answer with no pixels stops it.
    pub(super) fn answered(&mut self, answer: Answer, cache: &mut Cache) {
        let Some(running) = self.running.as_mut() else {
            return;
        };
        running.waiting = false;
        match answer {
            Answer::Pixels {
                width,
                height,
                frame,
                delay_ms,
                rgba,
            } if frame == running.next => {
                let pixels = Pixels {
                    width,
                    height,
                    rgba,
                    delay_ms,
                };
                cache.put(running.key(frame), pixels);
                running.next += 1;
            }
            _ => self.running = None,
        }
    }

    /// Forgets the animations whose buffer is gone or was loaded again, as `current` gives its
    /// revision now.
    pub(super) fn keep(&mut self, current: impl Fn(BufferId) -> Option<u64>) {
        let live = |each: &Prefetch| current(each.buffer) == Some(each.revision);
        if self.running.as_ref().is_some_and(|running| !live(running)) {
            self.running = None;
        }
        self.queued.retain(live);
    }
}

#[cfg(test)]
mod tests;
