//! The display's refreshes, which pace frames (ADR 0258): on macOS 14 and later a display link
//! from the view, which says when the display refreshed and follows the window to another
//! display; before, a frame clock at the screen's rate. Either opens the [`FrameGate`] that
//! `State::before_waiting` draws through.
//!
//! Must not depend on: the run loop's hooks or the delegates, which call in here.
//!
//! - The display link runs on the main run loop, in the common modes, and only from a present
//!   until the next refresh, or the one after while a float moves, and from a motion asked for
//!   later: one wake a frame drawn, two
//!   for a motion's, none while idle.
//! - The gate opens with no refresh two intervals after a present, or one on the frame clock,
//!   through the deadline `before_waiting` sets, so a frame owed is never lost.

use std::cell::{Cell, OnceCell};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, available, define_class, msg_send, sel};
use objc2_foundation::{
    MainThreadMarker, NSObject, NSObjectProtocol, NSRunLoop, NSRunLoopCommonModes,
};
use objc2_quartz_core::CADisplayLink;

use super::State;
use super::view::OsoView;
use crate::window::{DEFAULT_REFRESH, FrameGate, Refreshes, refresh_interval};

/// The display link, once the view has one, and the gate its refreshes open.
pub(super) struct Refresh {
    gate: Cell<FrameGate>,
    link: OnceCell<Retained<CADisplayLink>>,
}

impl Default for Refresh {
    fn default() -> Self {
        Self {
            gate: Cell::new(FrameGate::new(Refreshes::Clocked, DEFAULT_REFRESH)),
            link: OnceCell::new(),
        }
    }
}

impl Refresh {
    fn update(&self, change: impl FnOnce(&mut FrameGate)) {
        let mut gate = self.gate.get();
        change(&mut gate);
        self.gate.set(gate);
    }

    /// Whether a frame may be drawn now.
    pub(super) fn may_draw(&self) -> bool {
        self.gate.get().may_draw(Instant::now())
    }

    /// When the gate opens with no refresh, while it is shut.
    pub(super) fn opens_at(&self) -> Option<Instant> {
        self.gate.get().opens_at()
    }

    /// A frame was presented after its acquire `waited`: the next waits for the display's next
    /// refresh, or one more to drain a frame queued past its refresh.
    pub(super) fn presented(&self, waited: Duration) {
        self.update(|gate| gate.presented(Instant::now(), waited));
        self.run_link_while_waited_for();
    }

    /// Something still moves after the last frame presented: its next frame is due at the second
    /// refresh from that one. If the gate opened since, the display link rests and starts again.
    pub(super) fn motion(&self) {
        self.update(|gate| gate.motion(Instant::now()));
        self.run_link_while_waited_for();
    }

    /// Whether a motion's next frame is due now, said once.
    pub(super) fn motion_due(&self) -> bool {
        let mut due = false;
        self.update(|gate| due = gate.motion_due(Instant::now()));
        due
    }

    /// When a motion's next frame is due with no refresh, if one is asked for.
    pub(super) fn motion_at(&self) -> Option<Instant> {
        self.gate.get().motion_at()
    }

    /// A key asked for a frame: it may be drawn at once.
    pub(super) fn key(&self) {
        self.update(FrameGate::key);
    }

    /// The display refreshed. Once the gate is open and no motion waits, the display link rests
    /// until the next present.
    fn refreshed(&self) {
        self.update(FrameGate::refreshed);
        self.run_link_while_waited_for();
    }

    /// The surface is configured again: the next frame may be drawn at once.
    pub(super) fn configured(&self) {
        self.update(FrameGate::configured);
        self.run_link_while_waited_for();
    }

    /// The display link runs while the gate is shut or a motion waits, and rests otherwise.
    fn run_link_while_waited_for(&self) {
        if let Some(link) = self.link.get() {
            link.setPaused(self.opens_at().is_none() && self.motion_at().is_none());
        }
    }
}

impl State {
    /// Gives the view its display link, on macOS 14 and later, and reads the screen's rate.
    pub(super) fn start_refreshes(&'static self, view: &OsoView) {
        if self.refresh.link.get().is_none() && available!(macos = 14.0) {
            let target = LinkTarget::new(self.mtm, self);
            // SAFETY: the target is a `LinkTarget`, which has `refreshed:` with the signature a
            // display link calls, taking the link. The link retains its target.
            let link = unsafe { view.displayLinkWithTarget_selector(&target, sel!(refreshed:)) };
            link.setPaused(true);
            // SAFETY: the main run loop, on the main thread, as the marker in the state says;
            // the common modes, so that it runs during a live resize and in a modal panel too.
            unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
            if self.refresh.link.set(link).is_ok() {
                self.refresh
                    .update(|gate| *gate = FrameGate::new(Refreshes::Signalled, DEFAULT_REFRESH));
            }
        }
        self.read_refresh_rate();
    }

    /// Reads how often the window's screen refreshes, for the safety wake or the frame clock.
    pub(super) fn read_refresh_rate(&self) {
        let interval = self.screen_refresh_interval();
        self.refresh.update(|gate| gate.set_interval(interval));
    }

    fn screen_refresh_interval(&self) -> Duration {
        if !available!(macos = 12.0) {
            return DEFAULT_REFRESH;
        }
        let screen = self.window.get().and_then(|(window, _, _)| window.screen());
        screen.map_or(DEFAULT_REFRESH, |screen| {
            #[expect(
                clippy::cast_precision_loss,
                reason = "a display's rate is far inside f64's exact integers"
            )]
            refresh_interval(screen.maximumFramesPerSecond() as f64)
        })
    }
}

pub(super) struct LinkIvars {
    state: &'static State,
}

define_class!(
    // SAFETY:
    // - NSObject has no subclassing requirements.
    // - `LinkTarget` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OsoDisplayLinkTarget"]
    #[ivars = LinkIvars]
    pub(super) struct LinkTarget;

    // SAFETY: `NSObjectProtocol` has no requirements.
    unsafe impl NSObjectProtocol for LinkTarget {}

    // SAFETY: the method has the signature a display link calls its selector with.
    impl LinkTarget {
        /// The display refreshed. The loop's observer runs next, and draws a frame owed.
        #[unsafe(method(refreshed:))]
        fn refreshed(&self, _link: &CADisplayLink) {
            self.ivars().state.refresh.refreshed();
        }
    }
);

impl LinkTarget {
    fn new(mtm: MainThreadMarker, state: &'static State) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(LinkIvars { state });
        // SAFETY: NSObject's `init`, with this signature.
        unsafe { msg_send![super(this), init] }
    }
}
