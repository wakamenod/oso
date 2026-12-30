//! The finger and the keys of an agent's text (ADR 0357, step 8), from the thread that searches to the
//! screen.
//!
//! Must not depend on: what is typed, or when.
//!
//! - Whether it is still wanted is looked at with the screen locked. What the person does goes to the
//!   screen under the same lock, and stops the text before it waits for that: so nothing of the text's
//!   comes after it.
//! - The person's finger lifts the text's own first, which then touches nothing more.

use std::sync::{Mutex, Weak};

use oso_device::message::{Finger, Point, Typed};

use super::{Serving, lock};
use crate::search::Hand;

pub(super) struct Fingers(pub(super) Weak<Mutex<Serving>>);

impl Hand for Fingers {
    fn finger(&mut self, finger: Finger, at: Point, stopped: &dyn Fn() -> bool) -> bool {
        let Some(serving) = self.0.upgrade() else {
            return false;
        };
        let mut serving = lock(&serving);
        let its = if finger == Finger::Down {
            !stopped() && serving.finger.is_none()
        } else {
            serving.typists && (finger == Finger::Up || !stopped())
        };
        if !its || serving.over || serving.hand().is_none() {
            return false;
        }
        serving.touch(finger, at);
        serving.typists = finger != Finger::Up;
        true
    }

    fn key(&mut self, key: Typed, stopped: &dyn Fn() -> bool) -> bool {
        let Some(serving) = self.0.upgrade() else {
            return false;
        };
        let mut serving = lock(&serving);
        if serving.over || stopped() {
            return false;
        }
        let Some(screen) = serving.hand() else {
            return false;
        };
        screen.key(key);
        true
    }
}
