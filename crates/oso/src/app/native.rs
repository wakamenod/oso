//! oso's own macOS window layer, in place of winit there since ADR 0070's stage 3: the same
//! loop, window and waker as `shell` gives on Windows and Linux, over
//! `oso_platform::window`'s, so the rest of the app does not know which one runs.
//!
//! Must not depend on: what an event does. Each one goes to the app's handler for it, and
//! nothing here reads the editor.

use std::sync::Arc;
use std::time::Instant;

use oso_core::frame::PixelRect;
use oso_platform::text::TextSystem;
use oso_platform::window::{
    self as platform, Control, CursorArea, Event, Handler, QuitAnswer, QuitReason,
};
use oso_render::RenderState;

use super::{App, UserEvent};

/// The window's title.
const TITLE: &str = "oso Editor";

/// This layer commits a composition when oso turns the IME off (ADR 0077).
pub(super) const COMMITS_WHEN_TURNED_OFF: bool = true;

/// This layer answers the input method's questions from what the app gives it: where the
/// composition is drawn, and the excerpt of the cursor's line (ADR 0077).
pub(super) const ANSWERS_INPUT_METHOD: bool = true;

/// Runs the event loop until it ends. `start` makes the app, given the waker other threads
/// reach it through, before the window opens. `started` is when the process started.
pub fn run(started: Instant, start: impl FnOnce(Waker) -> App) {
    platform::run(|waker| {
        log::debug!("event loop built {:?} after start", started.elapsed());
        start(Waker(waker))
    });
}

/// Wakes the event loop from another thread with a [`UserEvent`].
#[derive(Clone)]
pub struct Waker(platform::Waker<UserEvent>);

impl Waker {
    /// Sends `event` to the UI thread. `false` once the event loop is gone.
    pub fn send(&self, event: UserEvent) -> bool {
        self.0.send(event)
    }
}

/// The running event loop, lent to the app while it handles an event.
pub(super) struct Loop<'a>(&'a Control);

impl Loop<'_> {
    /// Ends the loop once the app has handled this event.
    pub(super) fn exit(&self) {
        self.0.exit();
    }

    /// Whether [`Loop::exit`] was called.
    pub(super) fn exiting(&self) -> bool {
        self.0.exit_requested()
    }

    /// From now on, the loop sleeps while no event comes. This only says how it waits; it
    /// never blocks.
    pub(super) fn sleep_when_idle(&self) {
        self.0.sleep_when_idle();
    }

    /// From now on, the loop also wakes when `deadline` passes, with no event.
    pub(super) fn wake_at(&self, deadline: Instant) {
        self.0.wake_at(deadline);
    }

    /// Gives the OS the app's answer to an end it held (ADR 0084).
    pub(super) fn answer_quit(&self, yes: bool) {
        self.0.answer_quit(yes);
    }

    /// Opens the window.
    pub(super) fn open_window(&self) -> Window {
        Window(self.0.open_window(TITLE))
    }

    /// Starts the message pump for the browser: `work` runs when the pump is asked, and at the
    /// latest `fallback` after it last ran (ADR 0206).
    #[cfg(all(feature = "browser", target_arch = "aarch64"))]
    pub(super) fn start_pump(
        &self,
        fallback: std::time::Duration,
        mut work: impl FnMut() + 'static,
    ) -> platform::Pump {
        self.0.start_pump(fallback, move |_| work())
    }

    /// Stops the browser's message pump.
    #[cfg(all(feature = "browser", target_arch = "aarch64"))]
    pub(super) fn stop_pump(&self) {
        self.0.stop_pump();
    }
}

/// The OS window. Sizes and places are physical pixels.
pub(super) struct Window(platform::Window);

impl Window {
    /// A view in the window for a browser's page (ADR 0206).
    #[cfg(all(feature = "browser", target_arch = "aarch64"))]
    pub(super) fn add_child_view(&self) -> platform::ChildView {
        self.0.add_child_view()
    }

    /// Posts `key` to oso's own event queue, for the dev socket (ADR 0206, B3a). `false` if the
    /// window layer does not make it.
    #[cfg(feature = "dev")]
    pub(super) fn post_key(&self, key: crate::dev::NativeKey) -> bool {
        use crate::dev::NativeKey;
        use oso_platform::window::{Held, PostedKey};
        let posted = match key {
            NativeKey::Char {
                c,
                control,
                meta,
                shift,
            } => {
                let held = [
                    (control, Held::CONTROL),
                    (meta, Held::LOGO),
                    (shift, Held::SHIFT),
                ]
                .into_iter()
                .filter(|(on, _)| *on)
                .fold(Held::NONE, |all, (_, held)| all | held);
                PostedKey::Char(c, held)
            }
            NativeKey::Return => PostedKey::Return(Held::NONE),
            NativeKey::Backspace => PostedKey::Backspace,
            NativeKey::Escape => PostedKey::Escape,
            NativeKey::Eisu => PostedKey::Eisu,
            NativeKey::Kana => PostedKey::Kana,
        };
        self.0.post_key(posted)
    }

    /// Posts a left click at `x`, `y` pixels to oso's own event queue, for the dev socket
    /// (ADR 0206, B3b). `false` outside the window's content.
    #[cfg(feature = "dev")]
    pub(super) fn post_click(&self, x: u32, y: u32) -> bool {
        self.0.post_click(x, y)
    }

    /// Gives the keyboard back to oso's own view, unless it has it (ADR 0206, B3a).
    #[cfg(all(feature = "browser", target_arch = "aarch64"))]
    pub(super) fn focus_oso(&self) {
        self.0.focus_oso();
    }

    /// What the view with the keyboard inside a page's view says of its text now, or `None`
    /// while no page's view has it (ADR 0313).
    #[cfg(all(feature = "browser", target_arch = "aarch64"))]
    pub(super) fn child_input(&self) -> Option<platform::ChildInput> {
        self.0.child_input()
    }

    /// When the wheel last scrolled over a page's view, which tells oso nothing (ADR 0313).
    #[cfg(all(feature = "browser", target_arch = "aarch64"))]
    pub(super) fn child_wheeled(&self) -> Option<std::time::Instant> {
        self.0.child_wheeled()
    }

    /// Sets up the renderer for this window, `width` x `height` pixels, drawing text
    /// with `text_system`, and a scaled line's with `scaled` (ADR 0246).
    pub(super) fn start_renderer(
        &self,
        width: u32,
        height: u32,
        (text_system, scaled): (Box<dyn TextSystem>, Box<dyn TextSystem>),
    ) -> RenderState {
        pollster::block_on(RenderState::new(
            Arc::new(self.0.render_target()),
            width,
            height,
            text_system,
            scaled,
        ))
    }

    /// The drawable area's size.
    pub(super) fn inner_size(&self) -> (u32, u32) {
        self.0.inner_size()
    }

    pub(super) fn scale_factor(&self) -> f64 {
        self.0.scale_factor()
    }

    pub(super) fn request_redraw(&self) {
        self.0.request_redraw();
    }

    /// A frame was presented, after its acquire waited `acquire_waited` for a drawable: the
    /// next is drawn at the display's next refresh, or the one after if the wait shows frames
    /// queued (ADR 0258, ADR 0262).
    pub(super) fn frame_presented(&self, acquire_waited: std::time::Duration) {
        self.0.frame_presented(acquire_waited);
    }

    /// The surface was configured again: the next frame may be drawn at once (ADR 0258).
    pub(super) fn surface_configured(&self) {
        self.0.surface_configured();
    }

    /// A key asked for the next frame: it does not wait behind a frame that was not a key's.
    pub(super) fn key_frame(&self) {
        self.0.key_frame();
    }

    /// A float still moves: its next frame comes at the second refresh from now (ADR 0258).
    pub(super) fn motion_frame(&self) {
        self.0.motion_frame();
    }

    /// oso's own layer draws a frame owed at the display's refresh by itself (ADR 0258).
    pub(super) fn pace_frames(&self) -> Option<Instant> {
        None
    }

    /// A frame skipped because the window was hidden: drawn once it is visible again.
    pub(super) fn redraw_when_visible(&self) {
        self.0.redraw_when_visible();
    }

    pub(super) fn set_visible(&self, visible: bool) {
        self.0.set_visible(visible);
    }

    /// Asks for the person's attention for an agent session: on macOS nothing does, as the Dock's
    /// bounce told no one what it meant (ADR 0121, as amended).
    pub(super) fn request_session_attention(&self, kind: oso_platform::notify::Kind) {
        let _ = kind;
    }

    /// Asks for the person's attention, without taking the keyboard from another app.
    pub(super) fn request_attention(&self) {
        self.0.request_attention();
    }

    /// Where the window's frame is on the screen. For the restart handoff.
    pub(super) fn outer_position(&self) -> Option<(i32, i32)> {
        self.0.outer_position()
    }

    pub(super) fn set_outer_position(&self, x: i32, y: i32) {
        self.0.set_outer_position(x, y);
    }

    /// Asks for a drawable area of `width` x `height`. It is applied once the app has handled
    /// this event, and a `Resized` says what it came to, so this gives no size.
    pub(super) fn request_inner_size(&self, width: u32, height: u32) -> Option<(u32, u32)> {
        self.0.request_inner_size(width, height);
        None
    }

    pub(super) fn set_ime_allowed(&self, allowed: bool) {
        self.0.set_ime_allowed(allowed);
    }

    /// Whether the pointer's moves with no button held are wanted (ADR 0120, step 4b-2).
    pub(super) fn set_pointer_motion(&self, wanted: bool) {
        self.0.set_pointer_motion(wanted);
    }

    /// The areas the pointer takes a shape over (ADR 0298).
    pub(super) fn set_pointer_areas(&self, areas: Vec<oso_platform::window::PointerArea>) {
        self.0.set_pointer_areas(areas);
    }

    /// Whether the window shows what is behind its translucent background (ADR 0257).
    pub(super) fn set_translucent(&self, translucent: bool) {
        self.0.set_translucent(translucent);
    }

    /// Makes the app look dark or light, and tells its web pages so (ADR 0329).
    pub(super) fn set_dark(&self, dark: bool) {
        self.0.set_dark(dark);
    }

    /// Whether the person asked the system for less motion (ADR 0299).
    pub(super) fn reduces_motion(&self) -> bool {
        self.0.reduces_motion()
    }

    /// Whether the app wants secure input (ADR 0073).
    pub(super) fn set_secure_input(&self, wanted: bool) {
        self.0.set_secure_input(wanted);
    }

    /// Whether the app wants the input source to type ASCII (ADR 0106).
    pub(super) fn set_ascii_input(&self, wanted: bool) {
        self.0.set_ascii_input(wanted);
    }

    /// A terminal opened: an ASCII-capable input source, kept (ADR 0336).
    pub(super) fn choose_ascii_input(&self) {
        self.0.choose_ascii_input();
    }

    /// Whether secure input is wanted, held by the window, and on in the system, for the
    /// dev socket.
    #[cfg(feature = "dev")]
    pub(super) fn secure_input(&self) -> Option<(bool, bool, bool)> {
        Some(self.0.secure_input())
    }

    /// Whether this dev instance shows no window (ADR 0381).
    #[cfg(feature = "dev")]
    pub(super) fn shows_nothing(&self) -> bool {
        self.0.shows_nothing()
    }

    /// The steps of the last live resize and the frames drawn for them, for the dev socket.
    #[cfg(feature = "dev")]
    pub(super) fn live_resize(&self) -> Option<(u32, u32)> {
        Some(self.0.live_resize_counts())
    }

    /// Whether the view gives the input method a context, for the dev socket.
    #[cfg(feature = "dev")]
    pub(super) fn input_context(&self) -> Option<(bool, bool)> {
        Some(self.0.input_context())
    }

    /// Drops the composition the input method holds, with no commit.
    pub(super) fn discard_composition(&self) {
        self.0.discard_composition();
    }

    /// Tells the input method where the cursor's cell is, for its candidate window. The
    /// native layer only keeps it, and answers the input method with it when asked.
    pub(super) fn set_ime_cursor_area(&self, area: PixelRect) {
        self.0.set_ime_cursor_area(cursor_area(area));
    }

    /// Tells the input method where the composition `text` is drawn: its first cell, and
    /// where each of its characters is from that cell's left (ADR 0077). Only kept, as the
    /// cursor area is.
    pub(super) fn set_ime_preedit(&self, laid_out: Option<(&str, PixelRect, &[f32])>) {
        let laid_out =
            laid_out.map(|(text, first, positions)| (text, cursor_area(first), positions));
        self.0.set_ime_preedit(laid_out);
    }

    /// Gives the input method the excerpt of the cursor's line, taken from `excerpt`, and
    /// where the cursor is in it in bytes, or none (ADR 0077). Only kept, and read while the
    /// IME is on.
    pub(super) fn set_ime_excerpt(&self, excerpt: &mut String, cursor: Option<usize>) {
        self.0.set_ime_excerpt(excerpt, cursor);
    }

    /// How long the excerpt the window holds is, and where the cursor is in it, for the dev
    /// socket. No text.
    #[cfg(feature = "dev")]
    pub(super) fn ime_excerpt_extent(&self) -> Option<(usize, usize)> {
        self.0.ime_excerpt_extent()
    }
}

impl Handler<UserEvent> for App {
    fn resume(&mut self, control: &Control) {
        self.open_window(&Loop(control));
    }

    fn user_event(&mut self, control: &Control, event: UserEvent) {
        self.handle_user_event(&Loop(control), event);
    }

    fn window_event(&mut self, control: &Control, event: Event<'_>) {
        self.handle_window_event(&Loop(control), event);
    }

    fn before_waiting(&mut self, control: &Control) {
        self.before_waiting(&Loop(control));
    }

    fn quit_requested(&mut self, control: &Control, reason: QuitReason) -> QuitAnswer {
        self.quit_requested(&Loop(control), reason)
    }

    /// The event loop is ending, on every exit. `applicationWillTerminate` leads here when the
    /// OS's request to end was answered yes.
    fn exiting(&mut self) {
        self.ending();
    }

    /// Whether oso takes a key from a page that has the keyboard (ADR 0206, B3a).
    #[cfg(all(feature = "browser", target_arch = "aarch64"))]
    fn claims_key(
        &mut self,
        _: &Control,
        held: oso_platform::window::Held,
        key: &oso_platform::window::KeyInput<'_>,
        child: oso_platform::window::ChildInput,
    ) -> bool {
        self.page_claims_key(held, key, child)
    }
}

/// `rect` as the window layer takes a place for the input method.
fn cursor_area(rect: PixelRect) -> CursorArea {
    CursorArea {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}
