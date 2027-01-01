//! Touching a device (ADR 0357, step 3) on the UI thread: which device the mouse and the wheel
//! are on, its buttons by the keys, and when a finger must come up without the person.
//!
//! Must not depend on: a helper or a file: what goes to the device goes to the frames' thread.
//!
//! - Only a live picture is touched, whose device said that it takes it. A still is of another
//!   moment.
//! - Before each wait of the event loop, a finger comes up whose device no window shows any
//!   more, or shows otherwise; while oso has not the focus, or holds input, as a prompt does;
//!   and the button's once another window is selected.

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::window::WindowId;
use oso_device::message::Button;
use oso_platform::window::{Position, Wheel};
use oso_render::DeviceFrame;

use super::shown::{Shown, State};
use super::touch::{Sent, Target, on_screen, point};
use super::which::{DeviceId, Folded};
use super::worker::Job;
use super::{App, Devices};
use crate::app::cards::text_grid;
use crate::app::images::whole;
use crate::app::input::{WHEEL_COLUMNS, WHEEL_ROWS};

/// Why a device that is live is not touched, as the echo area says it.
pub(super) fn takes_no_touch(shown: &Shown) -> String {
    let name = &shown.name;
    if shown.id.is_emulator() {
        return format!("{name} takes no touch now: the emulator does not take what oso says");
    }
    format!("{name} takes no touch: the simulator's input service does not answer")
}

impl Devices {
    /// The finger comes up, if it is down.
    pub(super) fn lift(&mut self) {
        let Self { touch, live, .. } = self;
        touch.lifts(&mut |sent: Sent| live.touch(sent));
    }
}

impl App {
    /// The finger comes up, if it is down, and the circle under the button's goes.
    pub(super) fn lift_finger(&mut self) {
        if let Some((on, button)) = self.devices.touch.on() {
            let buffer = on.buffer;
            if button {
                self.request_redraw();
            }
            self.person_touches(buffer);
        }
        self.devices.lift();
    }

    /// The device whose frame is drawn in `window`, the frame, and where `at` is in the pane, in
    /// pixels.
    fn device_under(
        &self,
        window: WindowId,
        at: Position,
    ) -> Option<(&Shown, DeviceFrame, (f64, f64))> {
        if self.devices.shown.is_empty() {
            return None;
        }
        let buffer = self.editor.window_by_id(window)?.buffer();
        let shown = self
            .devices
            .shown
            .iter()
            .find(|shown| shown.buffer == buffer)?;
        let text = self.editor.frame().regions(window)?.text;
        let grid = self.view.as_ref()?.render_state.pixel_grid();
        let rect = text_grid(&self.editor, grid, (window, text)).rect(text);
        let area = (whole(rect.width), whole(rect.height));
        let frame = DeviceFrame::fitted(area, shown.shape()).filter(|_| shown.framed())?;
        let place = (at.x - f64::from(rect.x), at.y - f64::from(rect.y));
        Some((shown, frame, place))
    }

    /// The finger's target if `shown`, in `window`, takes touches.
    fn target(shown: &Shown, window: WindowId) -> Option<Target> {
        Some(Target {
            id: shown.id.clone(),
            run: shown.touchable()?,
            shape: shown.shape(),
            buffer: shown.buffer,
            window,
        })
    }

    /// A left press at `at` on `window`: `None` if it shows no device in its frame, and else
    /// whether a finger went down. The first press on a window not selected touches too.
    pub(in crate::app) fn device_pressed(
        &mut self,
        window: WindowId,
        at: Position,
    ) -> Option<bool> {
        self.device_under(window, at)?;
        self.end_device_hints(None);
        let (shown, frame, place) = self.device_under(window, at)?;
        let Some(at) = on_screen(frame, place) else {
            return Some(false);
        };
        let Some(target) = Self::target(shown, window) else {
            if shown.refuses() {
                let why = takes_no_touch(shown);
                self.editor.echo(why);
            }
            return Some(false);
        };
        self.person_touches(target.buffer);
        let Devices { touch, live, .. } = &mut self.devices;
        touch.presses(target, at, &mut |sent| live.touch(sent));
        self.request_redraw();
        Some(true)
    }

    /// The button's finger goes with the pointer, past the screen's edge along it.
    pub(in crate::app) fn device_dragged(&mut self, window: WindowId, at: Position) {
        let Some((_, frame, place)) = self.device_under(window, at) else {
            return;
        };
        let Devices { touch, live, .. } = &mut self.devices;
        touch.drags(point(frame, place), Instant::now(), &mut |sent| {
            live.touch(sent);
        });
        self.request_redraw();
    }

    /// The button came up, or its drag may not go on.
    pub(in crate::app) fn device_released(&mut self) {
        if matches!(self.devices.touch.on(), Some((_, true))) {
            self.lift_finger();
        }
    }

    /// The wheel turned by `delta` at `at` over `window`: the finger goes as far as a text's
    /// content would. Whether that shows a device, which the wheel never scrolls as text.
    pub(in crate::app) fn wheel_device(
        &mut self,
        window: WindowId,
        delta: Wheel,
        at: Option<Position>,
    ) -> bool {
        if at.and_then(|at| self.device_under(window, at)).is_none() {
            return false;
        }
        self.end_device_hints(None);
        let Some((shown, frame, place)) = at.and_then(|at| self.device_under(window, at)) else {
            return false;
        };
        let by = match (delta, &self.view) {
            (Wheel::Pixels { x, y }, _) => (x, y),
            (Wheel::Lines { x, y }, Some(view)) => {
                let cell = view.render_state.cell_metrics();
                let (width, height) = (f64::from(cell.width), f64::from(cell.height));
                let (columns, rows) = (f64::from(x) * WHEEL_COLUMNS, f64::from(y) * WHEEL_ROWS);
                (columns * width, rows * height)
            }
            (Wheel::Lines { .. }, None) => return true,
        };
        let target = Self::target(shown, window);
        if let Some(target) = target.filter(|_| !self.oso_holds_input() && self.terminals.focused) {
            self.person_touches(target.buffer);
            let Devices { touch, live, .. } = &mut self.devices;
            touch.wheels(target, (frame, place), by, Instant::now(), &mut |sent| {
                live.touch(sent);
            });
        }
        true
    }

    /// Presses `button` of the device `buffer` shows, or says why not.
    pub(super) fn press_device(&mut self, buffer: BufferId, button: Button) {
        self.end_device_hints(None);
        let Some(shown) = self.devices.of_buffer(buffer) else {
            return;
        };
        let of_androids = match button {
            Button::Back => Some("Back"),
            Button::Recents => Some("Recents"),
            Button::Home | Button::Lock => None,
        };
        if let Some(its) = of_androids.filter(|_| !shown.id.is_emulator()) {
            let said = format!("{} has no {its} button: Android devices do", shown.name);
            return self.editor.echo(said);
        }
        let said = match shown.touchable() {
            Some(run) => {
                let id = shown.id.clone();
                // A finger on the screen would make another gesture of it.
                self.lift_finger();
                self.person_touches(buffer);
                return self.devices.live.press(id, run, button);
            }
            None if shown.refuses() => takes_no_touch(shown),
            None => format!("{} is not live, so its buttons do nothing", shown.name),
        };
        self.editor.echo(said);
    }

    /// Turns the device `buffer` shows on its side, or upright again.
    pub(super) fn turn_device(&mut self, buffer: BufferId) {
        self.end_device_hints(None);
        let Some(shown) = self.devices.of_buffer(buffer) else {
            return;
        };
        if !matches!(shown.state, State::On(_)) {
            let said = format!("{} is not on, so it cannot be turned", shown.name);
            return self.editor.echo(said);
        }
        let (id, way) = (shown.id.clone(), shown.turns());
        self.lift_finger();
        self.person_touches(buffer);
        self.send_device(Job::Turn(id, way));
    }

    /// `id` was turned, or why not.
    pub(super) fn device_turned(
        &mut self,
        id: &DeviceId,
        turned: Result<(), String>,
        now: Instant,
    ) {
        let Some(shown) = self.devices.of_id(id) else {
            return;
        };
        shown.turned(turned.is_ok(), now);
        if let Err(why) = turned {
            let said = format!("{} was not turned: {why}", shown.name);
            self.editor.echo(said);
        }
        // An emulator's picture is asked for as a frame is drawn.
        self.request_redraw();
    }

    /// Closes the device `buffer` shows if it is open, or opens it, or sets it `half` open.
    pub(super) fn fold_device(&mut self, buffer: BufferId, half: bool) {
        self.end_device_hints(None);
        let Some(shown) = self.devices.of_buffer(buffer) else {
            return;
        };
        if !matches!(shown.state, State::On(_)) {
            let said = format!("{} is not on, so it cannot be folded", shown.name);
            return self.editor.echo(said);
        }
        let id = shown.id.clone();
        self.lift_finger();
        self.person_touches(buffer);
        let sdk = self.configuration.device().android_sdk.clone();
        self.send_device(Job::Fold { id, half, sdk });
    }

    /// `id` is folded so now, or does not fold, or why it was not.
    pub(super) fn device_folded(
        &mut self,
        id: &DeviceId,
        folded: Result<Option<Folded>, String>,
        now: Instant,
    ) {
        let Some(shown) = self.devices.of_id(id) else {
            return;
        };
        match folded {
            Ok(Some(folded)) => {
                shown.fold.becomes(folded, now);
                shown.fit.again();
            }
            Ok(None) => {
                let said = format!("{} does not fold", shown.name);
                self.editor.echo(said);
            }
            Err(why) => {
                shown.fit.again();
                let said = format!("{} was not folded: {why}", shown.name);
                self.editor.echo(said);
            }
        }
        // Its picture is asked for as a frame is drawn.
        self.request_redraw();
    }

    /// The finger comes up if it may not stay down, and does what is due while it rests.
    pub(super) fn touch_due(&mut self, now: Instant) {
        let Some((on, button)) = self.devices.touch.on() else {
            return;
        };
        let shown = (self.devices.shown.iter()).find(|shown| shown.buffer == on.buffer);
        let window = self.editor.window_by_id(on.window);
        let stays = shown
            .and_then(|shown| Self::target(shown, on.window))
            .as_ref()
            == Some(on)
            && window.is_some_and(|window| window.buffer() == on.buffer)
            && (!button || self.editor.tiled().0.id() == on.window)
            && self.device_seen(on.buffer) == (true, true)
            && !self.watch.out_of_sight()
            && !self.oso_holds_input();
        if !stays {
            return self.lift_finger();
        }
        let buffer = on.buffer;
        let Devices { touch, live, .. } = &mut self.devices;
        touch.rests(now, &mut |sent| live.touch(sent));
        if touch.on().is_none() {
            self.person_touches(buffer);
        }
    }
}
