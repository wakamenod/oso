//! What an embedded browser needs of the window layer (ADR 0206), with no browser in it: child
//! views in oso's view, placed, shown, hidden and given the keyboard; the keys oso takes before
//! a child view sees them; and the message pump's place in the state.
//!
//! Must not depend on: the run loop's hooks or the delegates.
//!
//! - A child view is a subview of oso's view, whose coordinates start at the top left. What it
//!   is asked is done at once, as an embedded browser's own views are added and closed in
//!   between, and an exit closes them from `Handler::exiting`. None of these calls the handler
//!   back: they touch only the child views and the first responder, and oso's view does
//!   nothing when it gains or loses the keyboard. Anything AppKit sent meanwhile would still not
//!   enter the handler, as `State::deliver` never does while it runs: it holds the event or
//!   drops it, as for any other. So text being composed in oso's view is the app's to commit
//!   before it gives the keyboard to a child, as before it turns the input method off
//!   (ADR 0077).
//! - A child view that has the keyboard and is hidden leaves it to the window itself, which
//!   takes no key and beeps: the app's first look at a key-down or a change of the modifiers
//!   in oso's window gives it to oso's view then, before AppKit sends the event on.
//! - A key-down or a change of the modifiers that AppKit sends to no window, or to another
//!   window of the app that the person cannot see, as one of an embedded browser's own that
//!   was hidden (`hide_foreign_window`) after it took the keyboard, makes oso's window the key
//!   window again, if it is shown, and goes on as if sent to it: else every key would be lost
//!   until a click, with nothing on screen to say where they went. Which window it was is
//!   logged. A window the person sees, such as an embedded browser's dialog, keeps the keys.
//! - The same is done as soon as oso's window loses the keyboard to such a window, or to none,
//!   while the app is active: once AppKit is done with the change, before the loop waits, so
//!   that oso's cursor does not show it without the keyboard until the next key. The look at
//!   the next key stays, for a window that took the keyboard while oso's did not have it.
//! - While a child view has the keyboard, the app's first look at a key-down asks the handler
//!   (`Handler::claims_key`): a key it claims takes oso's own path, input method included, and
//!   the child never sees it. A change of the modifiers is noted for oso and still goes on.
//!   The handler is told what the view with the keyboard says of its text, as AppKit's text
//!   input asks it (B3a): whether it gives the input method a context, which a web page's view
//!   does only in a field one types in, whether secure input is on, as in a password field,
//!   and whether the input method is composing in it.
//! - A press of the left or the right button over a child view, and its release, are told to
//!   the handler as oso's view tells them, before the child sees them, and still go on to it.
//! - The wheel over a child view goes on to it untold; only when it last turned is kept, for
//!   the app to ask (`Window::child_wheeled`).

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::ptr::{self, NonNull};
use std::time::{Duration, Instant};

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::NSObjectProtocol;
use objc2::{MainThreadOnly, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSEventType, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::handles::{Control, Window};
use super::overlay::{Overlay, OverlayChip};
use super::pump::{Loop, Pump};
use super::{Delivery, State, key_text, keys, secure};
use crate::window::{ChildInput, MouseAction, MouseButton};

/// Hides at once, with no animation, the window that holds `view`: an embedded browser's own
/// window, which oso does not show, as one of Chrome's style an extension opens (ADR 0206, B5b).
/// It is made fully clear first, so that nothing of it shows while it goes. Nothing happens for
/// a view in no window.
///
/// # Safety
///
/// `view` is a live `NSView`, and this runs on the main thread.
pub unsafe fn hide_foreign_window(view: NonNull<c_void>) {
    // SAFETY: the caller's promise: a live `NSView`, which this call only borrows.
    let view: &NSView = unsafe { view.cast::<NSView>().as_ref() };
    let Some(window) = view.window() else {
        return;
    };
    // `NSWindowAnimationBehaviorNone`: no animation when it orders out.
    // SAFETY: a plain setter of a live window, on the main thread.
    let _: () = unsafe { msg_send![&*window, setAnimationBehavior: 2_isize] };
    window.setAlphaValue(0.0);
    window.orderOut(None);
}

/// The window layer's part for embedding, in the state.
#[derive(Default)]
pub(super) struct Embed {
    pub(super) pump: RefCell<Option<Loop>>,
    /// The pump's work came due while the handler or the work ran.
    owed: Cell<bool>,
    /// The handler's answer to `claims_key`, while it is asked.
    pub(super) claimed: Cell<bool>,
    /// A button pressed over a child view, which the handler heard of: its release is told too.
    pressed: Cell<Option<MouseButton>>,
    /// oso's window lost the keyboard in this turn of the loop: where it went is looked at
    /// before the loop waits.
    key_lost: Cell<bool>,
    /// When the wheel last turned over a child view, which scrolls it itself (ADR 0313).
    wheeled: Cell<Option<Instant>>,
}

impl Embed {
    /// Runs the pump's work, unless it is running already, and sets the timer for the fallback.
    pub(super) fn run_work(&self, control: &Control) {
        let taken = self
            .pump
            .borrow_mut()
            .as_mut()
            .and_then(|pump| pump.work.take());
        let Some(mut work) = taken else {
            self.owe_work();
            return;
        };
        work(control);
        // The work may have stopped the pump, or started another, whose work stands.
        if let Some(pump) = self.pump.borrow_mut().as_mut()
            && pump.work.is_none()
        {
            pump.work = Some(work);
            pump.ran();
        }
    }

    pub(super) fn owe_work(&self) {
        self.owed.set(true);
    }

    /// Work owed while the handler ran runs as soon as the loop goes round.
    pub(super) fn pay_owed_work(&self) {
        if self.owed.take()
            && let Some(pump) = self.pump.borrow().as_ref()
        {
            pump.arm(Instant::now());
        }
    }
}

impl Control {
    /// Starts the message pump: `work` runs on the main thread when a [`Pump`] asks for it,
    /// and at the latest `fallback` after it last ran. There is one pump; a second start
    /// stops the first. `work` gets the running loop as a handler does, and what it asks of
    /// the window is done once it returns.
    pub fn start_pump(&self, fallback: Duration, work: impl FnMut(&Control) + 'static) -> Pump {
        self.stop_pump();
        let (pump_loop, pump) = Loop::install(self.state, fallback, Box::new(work));
        pump_loop.arm(Instant::now());
        *self.state.embed.pump.borrow_mut() = Some(pump_loop);
        pump
    }

    /// Stops the message pump, if there is one: its work never runs again, and asking a
    /// [`Pump`] does nothing. No work runs either once the handler has heard
    /// `Handler::exiting`.
    pub fn stop_pump(&self) {
        let stopped = self.state.embed.pump.borrow_mut().take();
        drop(stopped);
    }
}

impl Window {
    /// Adds a child view to the window, over oso's own, with no size until
    /// [`ChildView::set_frame`].
    pub fn add_child_view(&self) -> ChildView {
        let (_, oso, _) = self.state.window.get().expect("a Window has a window");
        let view = NSView::initWithFrame(NSView::alloc(self.state.mtm), NSRect::ZERO);
        view.setWantsLayer(true);
        oso.addSubview(&view);
        ChildView {
            state: self.state,
            view: ManuallyDrop::new(view),
            overlay: RefCell::new(None),
        }
    }

    /// Gives the keyboard back to oso's own view, from whatever has it, the window itself too;
    /// nothing happens if oso's view has it.
    pub fn focus_oso(&self) {
        self.state.focus_oso();
    }

    /// Whether a child view, or a view inside one, has the keyboard.
    pub fn child_has_focus(&self) -> bool {
        self.state.child_has_focus()
    }

    /// What the view that has the keyboard inside a child view says of its text now, as a key
    /// pressed there is told ([`ChildInput`]), or `None` while no child view has the keyboard:
    /// asked between keys, to show where they would go (ADR 0313).
    pub fn child_input(&self) -> Option<ChildInput> {
        self.state.focused_child_input()
    }

    /// When the wheel or the trackpad last scrolled over a child view, which scrolls it on its
    /// own and tells oso nothing: what was drawn of it before may be old (ADR 0313).
    pub fn child_wheeled(&self) -> Option<Instant> {
        self.state.embed.wheeled.get()
    }
}

/// A view in the window for another's views, such as an embedded browser's page, on the main
/// thread. Sizes and places are physical pixels from the top left of the window's drawable
/// area. Dropping it takes it out of the window.
pub struct ChildView {
    state: &'static State,
    /// Released in `drop`, inside an autorelease pool of its own.
    view: ManuallyDrop<Retained<NSView>>,
    /// What the app draws over it, once it asked for any (ADR 0313).
    overlay: RefCell<Option<Overlay>>,
}

impl ChildView {
    /// The view, an `NSView *`, for what puts its own views in it. It lives as long as this.
    pub fn view_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&**self.view).cast()
    }

    /// Places the view, and sizes every view inside it to fill it.
    pub fn set_frame(&self, x: u32, y: u32, width: u32, height: u32) {
        let frame = points([x, y, width, height], self.state.scale_factor());
        self.view.setFrame(frame);
        if let Some(overlay) = &*self.overlay.borrow() {
            overlay.set_frame(frame);
        }
        let bounds = self.view.bounds();
        let inner = self.view.subviews();
        for index in 0..inner.count() {
            inner.objectAtIndex(index).setFrame(bounds);
        }
    }

    pub fn set_hidden(&self, hidden: bool) {
        self.view.setHidden(hidden);
        if let Some(overlay) = &*self.overlay.borrow() {
            overlay.set_hidden(hidden);
        }
    }

    /// Shows `chip` over the view at `index`, opaque and in its place, or nothing (ADR 0313).
    pub fn set_chip(&self, index: usize, chip: Option<&OverlayChip<'_>>) {
        let (mtm, scale) = (self.state.mtm, self.state.scale_factor());
        self.with_overlay(|overlay| overlay.set_chip(mtm, (index, chip), scale));
    }

    /// Shows the chip at `index` at `opacity` and `down` points below its place (ADR 0299).
    pub fn lift_chip(&self, index: usize, opacity: f32, down: f32) {
        self.with_overlay(|overlay| overlay.lift_chip(index, opacity, down));
    }

    /// Runs `change` on the overlay, made just above the view first if there is none.
    fn with_overlay(&self, change: impl FnOnce(&mut Overlay)) {
        let mut overlay = self.overlay.borrow_mut();
        if overlay.is_none()
            && let Some((_, oso, _)) = self.state.window.get()
        {
            *overlay = Some(Overlay::new(self.state.mtm, oso, &self.view));
        }
        if let Some(overlay) = overlay.as_mut() {
            autoreleasepool(|_| change(overlay));
        }
    }

    /// Gives the keyboard to the first view inside, or to this one if it holds none.
    pub fn focus(&self) {
        let Some((window, _, _)) = self.state.window.get() else {
            return;
        };
        let inner = self.view.subviews().firstObject();
        let target: &NSView = inner.as_deref().unwrap_or(&self.view);
        window.makeFirstResponder(Some(target));
    }

    /// Whether this view, or a view inside it, has the keyboard.
    pub fn has_focus(&self) -> bool {
        let Some((window, _, _)) = self.state.window.get() else {
            return false;
        };
        window.firstResponder().is_some_and(|responder| {
            responder.downcast_ref::<NSView>().is_some_and(|responder| {
                ptr::eq(responder, &**self.view) || responder.isDescendantOf(&self.view)
            })
        })
    }

    /// Takes the view out of the window, as dropping it does.
    pub fn remove(self) {
        drop(self);
    }
}

impl Drop for ChildView {
    /// Takes the view out and lets it go at once, with the views inside it, also where no run
    /// loop turns to drain the pool around it, as during `Handler::exiting`: an embedded
    /// browser learns its view has gone only once that view is freed.
    fn drop(&mut self) {
        autoreleasepool(|_| {
            // The keyboard goes back to oso first, so that no view outside the window keeps it.
            if let Some((window, oso, _)) = self.state.window.get()
                && let Some(responder) = window.firstResponder()
                && let Some(responder) = responder.downcast_ref::<NSView>()
                && (ptr::eq(responder, &**self.view) || responder.isDescendantOf(&self.view))
            {
                window.makeFirstResponder(Some(oso));
            }
            self.view.removeFromSuperview();
            if let Some(overlay) = self.overlay.borrow_mut().take() {
                overlay.remove();
            }
            // SAFETY: `drop` runs once, and nothing uses the view after this.
            unsafe { ManuallyDrop::drop(&mut self.view) };
        });
    }
}

impl State {
    /// oso's window lost the keyboard: where to is looked at once AppKit is done with the
    /// change, before the loop waits ([`State::take_back_lost_key`]).
    pub(super) fn key_lost(&self) {
        self.embed.key_lost.set(true);
    }

    /// After oso's window lost the keyboard in this turn of the loop: makes it the key window
    /// again, at once, if no window took the keyboard or one the person cannot see did, such
    /// as an embedded browser's own that oso hid, while the app is active and oso's window is
    /// shown. A window the person sees keeps it, and so does another app.
    pub(super) fn take_back_lost_key(&self) {
        if !self.embed.key_lost.take() {
            return;
        }
        let Some((window, _, _)) = self.window.get() else {
            return;
        };
        let app = NSApplication::sharedApplication(self.mtm);
        let key = app.keyWindow();
        let ours = key.as_deref().is_some_and(|key| ptr::eq(key, &**window));
        let elsewhere = key.as_deref().map(shown);
        if !takes_back_lost(app.isActive(), ours, shown(window), elsewhere) {
            return;
        }
        // Which window it was is the clue, should the keyboard go astray again.
        log::info!(
            "{} took the keyboard: oso's window takes it back",
            key.as_deref()
                .map_or_else(|| "no window".to_owned(), describe)
        );
        window.makeKeyWindow();
    }

    /// The app's first look at `event`: whether oso takes it from a child view that has the
    /// keyboard.
    pub(super) fn takes_first(&'static self, event: &NSEvent) -> bool {
        let kind = event.r#type();
        if let Some((button, pressed)) = button_of(kind) {
            self.note_child_button(event, button, pressed);
            return false;
        }
        if kind == NSEventType::ScrollWheel {
            self.note_child_wheel(event);
            return false;
        }
        if kind != NSEventType::KeyDown && kind != NSEventType::FlagsChanged {
            return false;
        }
        let Some((window, oso, _)) = self.window.get() else {
            return false;
        };
        let target = event.window(self.mtm);
        let ours = target
            .as_deref()
            .is_some_and(|target| ptr::eq(target, &**window));
        let taken_back = !ours && takes_back(shown(window), target.as_deref().map(shown));
        if !ours && !taken_back {
            return false;
        }
        if taken_back {
            // Which window it was is the clue, should a key go astray again.
            log::info!(
                "a key went to {}: oso's window takes the keyboard back",
                target
                    .as_deref()
                    .map_or_else(|| "no window".to_owned(), describe)
            );
            window.makeKeyWindow();
        }
        // A child view that had the keyboard and was hidden leaves it to the window itself,
        // which takes no key and beeps: oso's view takes it back before the key goes on.
        self.focus_oso_if_no_view_has_it();
        let held = keys::held(event.modifierFlags());
        if !self.child_has_focus() {
            // A key taken back goes where oso's window would have sent it: to oso's view.
            if taken_back {
                self.during_event(|| match kind {
                    NSEventType::FlagsChanged => oso.note_modifiers(held),
                    _ => oso.route_key(event),
                });
            }
            return taken_back;
        }
        if kind == NSEventType::FlagsChanged {
            self.during_event(|| oso.note_modifiers(held));
            if taken_back {
                window.sendEvent(event);
            }
            return taken_back;
        }
        self.embed.claimed.set(false);
        autoreleasepool(|pool| {
            let child = self.child_input(window);
            let key = key_text::key_input(event, pool);
            self.deliver(Delivery::ClaimKey(held, key, child));
        });
        if self.embed.claimed.take() {
            self.during_event(|| oso.route_key(event));
            return true;
        }
        // The page's, which oso's window gives the view inside it that has the keyboard.
        if taken_back {
            window.sendEvent(event);
        }
        taken_back
    }

    /// Tells the handler of a press of `button` over a child view, as oso's view would of one
    /// over it, before the child sees it, and of its release; the event still goes on to the
    /// child (B3b). So a click in a page selects its window, and gives it the keyboard, though
    /// AppKit gives the child view the click alone.
    fn note_child_button(&'static self, event: &NSEvent, button: MouseButton, pressed: bool) {
        let Some((window, oso, _)) = self.window.get() else {
            return;
        };
        let ours = event
            .window(self.mtm)
            .is_some_and(|target| ptr::eq(&*target, &**window));
        if !ours {
            return;
        }
        if !pressed {
            if self.embed.pressed.get() == Some(button) {
                self.embed.pressed.set(None);
                self.during_event(|| oso.mouse(event, MouseAction::Release(button)));
            }
            return;
        }
        let in_child = over_child(window, oso, event);
        log::trace!(
            "a press at {:?}, over a child view: {in_child}",
            event.locationInWindow()
        );
        if in_child {
            self.embed.pressed.set(Some(button));
            self.during_event(|| oso.mouse(event, MouseAction::Press(button)));
        }
    }

    /// What the view with the keyboard says of its text. A view that says nothing takes no
    /// text, unless secure input is on, which counts as a field whoever holds it.
    fn child_input(&self, window: &NSWindow) -> ChildInput {
        let secure = secure::any_enabled(self.mtm);
        let Some(responder) = window.firstResponder() else {
            return ChildInput {
                text_field: secure,
                composing: false,
            };
        };
        let context =
            (responder.downcast_ref::<NSView>()).is_some_and(|view| view.inputContext().is_some());
        let composing = responder.respondsToSelector(sel!(hasMarkedText)) && {
            // SAFETY: the responder answers `hasMarkedText`, `NSTextInputClient`'s, which takes
            // nothing and returns a `BOOL`; on the main thread, as AppKit's text input asks it.
            let marked: bool = unsafe { msg_send![&*responder, hasMarkedText] };
            marked
        };
        ChildInput {
            text_field: context || secure,
            composing,
        }
    }

    /// Makes oso's view the first responder, unless it is.
    fn focus_oso(&self) {
        let Some((window, oso, _)) = self.window.get() else {
            return;
        };
        let oso_has_it = window.firstResponder().is_some_and(|responder| {
            responder.downcast_ref::<NSView>().is_some_and(|view| {
                let oso: &NSView = oso;
                ptr::eq(view, oso)
            })
        });
        if !oso_has_it {
            window.makeFirstResponder(Some(oso));
        }
    }

    /// Makes oso's view the first responder when neither it nor a view inside it is: the window
    /// itself, or nothing.
    fn focus_oso_if_no_view_has_it(&self) {
        let Some((window, oso, _)) = self.window.get() else {
            return;
        };
        let held = window.firstResponder().is_some_and(|responder| {
            responder.downcast_ref::<NSView>().is_some_and(|view| {
                let oso: &NSView = oso;
                ptr::eq(view, oso) || view.isDescendantOf(oso)
            })
        });
        if !held {
            log::debug!("no view had the keyboard: oso's takes it");
            window.makeFirstResponder(Some(oso));
        }
    }

    fn focused_child_input(&self) -> Option<ChildInput> {
        if !self.child_has_focus() {
            return None;
        }
        let (window, _, _) = self.window.get()?;
        Some(autoreleasepool(|_| self.child_input(window)))
    }

    fn child_has_focus(&self) -> bool {
        let Some((window, oso, _)) = self.window.get() else {
            return false;
        };
        window.firstResponder().is_some_and(|responder| {
            responder.downcast_ref::<NSView>().is_some_and(|view| {
                let oso: &NSView = oso;
                !ptr::eq(view, oso) && view.isDescendantOf(oso)
            })
        })
    }
}

/// Whether the person can see `window`: ordered in and not fully clear.
fn shown(window: &NSWindow) -> bool {
    window.isVisible() && !window.isMiniaturized() && window.alphaValue() > 0.0
}

/// `window` for the log: its class, whether it is shown, and its number.
fn describe(window: &NSWindow) -> String {
    format!(
        "a window of class {} (shown: {}, number {})",
        window.class().name().to_string_lossy(),
        shown(window),
        window.windowNumber()
    )
}

/// Whether oso's window takes the keyboard back for a key AppKit sends to another window of
/// the app, shown or not (`elsewhere`), or to none (`None`): when oso's window is shown and the
/// window with the keyboard is not. Such is the window of an embedded browser's own that oso
/// hid (`hide_foreign_window`), had it taken the keyboard, or none, once that window went: the
/// person sees oso's window alone, and every key would be lost until a click. A window the
/// person sees, such as an embedded browser's dialog, keeps it.
fn takes_back(oso_shown: bool, elsewhere: Option<bool>) -> bool {
    oso_shown && elsewhere != Some(true)
}

/// Whether oso's window takes back the keyboard it lost, as [`takes_back`] says for a key, once
/// AppKit is done with the change: only while the app is `active`, as one that is not lost it
/// to another app, and unless oso's window has it again (`ours`).
fn takes_back_lost(active: bool, ours: bool, oso_shown: bool, elsewhere: Option<bool>) -> bool {
    active && !ours && takes_back(oso_shown, elsewhere)
}

/// The button an event of `kind` presses (`true`) or releases, if it is a button's.
fn button_of(kind: NSEventType) -> Option<(MouseButton, bool)> {
    match kind {
        NSEventType::LeftMouseDown => Some((MouseButton::Left, true)),
        NSEventType::LeftMouseUp => Some((MouseButton::Left, false)),
        NSEventType::RightMouseDown => Some((MouseButton::Right, true)),
        NSEventType::RightMouseUp => Some((MouseButton::Right, false)),
        _ => None,
    }
}

impl State {
    /// Notes when the wheel turned over a child view in oso's window, which goes on to it.
    fn note_child_wheel(&self, event: &NSEvent) {
        let Some((window, oso, _)) = self.window.get() else {
            return;
        };
        let ours = event
            .window(self.mtm)
            .is_some_and(|target| ptr::eq(&*target, &**window));
        if ours && over_child(window, oso, event) {
            self.embed.wheeled.set(Some(Instant::now()));
        }
    }
}

/// Whether `event` is over a view inside oso's view `oso` in `window`, not oso's own.
fn over_child(window: &NSWindow, oso: &NSView, event: &NSEvent) -> bool {
    window
        .contentView()
        .and_then(|content| content.hitTest(event.locationInWindow()))
        .is_some_and(|hit| !ptr::eq(&*hit, oso) && hit.isDescendantOf(oso))
}

/// A frame in pixels, `[x, y, width, height]`, in points at `scale`.
fn points(pixels: [u32; 4], scale: f64) -> NSRect {
    let [x, y, width, height] = pixels.map(|length| f64::from(length) / scale);
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    use super::{points, takes_back, takes_back_lost};

    #[test]
    fn oso_s_window_takes_back_a_key_sent_to_a_window_the_person_cannot_see() {
        // A hidden window of the embedded browser's has the keyboard, or none does.
        assert!(takes_back(true, Some(false)));
        assert!(takes_back(true, None));
        // A window the person sees keeps it, such as the browser's dialog.
        assert!(!takes_back(true, Some(true)));
        // oso's own window hidden or in the Dock takes none.
        assert!(!takes_back(false, Some(false)));
        assert!(!takes_back(false, None));
        assert!(!takes_back(false, Some(true)));
    }

    #[test]
    fn oso_s_window_takes_back_at_once_a_keyboard_lost_to_a_window_the_person_cannot_see() {
        assert!(takes_back_lost(true, false, true, Some(false)));
        assert!(takes_back_lost(true, false, true, None));
        // Another app took it, or oso's window has it again.
        assert!(!takes_back_lost(false, false, true, None));
        assert!(!takes_back_lost(false, false, true, Some(false)));
        assert!(!takes_back_lost(true, true, true, Some(true)));
        // A window the person sees keeps it; oso's own window hidden takes none.
        assert!(!takes_back_lost(true, false, true, Some(true)));
        assert!(!takes_back_lost(true, false, false, None));
    }

    #[test]
    fn a_frame_in_pixels_is_in_points_at_the_scale() {
        assert_eq!(
            points([200, 100, 1600, 900], 2.0),
            NSRect::new(NSPoint::new(100.0, 50.0), NSSize::new(800.0, 450.0))
        );
        assert_eq!(
            points([3, 0, 7, 1], 1.0),
            NSRect::new(NSPoint::new(3.0, 0.0), NSSize::new(7.0, 1.0))
        );
    }
}
