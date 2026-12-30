//! The device pane (ADR 0357, step 1): a simulator's still picture in an ordinary window. This
//! is the UI thread's part: what the commands asked, what the devices' thread told, and which
//! devices oso turned on and may shut down.
//!
//! Must not depend on: processes or the file system on the UI thread, which `simctl` and
//! `stills` touch on the devices' thread; a private framework.
//!
//! - The thread starts at the first command that needs it. Opening a file or a project asks it
//!   nothing.
//! - A device oso turned on is shut down only after a question: once its buffer is gone, by its
//!   key, and once for all of them at an exit, also those left on at the first question.
//! - What `simctl` says and a device's name go to the echo area, the prompt and the device's
//!   buffer, never to `*Messages*` or the log.

use std::path::PathBuf;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::DeviceRequest;
use oso_core::minibuffer::PromptId;
use oso_device::message::Button;

use super::{App, UserEvent};
use crate::commands::device::SHUT_DOWN_COMMAND;
use shown::{Shown, State};
use simctl::{Device, Simctl, Udid};
use worker::{Job, Told, Worker};

mod act;
mod asked;
mod carried;
mod choose;
mod frames;
mod hands;
mod hints;
mod keys;
mod lending;
mod letters;
mod live;
mod look;
#[cfg(feature = "dev")]
mod made_up;
mod paste;
mod picture;
mod shown;
pub(in crate::app) mod simctl;
mod stills;
mod touch;
mod words;
mod worker;

/// What the devices' thread told, for the event loop to hand back.
#[derive(Debug)]
pub struct Done(Told);

/// The devices' state on the UI thread.
#[derive(Default)]
pub(in crate::app) struct Devices {
    worker: Option<Worker>,
    /// Those a buffer shows.
    shown: Vec<Shown>,
    /// The list as `simctl` gave it last.
    known: Vec<Device>,
    /// The prompt that chooses one.
    choosing: Option<PromptId>,
    /// The one last opened, and the UDID that comes first in it.
    prompt: Option<PromptId>,
    first: Option<String>,
    /// Those oso turned on whose buffer is gone.
    left: Vec<Left>,
    question: Option<Question>,
    live: frames::Live,
    touch: touch::Touch,
    keys: keys::Keys,
    hints: hints::Hints,
    lending: lending::Lending,
    looks: look::Looks,
    acts: act::Acts,
    pasting: Option<paste::Pasting>,
    /// The person agreed to it as they left.
    shut_down_at_exit: bool,
    #[cfg(feature = "dev")]
    made_up: Option<made_up::MadeUp>,
}

/// A device oso turned on, which no buffer shows any more.
struct Left {
    udid: Udid,
    name: String,
    /// The person was asked about it.
    asked: bool,
}

/// The question whether to shut a device down.
struct Question {
    prompt: PromptId,
    udid: Udid,
}

impl Devices {
    /// The names of those oso turned on and may shut down.
    fn turned_on(&self) -> Vec<String> {
        (self.shown.iter().filter(|shown| shown.turned_on))
            .map(|shown| shown.name.clone())
            .chain(self.left.iter().map(|left| left.name.clone()))
            .collect()
    }

    fn of_buffer(&mut self, buffer: BufferId) -> Option<&mut Shown> {
        self.shown.iter_mut().find(|shown| shown.buffer == buffer)
    }

    fn of_udid(&mut self, udid: &Udid) -> Option<&mut Shown> {
        self.shown.iter_mut().find(|shown| shown.udid == *udid)
    }

    fn name_of(&self, udid: &Udid) -> String {
        let shown = (self.shown.iter()).map(|shown| (&shown.udid, &shown.name));
        (shown.chain(self.left.iter().map(|left| (&left.udid, &left.name))))
            .find(|(of, _)| *of == udid)
            .map_or_else(|| "The device".into(), |(_, name)| name.clone())
    }

    fn idle(&self) -> bool {
        self.shown.is_empty() && self.left.is_empty() && self.question.is_none()
    }
}

impl App {
    /// After an event: carries out what commands asked of the devices, and sees which devices'
    /// buffers went.
    pub(super) fn sync_devices(&mut self) {
        for request in self.editor.take_device_requests() {
            match request {
                DeviceRequest::Open => self.open_device_prompt(),
                DeviceRequest::Choose(row) => self.choose_device(&row),
                DeviceRequest::Refresh(buffer) => {
                    if let Some(shown) = self.devices.of_buffer(buffer) {
                        shown.wanted_again(Instant::now());
                    }
                }
                DeviceRequest::Home(buffer) => self.press_device(buffer, Button::Home),
                DeviceRequest::Lock(buffer) => self.press_device(buffer, Button::Lock),
                DeviceRequest::Rotate(buffer) => self.turn_device(buffer),
                DeviceRequest::HandOver(buffer) => self.hand_keys_over(buffer),
                DeviceRequest::Hints(buffer) => self.start_device_hints(buffer),
                DeviceRequest::Lend(buffer) => self.lend_device(buffer),
                DeviceRequest::EndLoan(buffer) => self.stop_lending_device(buffer),
                DeviceRequest::LendTo(row) => self.device_borrower_chosen(&row),
                DeviceRequest::ConfirmLend(lent) => self.device_lend_confirmed(lent),
                DeviceRequest::Key { buffer, key } => self.typed_at_device(buffer, key.0),
                DeviceRequest::Paste { buffer, paste } => self.paste_to_device(buffer, paste),
                DeviceRequest::SavePicture { buffer, path } => self.save_picture(buffer, path),
                DeviceRequest::ShutDown(buffer) => self.ask_to_shut_down(buffer),
                DeviceRequest::ConfirmShutDown => self.shut_device_down(),
                DeviceRequest::ShutDownAtExit => self.devices.shut_down_at_exit = true,
                DeviceRequest::StopWaiting => {
                    for boot in self
                        .devices
                        .shown
                        .iter()
                        .filter_map(|shown| shown.boot.as_ref())
                    {
                        boot.stop();
                    }
                    for shown in &mut self.devices.shown {
                        shown.again = false;
                    }
                    self.give_simulator_up();
                }
            }
        }
        if !self.devices.idle() {
            self.note_killed_devices();
            self.settle_device_keys();
            self.settle_paste();
            self.note_devices();
        }
        self.settle_device_loans();
        let waits = self.devices.shown.iter().any(|shown| shown.boot.is_some());
        (self.editor).set_device_waits(waits || self.waits_for_simulator());
    }

    /// The buffers killed since: a device oso turned on is asked about.
    fn note_killed_devices(&mut self) {
        let (editor, devices) = (&self.editor, &mut self.devices);
        let killed: Vec<Shown> = (devices.shown)
            .extract_if(.., |shown| editor.buffer(shown.buffer).is_none())
            .collect();
        let gone: Vec<Udid> = killed.iter().map(|shown| shown.udid.clone()).collect();
        for shown in killed {
            if (devices.touch.on()).is_some_and(|(on, _)| on.buffer == shown.buffer) {
                devices.lift();
            }
            devices.lift_agent(shown.buffer);
            devices.live.hides(&shown);
            // Its boot goes on, and nothing waits for it.
            if let Some(boot) = &shown.boot {
                boot.stop();
            }
            if shown.turned_on {
                devices.left.push(Left {
                    udid: shown.udid,
                    name: shown.name,
                    asked: false,
                });
            }
        }
        if devices.shown.is_empty() {
            devices.live.rests();
        }
        // `n` or `C-g`: the device stays on, and the exit asks about it once more.
        let open: Vec<PromptId> = (editor.prompts().iter())
            .map(|prompt| prompt.id())
            .collect();
        (devices.question).take_if(|question| !open.contains(&question.prompt));
        if devices.question.is_none()
            && let Some(left) = devices.left.iter_mut().find(|left| !left.asked)
        {
            left.asked = true;
            let udid = left.udid.clone();
            self.ask_about_device(udid);
        }
        for udid in gone {
            self.simulator_goes(udid.as_str());
        }
    }

    /// Brings what the editor knows of the devices up to date: their buffers' text and state, and
    /// what an exit asks about.
    fn note_devices(&mut self) {
        let now = Instant::now();
        let mut changed = false;
        for shown in &self.devices.shown {
            let Some(buffer) = self.editor.buffer(shown.buffer) else {
                continue;
            };
            let text = words::text(&shown.says(now));
            let gets = self.keys_go_to_device(shown.buffer);
            let note = shown.note(gets, self.devices.hints.searches(shown.buffer));
            let (new_text, new_note) = (
                buffer.text().to_string() != text,
                buffer.mode_note() != note,
            );
            if new_text {
                self.editor.set_internal_text(shown.buffer, &text);
            }
            if new_note {
                self.editor.set_mode_note(shown.buffer, note);
            }
            changed |= new_text || new_note;
        }
        self.editor.set_devices_turned_on(self.devices.turned_on());
        if changed {
            self.request_redraw();
        }
    }

    /// The event loop is about to wait: takes the stills that are due, and counts a boot's
    /// seconds.
    pub(super) fn devices_due(&mut self) {
        if self.devices.shown.is_empty() {
            return;
        }
        let now = Instant::now();
        // Before the device is hidden, which ends its helper.
        self.touch_due(now);
        self.acts_due(now);
        self.watch_devices(now);
        self.device_hints_due(now);
        self.settle_device_keys();
        self.settle_paste();
        for at in 0..self.devices.shown.len() {
            let seen = self.device_seen(self.devices.shown[at].buffer);
            if self.devices.shown[at].due(now, seen) {
                let udid = self.devices.shown[at].udid.clone();
                self.devices.shown[at].takes();
                self.send_device(Job::Still(udid));
            }
            if (self.devices.shown[at].picture.refit).is_some_and(|refit| refit <= now) {
                self.request_redraw();
            }
        }
        self.note_devices();
    }

    /// When [`Self::devices_due`] has something to do again.
    pub(super) fn devices_deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        (self.devices.shown.iter())
            .flat_map(|shown| {
                let seen = self.device_seen(shown.buffer);
                let refit = shown.picture.refit.filter(|_| seen.0);
                [shown.wakes(now, seen), refit]
            })
            .flatten()
            .chain(self.devices.touch.wakes())
            .chain(self.devices.hints.wakes())
            .chain(self.devices.acts.wakes())
            .chain(self.devices.lending.wakes())
            .min()
    }

    /// Whether what is typed now goes to the device `buffer` shows.
    pub(in crate::app) fn keys_go_to_device(&self, buffer: BufferId) -> bool {
        self.editor.device_with_keys() == Some(buffer)
            && self.dispatcher.device_has_keys(&self.editor)
            && self.terminals.focused
    }

    /// Whether a window shows `buffer`, and whether oso has the focus.
    fn device_seen(&self, buffer: BufferId) -> (bool, bool) {
        let seen = (self.editor.frame().windows().iter()).any(|(id, regions)| {
            regions.text.rows > 0
                && regions.text.columns > 0
                && (self.editor.window_by_id(*id)).is_some_and(|window| window.buffer() == buffer)
        });
        (seen, self.terminals.focused)
    }

    /// Hands the devices' thread, started at the first, `job`, and gives how to stop it; `None`
    /// once the echo area says why there is no thread.
    fn send_device(&mut self, job: Job) -> Option<std::sync::Arc<simctl::Handle>> {
        if self.devices.worker.is_none() {
            let waker = self.waker.clone();
            let started = Simctl::find()
                .map_err(|e| e.to_string())
                .and_then(|simctl| {
                    Worker::start(simctl, state_dir(), move |told| {
                        let _ = waker.send(UserEvent::Device(Done(told)));
                    })
                    .map_err(|e| format!("The devices' thread could not start: {e}"))
                });
            match started {
                Ok(worker) => self.devices.worker = Some(worker),
                Err(why) => {
                    self.editor.echo(why);
                    return None;
                }
            }
        }
        self.devices.worker.as_mut().map(|worker| worker.send(job))
    }

    /// The devices' thread told something.
    pub(super) fn device_told(&mut self, Done(told): Done) {
        let now = Instant::now();
        match told {
            // Many a second, and most change nothing the editor knows.
            Told::Live(udid, run, came) => {
                if !self.device_live(&udid, run, came, now) {
                    return;
                }
            }
            Told::Looked(udid, number, saw) => {
                if !self.device_looked(&udid, number, saw) {
                    return;
                }
            }
            Told::Answer(number, answer) => return self.device_look_answered(number, answer),
            Told::Listed(list) => self.devices_listed(list),
            Told::TurnedOn(udid) => match self.devices.of_udid(&udid) {
                Some(shown) => shown.turned_on = true,
                // Its buffer was killed meanwhile: it is asked about as any other.
                None => {
                    let name = (self.devices.known.iter())
                        .find(|device| device.udid == udid)
                        .map_or_else(|| "the device".into(), |device| device.name.clone());
                    self.devices.left.push(Left {
                        udid,
                        name,
                        asked: false,
                    });
                }
            },
            Told::Up(udid, up) => {
                let on = up == Ok(true);
                match self.devices.of_udid(&udid) {
                    // Its wait was stopped, and it was asked for again since.
                    Some(shown) if shown.again && up == Ok(false) => {
                        let buffer = shown.buffer;
                        self.boot_device(&udid, buffer);
                    }
                    shown => {
                        if let Some(shown) = shown {
                            shown.booted(up, now);
                        }
                        self.simulator_woke(udid.as_str(), on);
                    }
                }
            }
            Told::Still(udid, still) => {
                let time = self.editor.utc_offset().and_then(clock);
                if let Some(shown) = self.devices.of_udid(&udid) {
                    shown.took(still, time, now);
                }
            }
            Told::Saved(path, saved) => {
                let path = path.display();
                self.editor.echo(match saved {
                    Ok(()) => format!("Saved the picture to {path}"),
                    Err(why) => format!("The picture was not saved to {path}: {why}"),
                });
            }
            Told::Down(udid, down) => self.device_down(&udid, down),
            Told::Pasted(udid, copied) => self.device_pasted(&udid, copied),
            Told::Turned(udid, turned) => self.device_turned(&udid, turned, now),
        }
        self.sync_devices();
        self.request_redraw();
    }

    fn device_down(&mut self, udid: &Udid, down: Result<(), String>) {
        let name = self.devices.name_of(udid);
        match down {
            Ok(()) => {
                self.devices.left.retain(|left| left.udid != *udid);
                if let Some(shown) = self.devices.of_udid(udid) {
                    shown.is_off();
                }
                self.editor.echo(format!("{name} is off"));
            }
            Err(why) => self.editor.echo(format!("{name} was not shut down: {why}")),
        }
    }

    fn save_picture(&mut self, buffer: BufferId, path: String) {
        let Some(shown) = self.devices.of_buffer(buffer) else {
            return;
        };
        if !matches!(shown.state, State::On(_)) {
            let said = format!("{} shows no picture to save", shown.name);
            return self.editor.echo(said);
        }
        let udid = shown.udid.clone();
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return self.editor.echo("The picture needs a whole path");
        }
        self.send_device(Job::Save(udid, path));
    }

    /// `k`: asks about the device `buffer` shows, whoever turned it on.
    fn ask_to_shut_down(&mut self, buffer: BufferId) {
        let Some(shown) = self.devices.of_buffer(buffer) else {
            return;
        };
        if matches!(shown.state, State::Off | State::Gone) {
            let said = format!("{} is not on", shown.name);
            return self.editor.echo(said);
        }
        let udid = shown.udid.clone();
        self.ask_about_device(udid);
    }

    fn ask_about_device(&mut self, udid: Udid) {
        let question = format!("Shut down {}?", self.devices.name_of(&udid));
        // Not asked with too many prompts open: the exit asks.
        match self.editor.ask(question, SHUT_DOWN_COMMAND) {
            Ok(prompt) => self.devices.question = Some(Question { prompt, udid }),
            Err(e) => self.editor.echo(e.to_string()),
        }
        self.request_redraw();
    }

    fn shut_device_down(&mut self) {
        let Some(Question { udid, .. }) = self.devices.question.take() else {
            return self.editor.echo("Nothing asked to shut a device down");
        };
        let name = self.devices.name_of(&udid);
        if let Some(boot) = self
            .devices
            .of_udid(&udid)
            .and_then(|shown| shown.boot.as_ref())
        {
            boot.stop();
        }
        if self.send_device(Job::ShutDown(udid)).is_some() {
            self.editor.echo(format!("Shutting {name} down…"));
        }
    }

    /// An app oso runs was reloaded or restarted: each device's next still comes now.
    pub(in crate::app) fn devices_changed(&mut self) {
        let now = Instant::now();
        for shown in &mut self.devices.shown {
            if matches!(shown.state, State::On(_)) {
                shown.wanted(now);
            }
        }
    }

    /// An exit was taken back: what the person said of the devices at it no longer counts.
    pub(super) fn devices_stay(&mut self) {
        self.sync_devices();
        self.devices.shut_down_at_exit = false;
    }

    /// At oso's exit: ends what runs, and starts the shutdowns the person agreed to, waiting for
    /// none of them.
    pub(super) fn leave_devices(&mut self) {
        let asked = self.editor.take_device_requests();
        let mut devices = std::mem::take(&mut self.devices);
        devices.lift();
        devices.shut_down_at_exit |= asked.contains(&DeviceRequest::ShutDownAtExit);
        if devices.shut_down_at_exit
            && let Ok(simctl) = Simctl::find()
        {
            let shown = devices.shown.iter().filter(|shown| shown.turned_on);
            let on =
                (shown.map(|shown| &shown.udid)).chain(devices.left.iter().map(|left| &left.udid));
            for udid in on {
                if let Err(e) = simctl.shut_down_alone(udid) {
                    log::warn!("A device's shutdown did not start: {e}");
                }
            }
        }
        if let Some(worker) = devices.worker {
            worker.leave();
        }
    }
}

/// The directory the stills go under, never a test's: it must not touch the person's.
fn state_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    oso_platform::privacy::state_dir()
}

/// The time now as `HH:MM:SS`, `offset` seconds east of UTC.
fn clock(offset: i32) -> Option<String> {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let local = i64::try_from(since.as_secs()).ok()? + i64::from(offset);
    let day = local.rem_euclid(86_400);
    Some(format!(
        "{:02}:{:02}:{:02}",
        day / 3600,
        day % 3600 / 60,
        day % 60
    ))
}
