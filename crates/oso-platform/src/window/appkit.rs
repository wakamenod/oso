//! oso's own macOS window layer, the window system there since ADR 0070's stage 3:
//! `NSApplication`'s run loop, one `NSWindow` and a view of oso's own that takes keys and the
//! input method, reported as `window`'s events to a [`Handler`].
//!
//! Must not depend on: `text`, `control`, `process` or any workspace crate.
//!
//! - Everything runs on the main thread, and the state lives for the rest of the process,
//!   as AppKit calls back until it ends.
//! - The handler is never entered twice. What it asks of the window is queued and done after
//!   it returns, and an event that comes while it runs waits for it.
//! - A panic in the handler stops the loop, and no handler method runs again; `run` then
//!   resumes it. The panic hook has written what is at risk by then (ADR 0062).

#[cfg(feature = "browser")]
mod app;
mod delegates;
mod diverted;
#[cfg(feature = "browser")]
mod embed;
mod gate;
mod handles;
mod input_client;
mod input_source;
mod key_text;
mod keys;
#[cfg(feature = "browser")]
mod overlay;
mod pointer;
mod pointer_shape;
#[cfg(feature = "dev")]
mod posted;
#[cfg(feature = "browser")]
mod pump;
mod quit;
mod refresh;
mod runloop;
mod secure;
mod size;
mod title_bar;
mod view;

use std::any::Any;
use std::cell::{Cell, OnceCell, RefCell};
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

use objc2::exception;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{NSApplication, NSColor, NSRequestUserAttentionType, NSWindow};
use objc2_foundation::{
    MainThreadMarker, NSDictionary, NSNumber, NSPoint, NSSize, NSString, NSUserDefaults,
};

use super::{Event, Handler, MouseAction, QuitAnswer, QuitReason};
use delegates::{AppDelegate, WindowDelegate};
#[cfg(feature = "browser")]
pub use embed::{ChildView, hide_foreign_window};
pub use handles::{Control, RenderTarget, Waker, Window};
#[cfg(feature = "browser")]
pub use overlay::OverlayChip;
#[cfg(feature = "browser")]
pub use pump::Pump;
use runloop::Hooks;
use size::primary_screen_height;
use view::OsoView;

/// The window's first size, in points, as winit's default.
const FIRST_SIZE: NSSize = NSSize::new(800.0, 600.0);

/// Runs the event loop until it ends. `start` makes the handler, given the waker other threads
/// reach it through, before the app finishes launching. Returns when the handler asked to exit;
/// a quit from the system ends the process inside AppKit, after [`Handler::exiting`].
pub fn run<T: 'static, H: Handler<T> + 'static>(start: impl FnOnce(Waker<T>) -> H) {
    let mtm = MainThreadMarker::new().expect("the window layer runs on the main thread");
    // With a browser, oso's subclass is the app's class (ADR 0206), so it must come first.
    #[cfg(feature = "browser")]
    let app = app::shared(mtm);
    #[cfg(not(feature = "browser"))]
    let app = NSApplication::sharedApplication(mtm);
    // No windows in tabs, and held letters repeat (ADR 0070).
    NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
    hold_letters_to_repeat();

    let state: &'static State = Box::leak(Box::new(State::new(mtm)));
    #[cfg(feature = "browser")]
    app::attach(&app, state);
    let hooks = state.hooks.get_or_init(|| Hooks::install(state));
    let (sender, receiver) = mpsc::channel();
    let wake = Arc::clone(&hooks.wake);
    let handler = start(Waker { sender, wake });
    *state.dispatch.borrow_mut() = Some(Box::new(Adapter { handler, receiver }));

    let delegate = AppDelegate::new(mtm, state);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
    // The delegate goes when this returns, and the system's notifications must not reach it.
    // A panic leaves the person on ASCII otherwise, if a prompt that reads text was open.
    delegate.stop_observing();
    state.update_ascii(Some(false));

    // The loop stopped: the handler asked to exit, or panicked.
    if let Some(payload) = state.panic.take() {
        panic::resume_unwind(payload);
    }
    state.exiting();
    // A panic in `exiting` itself: nothing of the handler runs again, its drops included.
    if let Some(payload) = state.panic.take() {
        std::mem::forget(state.dispatch.borrow_mut().take());
        panic::resume_unwind(payload);
    }
    drop(state.dispatch.borrow_mut().take());
}

/// Registers in memory only that held letters repeat in oso, where the system would offer
/// accented forms. No preference is written, and other apps keep the person's setting.
fn hold_letters_to_repeat() {
    let key = NSString::from_str("ApplePressAndHoldEnabled");
    let value = NSNumber::numberWithBool(false);
    let value: &AnyObject = &value;
    let defaults = NSDictionary::from_slices(&[&*key], &[value]);
    // SAFETY: the dictionary's keys are strings and its values property list objects, as
    // `registerDefaults:` requires.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&defaults) };
}

/// What a handler can be given. Erases the user event's type, so that the AppKit classes,
/// which cannot be generic, hold one of these.
enum Delivery<'a> {
    Resume,
    Window(Event<'a>),
    /// Other threads sent something; the adapter takes all of it.
    UserEvents,
    BeforeWaiting,
    /// The OS asks to end; the answer goes in `State::quit_answer`.
    Quit(QuitReason),
    Exiting,
    /// The pump's work is due (ADR 0206).
    #[cfg(feature = "browser")]
    Pump,
    /// Whether oso takes a key a child view has the keyboard for; the answer goes in the state.
    #[cfg(feature = "browser")]
    ClaimKey(super::Held, super::KeyInput<'a>, super::ChildInput),
}

trait Dispatch {
    fn deliver(&mut self, control: &Control, delivery: Delivery<'_>);
}

/// The handler with the end of the channel its user events come through.
struct Adapter<T, H> {
    handler: H,
    receiver: Receiver<T>,
}

impl<T, H: Handler<T>> Dispatch for Adapter<T, H> {
    fn deliver(&mut self, control: &Control, delivery: Delivery<'_>) {
        match delivery {
            Delivery::Resume => self.handler.resume(control),
            Delivery::Window(event) => self.handler.window_event(control, event),
            Delivery::UserEvents => {
                while let Ok(event) = self.receiver.try_recv() {
                    self.handler.user_event(control, event);
                }
            }
            Delivery::BeforeWaiting => self.handler.before_waiting(control),
            Delivery::Quit(reason) => {
                let answer = self.handler.quit_requested(control, reason);
                control.state.quit_answer.set(Some(answer));
            }
            Delivery::Exiting => self.handler.exiting(),
            #[cfg(feature = "browser")]
            Delivery::Pump => control.state.embed.run_work(control),
            #[cfg(feature = "browser")]
            Delivery::ClaimKey(held, key, child) => {
                let claimed = self.handler.claims_key(control, held, &key, child);
                control.state.embed.claimed.set(claimed);
            }
        }
    }
}

/// What the handler asked of the window, done once it has returned, since AppKit calls back
/// from inside most of these.
enum Request {
    Visible(bool),
    /// Ask for the person's attention, without taking the keyboard from another app.
    Attention,
    OuterPosition(i32, i32),
    InnerSize(u32, u32),
    ImeAllowed(bool),
    DiscardComposition,
    /// The app's answer to an end it held (`QuitAnswer::Later`).
    AnswerQuit(bool),
    /// Whether the app wants the input source to type ASCII (ADR 0106).
    AsciiInput(bool),
    /// Whether the pointer's moves with no button held are reported (ADR 0120, step 4b-2).
    PointerMotion(bool),
    /// The areas the pointer takes a shape over (ADR 0298).
    PointerAreas(Vec<crate::window::PointerArea>),
    /// Whether the window shows what is behind it where oso draws a translucent background:
    /// while unfocused, with `[ui] unfocused_translucency` above 0 (ADR 0257).
    Translucent(bool),
}

/// An event that came while the handler ran. Only those that keep what the app knows of the
/// window true, and a button's press or release, can come then; they wait for it.
enum Pending {
    Resized,
    ScaleFactorChanged,
    Occluded(bool),
    Focused,
    Unfocused,
    ModifiersChanged(super::Held),
    CloseRequested,
    InputSource(super::InputSource),
    /// A press or a release, so that a drag never misses its end; moves are dropped.
    Mouse(super::Mouse),
}

/// The window layer's state, on the main thread, for the rest of the process.
struct State {
    mtm: MainThreadMarker,
    dispatch: RefCell<Option<Box<dyn Dispatch>>>,
    hooks: OnceCell<Hooks>,
    window: OnceCell<(
        Retained<NSWindow>,
        Retained<OsoView>,
        Retained<WindowDelegate>,
    )>,
    requests: RefCell<Vec<Request>>,
    pending: RefCell<Vec<Pending>>,
    redraw: Cell<bool>,
    /// Other threads sent something while the handler ran.
    users_waiting: Cell<bool>,
    exit: Cell<bool>,
    exited: Cell<bool>,
    deadline: Cell<Option<Instant>>,
    /// Whether oso has the IME on, the cursor's cell the app last gave, and where each
    /// character of a composition is laid out.
    ime: RefCell<gate::ImeGate>,
    /// The loop ended while the handler ran: it hears so once it returns.
    exit_waiting: Cell<bool>,
    /// Whether secure input is wanted, oso is active, its window has the keyboard, and it is
    /// held (ADR 0073).
    secure: Cell<gate::SecureInput>,
    /// The size and the scale the handler was last told, so that it hears only changes.
    reported_size: Cell<(u32, u32)>,
    reported_scale: Cell<f64>,
    /// A frame skipped because the window was hidden, owed until it is visible.
    hidden_frame: Cell<gate::HiddenFrame>,
    /// The areas the pointer takes a shape over, which the view gives AppKit (ADR 0298).
    pointer_areas: RefCell<Vec<crate::window::PointerArea>>,
    panic: RefCell<Option<Box<dyn Any + Send>>>,
    /// A live resize, whose steps are drawn at once (ADR 0077).
    live_resize: Cell<gate::LiveResize>,
    /// The display's refreshes, and the gate they open for frames (ADR 0258).
    refresh: refresh::Refresh,
    /// An event AppKit dispatched (a key, the modifiers, the wheel) is being handled.
    in_event: Cell<bool>,
    /// The input source, as the handler was told of it and as oso chose it (ADR 0106).
    input: RefCell<input_source::SystemTracker>,
    /// A notice of the input source came while one was being switched, and is still to be looked at.
    notice_refused: Cell<bool>,
    /// The handler's answer to the last request to end, while it is being asked.
    quit_answer: Cell<Option<QuitAnswer>>,
    /// AppKit holds an end for the app's answer (`NSTerminateLater`).
    quit_held: Cell<bool>,
    /// Child views, the pump and the keys oso takes first (ADR 0206).
    #[cfg(feature = "browser")]
    embed: embed::Embed,
}

impl State {
    fn new(mtm: MainThreadMarker) -> Self {
        Self {
            mtm,
            dispatch: RefCell::new(None),
            hooks: OnceCell::new(),
            window: OnceCell::new(),
            requests: RefCell::new(Vec::new()),
            pending: RefCell::new(Vec::new()),
            redraw: Cell::new(false),
            users_waiting: Cell::new(false),
            exit: Cell::new(false),
            exited: Cell::new(false),
            deadline: Cell::new(None),
            ime: RefCell::new(gate::ImeGate::default()),
            exit_waiting: Cell::new(false),
            secure: Cell::new(gate::SecureInput::default()),
            reported_size: Cell::new((0, 0)),
            reported_scale: Cell::new(0.0),
            hidden_frame: Cell::new(gate::HiddenFrame::default()),
            pointer_areas: RefCell::new(Vec::new()),
            panic: RefCell::new(None),
            live_resize: Cell::new(gate::LiveResize::default()),
            refresh: refresh::Refresh::default(),
            in_event: Cell::new(false),
            input: RefCell::new(input_source::Tracker::default()),
            notice_refused: Cell::new(false),
            quit_answer: Cell::new(None),
            quit_held: Cell::new(false),
            #[cfg(feature = "browser")]
            embed: embed::Embed::default(),
        }
    }

    /// Runs `handle` for an event AppKit dispatched, after which it reads the view's input
    /// context again by itself.
    fn during_event<R>(&self, handle: impl FnOnce() -> R) -> R {
        let outer = self.in_event.replace(true);
        let result = handle();
        self.in_event.set(outer);
        result
    }

    /// Gives the handler `delivery`, then does what it asked. Nothing reaches a handler that
    /// panicked or has been told the loop is ending.
    fn deliver(&'static self, delivery: Delivery<'_>) {
        if self.panic.borrow().is_some() || self.exited.get() {
            return;
        }
        let Ok(mut dispatch) = self.dispatch.try_borrow_mut() else {
            self.hold(delivery);
            return;
        };
        let Some(handler) = dispatch.as_mut() else {
            return;
        };
        let control = Control { state: self };
        // A pool of its own, so that what a frame or an event autoreleases goes at once.
        let result = autoreleasepool(|_| {
            panic::catch_unwind(AssertUnwindSafe(|| {
                // An Objective-C exception from a call the handler made becomes a panic here,
                // so the panic hook runs as for any other (ADR 0062). Its reason may quote
                // anything, so the message does not carry it.
                if exception::catch(AssertUnwindSafe(|| handler.deliver(&control, delivery)))
                    .is_err()
                {
                    panic!("an Objective-C exception was raised while the app handled an event");
                }
            }))
        });
        drop(dispatch);
        if let Err(payload) = result {
            self.update_secure(gate::SecureInput::release);
            // First, so that nothing reaches the handler again, `exiting` included.
            *self.panic.borrow_mut() = Some(payload);
            // Nothing of a buffer stays for the input method once no handler runs.
            self.update_ime(|ime| ime.set_allowed(false));
            // An end AppKit holds for an answer that will not come goes now. AppKit then ends
            // the process itself, with the copies the panic hook wrote, and the panic is not
            // resumed.
            self.answer_held_quit(true);
            self.stop();
            return;
        }
        self.after_handler();
    }

    /// Keeps an event that came while the handler ran, if it is one that must not be lost.
    fn hold(&self, delivery: Delivery<'_>) {
        let pending = match delivery {
            Delivery::Window(Event::Resized { .. }) => Pending::Resized,
            Delivery::Window(Event::ScaleFactorChanged(_)) => Pending::ScaleFactorChanged,
            Delivery::Window(Event::Occluded(occluded)) => Pending::Occluded(occluded),
            Delivery::Window(Event::Focused) => Pending::Focused,
            Delivery::Window(Event::Unfocused) => Pending::Unfocused,
            Delivery::Window(Event::InputSource(source)) => Pending::InputSource(source),
            Delivery::Window(Event::ModifiersChanged(held)) => Pending::ModifiersChanged(held),
            Delivery::Window(Event::CloseRequested) => Pending::CloseRequested,
            Delivery::Window(Event::Mouse(mouse)) if mouse.action != MouseAction::Moved => {
                Pending::Mouse(mouse)
            }
            Delivery::Window(Event::RedrawRequested) => {
                self.redraw.set(true);
                return;
            }
            // They wait in the channel; the source is signalled again once the handler returns.
            Delivery::UserEvents => {
                self.users_waiting.set(true);
                return;
            }
            // Owed until the handler returns, as the pump's work never runs inside it.
            #[cfg(feature = "browser")]
            Delivery::Pump => {
                self.embed.owe_work();
                return;
            }
            _ => {
                log::debug!("an event came while the handler ran, and was dropped");
                return;
            }
        };
        self.pending.borrow_mut().push(pending);
    }

    /// Does what the handler asked, gives it what waited, and stops the loop if it asked to
    /// exit.
    fn after_handler(&'static self) {
        let requests = self.requests.take();
        for request in requests {
            // One that throws must not drop the rest, as an IME turned off among them.
            if exception::catch(AssertUnwindSafe(|| self.apply(request))).is_err() {
                log::error!("an Objective-C exception was raised by a window request");
            }
        }
        let pending = self.pending.take();
        for event in pending {
            let event = match event {
                Pending::Resized => self.resized_event(),
                Pending::ScaleFactorChanged => Event::ScaleFactorChanged(self.scale_factor()),
                Pending::Occluded(occluded) => Event::Occluded(occluded),
                Pending::Focused => Event::Focused,
                Pending::Unfocused => Event::Unfocused,
                Pending::ModifiersChanged(held) => Event::ModifiersChanged(held),
                Pending::CloseRequested => Event::CloseRequested,
                Pending::InputSource(source) => Event::InputSource(source),
                Pending::Mouse(mouse) => Event::Mouse(mouse),
            };
            self.deliver(Delivery::Window(event));
        }
        if self.users_waiting.take()
            && let Some(hooks) = self.hooks.get()
        {
            hooks.wake.signal();
        }
        #[cfg(feature = "browser")]
        self.embed.pay_owed_work();
        if self.exit_waiting.take() {
            self.exiting();
        }
        if self.exit.get() {
            self.stop();
        }
    }

    fn apply(&'static self, request: Request) {
        if let Request::AnswerQuit(yes) = request {
            self.answer_held_quit(yes);
            return;
        }
        if let Request::AsciiInput(wanted) = request {
            self.ask_ascii(wanted);
            return;
        }
        let Some((window, view, _)) = self.window.get() else {
            return;
        };
        match request {
            // A dev instance asked not to take the keyboard shows its window without making it key.
            Request::Visible(true) if !takes_focus() => window.orderFront(None),
            Request::Visible(true) => window.makeKeyAndOrderFront(None),
            Request::Attention => {
                // The request's number cancels it, which nothing does: it ends by itself once
                // the app is in front.
                let _ = NSApplication::sharedApplication(self.mtm)
                    .requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
            }
            Request::Visible(false) => window.orderOut(None),
            Request::OuterPosition(x, y) => {
                let scale = window.backingScaleFactor();
                let top = primary_screen_height(self.mtm) - f64::from(y) / scale;
                window.setFrameTopLeftPoint(NSPoint::new(f64::from(x) / scale, top));
            }
            Request::InnerSize(width, height) => {
                let scale = window.backingScaleFactor();
                window.setContentSize(NSSize::new(
                    f64::from(width) / scale,
                    f64::from(height) / scale,
                ));
            }
            Request::ImeAllowed(allowed) => {
                // The state first, so that it holds whatever the input method does next.
                self.update_ime(|ime| ime.set_allowed(allowed));
                if !allowed {
                    // The app has committed a composition before it turns the IME off
                    // (ADR 0077), so whatever the input method still holds is dropped.
                    view.discard_marked();
                }
                // AppKit reads the view's input context again after the next event it handles.
                let secret = self.secure.get().wanted();
                if gate::reads_context_now(allowed, secret, self.in_event.get()) {
                    NSApplication::sharedApplication(self.mtm).updateWindows();
                }
            }
            Request::DiscardComposition => view.discard_marked(),
            Request::PointerMotion(wanted) => window.setAcceptsMouseMovedEvents(wanted),
            Request::PointerAreas(areas) => {
                *self.pointer_areas.borrow_mut() = areas;
                window.invalidateCursorRectsForView(view);
            }
            Request::Translucent(translucent) => {
                // All three go together: a window composites what is behind it only when it
                // is not opaque and its background is clear, or the frame paints grey under
                // the layer. The layer's own opacity follows the surface's alpha mode.
                window.setOpaque(!translucent);
                let color = if translucent {
                    NSColor::clearColor()
                } else {
                    NSColor::windowBackgroundColor()
                };
                window.setBackgroundColor(Some(&color));
                // The shadow follows the new alpha.
                window.invalidateShadow();
            }
            // Answered above, with or without a window.
            Request::AnswerQuit(_) | Request::AsciiInput(_) => {}
        }
    }

    /// The loop is ending: the handler hears it once.
    fn exiting(&'static self) {
        // Secure input goes first, whatever else happens, as the process may end next.
        self.update_secure(gate::SecureInput::release);
        if self.panic.borrow().is_some() || self.exited.get() {
            return;
        }
        // Not while the handler runs: it hears it once it returns. AppKit ends the process only
        // once the app has answered yes, which it does outside the handler (ADR 0084).
        if self.dispatch.try_borrow_mut().is_err() {
            self.exit_waiting.set(true);
            return;
        }
        self.deliver(Delivery::Exiting);
        self.exited.set(true);
    }

    fn ime_allowed(&self) -> bool {
        self.ime.borrow().allowed()
    }

    fn update_ime(&self, change: impl FnOnce(&mut gate::ImeGate)) {
        change(&mut self.ime.borrow_mut());
    }

    /// Other threads sent something.
    fn users_sent(&'static self) {
        self.deliver(Delivery::UserEvents);
    }

    /// The loop is about to wait: the handler hears it, then a frame is drawn if one was asked
    /// for and the frame gate is open (ADR 0258), and the timer is set for the deadline.
    fn before_waiting(&'static self) {
        // A run loop nested in the handler: the wait after the handler returns comes later.
        if self.dispatch.try_borrow().is_err() {
            return;
        }
        // Before the frame, which then shows whether oso's window has the keyboard.
        #[cfg(feature = "browser")]
        self.take_back_lost_key();
        self.deliver(Delivery::BeforeWaiting);
        // A refused enable or release is asked for again at each turn, and costs nothing when
        // there is none.
        self.update_secure(|_| {});
        let look_again = self.check_hidden_frame();
        // Otherwise the frame waits for the display's next refresh, from what is new by then.
        if self.redraw.get() && self.refresh.may_draw() {
            self.redraw.set(false);
            if self.window.get().is_some() {
                self.deliver(Delivery::Window(Event::RedrawRequested));
            }
        }
        // The frame is presented, so the key that asked is not held (ADR 0158).
        self.settle_ascii();
        self.look_at_held_notice();
        let Some(hooks) = self.hooks.get() else {
            return;
        };
        // A frame owed while the gate is shut comes with the refresh, or at the gate's own
        // deadline if none does.
        let paced = self.redraw.get().then(|| self.refresh.opens_at()).flatten();
        if self.redraw.get() && paced.is_none() {
            // The frame asked for another: go round once more instead of waiting. A wake-up
            // alone, as no other thread sent anything.
            hooks.wake.wake_up();
        }
        let wake = [self.deadline.get(), look_again, paced]
            .into_iter()
            .flatten()
            .min();
        hooks.wake_at(wake);
    }
}

/// Whether oso takes the keyboard as it starts and shows its window: always, but in a dev build
/// started with `OSO_DEV_NO_ACTIVATE` set, which neither activates nor makes its window key, and
/// so leaves the keyboard to the app in front, for checks that run beside the person's own apps.
fn takes_focus() -> bool {
    #[cfg(feature = "dev")]
    if std::env::var_os("OSO_DEV_NO_ACTIVATE").is_some() {
        return false;
    }
    true
}
