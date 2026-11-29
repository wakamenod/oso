//! The mouse in oso's view, as oso's events: the wheel (ADR 0112), and the buttons, their
//! drags and, while the app asks for them, the pointer's moves (ADR 0120, step 4b-2), and a
//! Command-drag, which moves the window (ADR 0196). Places are in the drawable's pixels from
//! its top left, as the view is flipped.
//!
//! Must not depend on: the run loop's hooks or the delegates; it reports to the state.

use objc2::DefinedClass;
use objc2_app_kit::NSEvent;

use super::Delivery;
use super::keys;
use super::view::OsoView;
use crate::window::MouseAction::{Moved, Press, Release};
use crate::window::MouseButton::Left;
use crate::window::{Event, Held, Mouse, MouseAction, Position, Wheel};

/// `otherMouse*`'s button number for the middle button; higher ones report nothing.
const MIDDLE: isize = 2;

/// Whether a left press with `held` moves the window rather than reaching oso: Command and
/// nothing else, as the window has no title bar to drag (ADR 0196). Command is Meta, and oso
/// gives `M-drag` nothing.
pub(super) fn moves_window(held: Held) -> bool {
    held == Held::LOGO
}

impl OsoView {
    /// `scrollWheel:`.
    pub(super) fn wheel(&self, event: &NSEvent) {
        let (x, y) = (event.scrollingDeltaX(), event.scrollingDeltaY());
        let scale = self.scale();
        let wheel = if event.hasPreciseScrollingDeltas() {
            Wheel::Pixels {
                x: x * scale,
                y: y * scale,
            }
        } else {
            #[expect(clippy::cast_possible_truncation, reason = "a wheel's notches are few")]
            Wheel::Lines {
                x: x as f32,
                y: y as f32,
            }
        };
        self.ivars().state.deliver(Delivery::Window(Event::Wheel {
            delta: wheel,
            at: Some(self.place(event)),
        }));
    }

    /// A button pressed or released, or the pointer moved, with or without one held.
    pub(super) fn mouse(&self, event: &NSEvent, action: MouseAction) {
        let mouse = Mouse {
            action,
            at: self.place(event),
            held: keys::held(event.modifierFlags()),
        };
        self.ivars()
            .state
            .deliver(Delivery::Window(Event::Mouse(mouse)));
    }

    /// `mouseDown:`: a Command-press hands the window to the window server, which moves it as
    /// the pointer goes until the button is released; any other press is oso's.
    pub(super) fn left_down(&self, event: &NSEvent) {
        let moves = moves_window(keys::held(event.modifierFlags()));
        self.ivars().moving.set(moves);
        if moves {
            if let Some(window) = self.window() {
                window.performWindowDragWithEvent(event);
            }
        } else {
            self.ivars()
                .state
                .during_event(|| self.mouse(event, Press(Left)));
        }
    }

    /// `mouseUp:`, which after a Command-press may never come: the next press starts afresh.
    pub(super) fn left_up(&self, event: &NSEvent) {
        if !self.ivars().moving.replace(false) {
            self.ivars()
                .state
                .during_event(|| self.mouse(event, Release(Left)));
        }
    }

    /// `mouseDragged:`, not oso's while a Command-press moves the window.
    pub(super) fn left_dragged(&self, event: &NSEvent) {
        if !self.ivars().moving.get() {
            self.ivars().state.during_event(|| self.mouse(event, Moved));
        }
    }

    /// `otherMouse*`: the middle button's press or release, or its drag; the others report
    /// nothing.
    pub(super) fn other_mouse(&self, event: &NSEvent, action: MouseAction) {
        if event.buttonNumber() == MIDDLE {
            self.mouse(event, action);
        }
    }

    /// Where `event` happened: in the view's own points, from its top left as it is flipped,
    /// then in pixels as the drawable's size is (ADR 0112).
    fn place(&self, event: &NSEvent) -> Position {
        let scale = self.scale();
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        Position {
            x: point.x * scale,
            y: point.y * scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::moves_window;
    use crate::window::Held;

    #[test]
    fn only_command_alone_moves_the_window() {
        assert!(moves_window(Held::LOGO));
        for held in [
            Held::NONE,
            Held::SHIFT,
            Held::CONTROL,
            Held::ALT,
            Held::LOGO | Held::SHIFT,
            Held::LOGO | Held::CONTROL,
            Held::LOGO | Held::ALT,
        ] {
            assert!(!moves_window(held), "{held:?}");
        }
    }
}
