//! What oso knows of how a device is folded, for its header (ADR 0380, step 10).
//!
//! Must not depend on: the editor, a helper, or how a device is folded.
//!
//! - It is what oso's own fold came to. Nothing tells oso of another: the picture's shape then does, as closed
//!   and open have different ones. So with another shape by itself the word goes, and none is better than a
//!   wrong one.
//! - A turn is no other shape, and the shape may change for a while after oso's own fold.

use std::time::{Duration, Instant};

use oso_core::editor::DeviceFolded;

use super::fit::{Size, are_alike};
use super::which::Folded;

/// How long the picture has to follow oso's own fold.
const SETTLES: Duration = Duration::from_secs(5);

/// How a device is folded, as far as that is known.
#[derive(Debug, Default)]
pub(super) struct Fold {
    is: Option<(Folded, Instant)>,
    /// The sides of the newest picture, the shorter one first.
    sides: Option<Size>,
}

impl Fold {
    /// oso folded it so at `now`.
    pub(super) fn becomes(&mut self, folded: Folded, now: Instant) {
        self.is = Some((folded, now));
    }

    /// A picture of this size came.
    pub(super) fn seen(&mut self, (width, height): Size, now: Instant) {
        let sides = (width.min(height), width.max(height));
        let before = self.sides.replace(sides);
        if before.is_some_and(|before| !are_alike(before, sides)) {
            (self.is).take_if(|(_, since)| now.duration_since(*since) > SETTLES);
        }
    }

    /// What the header says of it, if anything.
    pub(super) fn said(&self) -> Option<DeviceFolded> {
        self.is.and_then(|(folded, _)| folded.said())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLOSED: Size = (442, 1104);
    const OPEN: Size = (884, 1104);

    #[test]
    fn the_word_stays_through_a_turn_and_another_size_and_goes_with_another_shape() {
        let (mut fold, now) = (Fold::default(), Instant::now());
        fold.seen(OPEN, now);
        assert_eq!(fold.said(), None);
        fold.becomes(Folded::Closed, now);
        fold.seen(CLOSED, now + SETTLES);
        let later = now + SETTLES * 2;
        for same in [(1104, 442), (221, 552), (222, 552)] {
            fold.seen(same, later);
            assert_eq!(fold.said(), Some(DeviceFolded::Closed), "{same:?}");
        }
        fold.seen(OPEN, later);
        assert_eq!(fold.said(), None, "opened elsewhere");
    }

    #[test]
    fn half_open_has_its_word_and_open_has_none() {
        let (mut fold, now) = (Fold::default(), Instant::now());
        fold.seen(CLOSED, now);
        // The picture may come before oso hears that it is folded, or after.
        fold.seen(OPEN, now);
        fold.becomes(Folded::Half, now);
        fold.seen(OPEN, now + SETTLES * 2);
        assert_eq!(fold.said(), Some(DeviceFolded::Half));
        fold.becomes(Folded::Open, now);
        assert_eq!(fold.said(), None);
    }
}
