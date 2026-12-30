//! A page scrolled to its top or its bottom (ADR 0206, "Vimium's keys"): one turn of the mouse
//! wheel through the page's host, which Chromium takes as a wheel with notches.
//!
//! Must not depend on: `crate`, the root, which only wires.
//!
//! - A turn sent over DevTools (`devtools::Request::Wheel`) counts as a trackpad's touch:
//!   Chromium stretches a page by a part of what is left of the turn past its end, with no
//!   bound, so a turn long enough for any page pulled it out of sight for a second. A turn from
//!   here has no phase, as a wheel with notches has none, and stretches nothing.

use super::Cef;
use crate::capi::cef_mouse_event_t;
use crate::handlers::PageId;

/// How far a turn to an end goes, in points: past the longest page Chromium lays out, 2^25
/// pixels of the screen at any zoom and scale, and far within an `i32` and the floats Chromium
/// adds it up in.
const TO_AN_END: i32 = 100_000_000;

impl Cef {
    /// Scrolls what is under `at` in `page` to its bottom, or to its top unless `down`, as a
    /// turn of the person's wheel there would: an element of the page, a frame or the page
    /// itself. `at` is in points from the top left of the page's view, whatever the page's zoom
    /// is. False if the page is not open.
    pub fn scroll_to_end(&self, page: PageId, at: (i32, i32), down: bool) -> bool {
        let event = cef_mouse_event_t {
            x: at.0,
            y: at.1,
            modifiers: 0,
        };
        let mut sent = false;
        self.with_host(page, |host| {
            // SAFETY: a host CEF gave with a reference `with_host` holds, on the main thread,
            // which is CEF's UI thread.
            if let Some(send) = unsafe { (*host).send_mouse_wheel_event } {
                // SAFETY: as above; CEF copies the event, which lives over the call.
                unsafe { send(host, &raw const event, 0, turn(down)) };
                sent = true;
            }
        });
        sent
    }
}

/// The turn that goes to the bottom, or to the top unless `down`: CEF's is up if positive.
const fn turn(down: bool) -> i32 {
    if down { -TO_AN_END } else { TO_AN_END }
}

#[cfg(test)]
mod tests {
    use super::turn;

    #[test]
    fn a_turn_to_an_end_is_past_the_longest_page_and_loses_nothing_in_chromium_s_floats() {
        // CEF counts a turn up as positive.
        assert!(turn(true) < 0 && turn(false) > 0);
        for down in [true, false] {
            let turn = turn(down);
            // The longest page Chromium lays out, in pixels of the screen, the zoom in them.
            assert!(turn.unsigned_abs() > 1 << 25);
            // Chromium keeps it as a float, times a screen's scale and over a page's zoom, from
            // a quarter to five times.
            #[expect(clippy::cast_precision_loss, reason = "as Chromium does")]
            let float = turn as f32;
            assert_eq!(f64::from(float), f64::from(turn));
            assert!((float * 3.0 / 0.25).abs() < 1e10);
        }
    }
}
