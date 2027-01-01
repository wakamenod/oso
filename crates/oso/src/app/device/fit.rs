//! When an emulator's picture is asked for in another size (ADR 0380, step 3): once its window's room has
//! been the same for a moment, so that a window that is dragged asks once.
//!
//! Must not depend on: the editor, or how a size is asked for.
//!
//! - After a turn, and as the person asks for a new picture, it is asked for once more ([`Fit::again`]): the
//!   emulator sends one only as Android draws, and a still screen that is turned draws nothing. A turn is the
//!   one change of the picture that is no drawing.
//! - The picture that comes has whole pixels, so its shape is never quite the one asked for. Only another
//!   shape altogether, as of a device that was turned, asks again: a size never leads to the next.

use std::time::Instant;

use crate::app::images::REFIT_AFTER;

/// A width and a height, in pixels.
pub(super) type Size = (u32, u32);

/// The size a picture was asked for in.
#[derive(Debug, Default)]
pub(super) struct Fit {
    /// The room and the picture's shape that the last one asked for was for.
    asked: Option<(Size, Size)>,
    /// Another room, since when.
    new: Option<(Size, Instant)>,
}

impl Fit {
    /// Whether to ask now for a picture of this `shape` in this `room`.
    pub(super) fn due(&mut self, room: Size, shape: Size, now: Instant) -> bool {
        let same_room = self.asked.is_some_and(|(asked, _)| asked == room);
        if same_room {
            self.new = None;
            if (self.asked).is_some_and(|(_, asked)| are_alike(asked, shape)) {
                return false;
            }
        } else if self.asked.is_some() {
            let since = match self.new {
                Some((new, since)) if new == room => since,
                _ => {
                    self.new = Some((room, now));
                    now
                }
            };
            if now.duration_since(since) < REFIT_AFTER {
                return false;
            }
        }
        *self = Self {
            asked: Some((room, shape)),
            new: None,
        };
        true
    }

    /// The next is due at once, also for the same room and shape.
    pub(super) fn again(&mut self) {
        *self = Self::default();
    }

    /// When to look again.
    pub(super) fn wakes(&self) -> Option<Instant> {
        self.new.map(|(_, since)| since + REFIT_AFTER)
    }
}

/// Whether two shapes differ by less than a twentieth, as whole pixels make of one.
pub(super) fn are_alike(one: Size, other: Size) -> bool {
    let across = u64::from(one.0) * u64::from(other.1);
    let down = u64::from(other.0) * u64::from(one.1);
    across.abs_diff(down) * 20 < across.max(down)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: Size = (1080, 2400);

    #[test]
    fn a_dragged_window_asks_once_and_a_rounded_picture_never() {
        let (mut fit, start) = (Fit::default(), Instant::now());
        assert!(fit.due((500, 900), PHONE, start), "the first at once");
        for shape in [PHONE, (405, 899), (404, 900)] {
            assert!(!fit.due((500, 900), shape, start));
        }
        assert_eq!(fit.wakes(), None);
        let mut now = start;
        for width in 501..520 {
            now += REFIT_AFTER / 2;
            assert!(!fit.due((width, 900), PHONE, now));
        }
        assert_eq!(fit.wakes(), Some(now + REFIT_AFTER));
        now += REFIT_AFTER;
        assert!(fit.due((519, 900), PHONE, now));
        assert!(!fit.due((519, 900), PHONE, now));
        assert_eq!(fit.wakes(), None);
        // Back before the moment is over: nothing.
        assert!(!fit.due((600, 900), PHONE, now));
        assert!(!fit.due((519, 900), PHONE, now));
        assert_eq!(fit.wakes(), None);
    }

    #[test]
    fn asked_for_again_it_is_due_once_more_for_the_same_room() {
        let (mut fit, now) = (Fit::default(), Instant::now());
        assert!(fit.due((500, 900), PHONE, now));
        assert!(!fit.due((500, 900), PHONE, now));
        fit.again();
        assert!(fit.due((500, 900), PHONE, now));
        assert!(!fit.due((500, 900), PHONE, now));
        // Also while another room waits for its moment.
        assert!(!fit.due((600, 900), PHONE, now));
        fit.again();
        assert!(fit.due((600, 900), PHONE, now));
        assert_eq!(fit.wakes(), None);
    }

    #[test]
    fn a_device_that_turned_asks_at_once_and_once() {
        let (mut fit, now) = (Fit::default(), Instant::now());
        assert!(fit.due((500, 900), PHONE, now));
        assert!(fit.due((500, 900), (2400, 1080), now));
        assert!(!fit.due((500, 900), (500, 225), now));
    }
}
