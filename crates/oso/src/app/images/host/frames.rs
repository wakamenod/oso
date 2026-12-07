//! An animation's frames in image-mode (ADR 0231, step 4c): each buffer's animation made from
//! what its views read of it, let go on once a view shows the frame it awaits, and its frames
//! decoded ahead while it plays, if they fit.
//!
//! Must not depend on: the viewer or the editor; it reads the views and starts prefetches.

use std::path::PathBuf;
use std::time::Instant;

use oso_core::buffer::BufferId;

use super::super::prefetch::{Prefetch, fits};
use super::Images;

impl Images {
    /// Makes an animation for each buffer a view read more than one frame of, and lets each
    /// animation that awaits a frame go on if a view of its buffer shows that frame. Returns the
    /// buffers whose animation it forgot, as their file has one frame now.
    pub(super) fn animate_shown(&mut self, now: Instant) -> Vec<BufferId> {
        let mut stills = Vec::new();
        for view in &self.views {
            match view.info {
                Some(info) if info.frames > 1 => {
                    self.animations.get(view.buffer, view.revision, info.frames);
                }
                Some(_) if self.animations.forget(view.buffer) => stills.push(view.buffer),
                _ => {}
            }
        }
        let views = &self.views;
        self.animations.showed(now, |buffer, frame| {
            views
                .iter()
                .filter(|view| view.buffer == buffer && view.picture.is_some())
                .find_map(|view| view.frame.filter(|(shown, _)| *shown == frame))
                .map(|(_, delay_ms)| delay_ms)
        });
        stills
    }

    /// Decodes ahead the frames of `buffer`'s animation, whose file is at `path`, if it plays
    /// and they fit, at the size a seen window shows it.
    pub(super) fn decode_ahead(&mut self, buffer: BufferId, path: Option<PathBuf>) {
        let Some(animation) = self.animations.of(buffer).filter(|each| each.playing()) else {
            return;
        };
        let frames = animation.frames;
        let shown = self.views.iter().find_map(|view| {
            let picture = view
                .picture
                .as_ref()
                .filter(|_| view.buffer == buffer && view.seen)?;
            Some((view.revision, view.asked?, (picture.width, picture.height)))
        });
        let (Some((revision, asked, size)), Some(path)) = (shown, path) else {
            return;
        };
        if fits(frames, size) {
            let slot = self.next_slot;
            self.next_slot += 1;
            let prefetch = Prefetch::new(slot, (buffer, revision), path, asked, frames);
            self.prefetches.start(prefetch);
        }
    }
}
