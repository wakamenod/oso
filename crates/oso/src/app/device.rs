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
use oso_platform::process::Carried;

use super::{App, UserEvent};
use emulator::{Emulators, sdk::Places};
use shown::{Shown, State};
use simctl::Simctl;
use which::{Device, DeviceId};
use worker::{Job, Told, Worker};

mod act;
mod asked;
mod asking;
mod away;
mod call;
mod carried;
mod choose;
mod emulator;
mod fit;
mod fold;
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
mod shutdown;
pub(in crate::app) mod simctl;
mod stills;
mod touch;
mod which;
mod words;
mod worker;

/// To `f` there: oso does not know what is on its screen (ADR 0380).
const NO_LETTERS: &str = "An Android emulator has no hint letters: click what you want to press";

/// What the devices' thread told, for the event loop to hand back.
#[derive(Debug)]
pub struct Done(Told);

/// The devices' state on the UI thread.
#[derive(Default)]
pub(in crate::app) struct Devices {
    worker: Option<Worker>,
    /// Those a buffer shows.
    shown: Vec<Shown>,
    /// The lists as they came last.
    known: Vec<Device>,
    /// What was wrong with one of them, as last said.
    said: Option<String>,
    /// The prompt that chooses one.
    choosing: Option<PromptId>,
    /// The one last opened, and the ID that comes first in it.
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
    asking: asking::Asking,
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
    id: DeviceId,
    name: String,
    process: Option<Carried>,
    /// The person was asked about it.
    asked: bool,
}

/// The question whether to shut a device down.
struct Question {
    prompt: PromptId,
    id: DeviceId,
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

    fn of_id(&mut self, id: &DeviceId) -> Option<&mut Shown> {
        self.shown.iter_mut().find(|shown| shown.id == *id)
    }

    /// The process of the emulator `id`, if an oso started it.
    fn process_of(&self, id: &DeviceId) -> Option<Carried> {
        let shown = self.shown.iter().find(|shown| shown.id == *id);
        shown.and_then(|shown| shown.process).or_else(|| {
            let left = self.left.iter().find(|left| left.id == *id);
            left.and_then(|left| left.process)
        })
    }

    fn name_of(&self, id: &DeviceId) -> String {
        let shown = (self.shown.iter()).map(|shown| (&shown.id, &shown.name));
        (shown.chain(self.left.iter().map(|left| (&left.id, &left.name))))
            .find(|(of, _)| *of == id)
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
            if self.asks_letters_of_an_emulator(&request) {
                self.editor.take_device_keys_back();
                (self.editor).echo(NO_LETTERS);
                continue;
            }
            match request {
                DeviceRequest::Open => self.open_device_prompt(),
                DeviceRequest::Choose(row) => self.choose_device(&row),
                DeviceRequest::Refresh(buffer) => {
                    if let Some(shown) = self.devices.of_buffer(buffer) {
                        shown.wanted_again(Instant::now());
                        self.request_redraw();
                    }
                }
                DeviceRequest::Home(buffer) => self.press_device(buffer, Button::Home),
                DeviceRequest::Lock(buffer) => self.press_device(buffer, Button::Lock),
                DeviceRequest::Back(buffer) => self.press_device(buffer, Button::Back),
                DeviceRequest::Recents(buffer) => self.press_device(buffer, Button::Recents),
                DeviceRequest::Rotate(buffer) => self.turn_device(buffer),
                DeviceRequest::Fold { buffer, half } => self.fold_device(buffer, half),
                DeviceRequest::HandOver(buffer) => self.hand_keys_over(buffer),
                DeviceRequest::Hints(buffer) => self.start_device_hints(buffer),
                DeviceRequest::Lend(buffer) => self.lend_device(buffer),
                DeviceRequest::EndLoan(buffer) => self.stop_lending_device(buffer),
                DeviceRequest::LendTo(row) => self.device_borrower_chosen(&row),
                DeviceRequest::ConfirmLend(lent) => self.device_lend_confirmed(lent),
                DeviceRequest::AnswerAsk(answer) => self.device_ask_answered(answer),
                DeviceRequest::AskAbout(row) => self.device_ask_about(&row),
                DeviceRequest::Key { buffer, key } => self.typed_at_device(buffer, key.0),
                DeviceRequest::Paste { buffer, paste } => self.paste_to_device(buffer, paste),
                DeviceRequest::SavePicture { buffer, path } => self.save_picture(buffer, path),
                DeviceRequest::ShutDown(buffer) => self.ask_to_shut_down(buffer),
                DeviceRequest::ConfirmShutDown => self.shut_device_down(),
                DeviceRequest::ShutDownAtExit => self.devices.shut_down_at_exit = true,
                DeviceRequest::StopWaiting => {
                    // Only those the person sees (the author, 2026-12-31).
                    let seen: Vec<BufferId> = (self.devices.shown.iter())
                        .map(|shown| shown.buffer)
                        .filter(|&buffer| self.device_seen(buffer).0)
                        .collect();
                    self.devices.asking.stopped(&seen);
                    for shown in &mut self.devices.shown {
                        if seen.contains(&shown.buffer) {
                            shown.again = false;
                            if let Some(boot) = &shown.boot {
                                boot.stop();
                            }
                        }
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
        self.settle_device_ask();
        let waits = (self.devices.shown.iter())
            .any(|shown| shown.boot.is_some() && self.device_seen(shown.buffer).0);
        (self.editor).set_device_waits(waits || self.waits_for_simulator());
    }

    /// Whether `request` asks for hint letters on an Android emulator, which has none.
    fn asks_letters_of_an_emulator(&mut self, request: &DeviceRequest) -> bool {
        let DeviceRequest::Hints(buffer) = request else {
            return false;
        };
        (self.devices.of_buffer(*buffer)).is_some_and(|shown| shown.id.is_emulator())
    }

    /// The buffers killed since: a device oso turned on is asked about.
    fn note_killed_devices(&mut self) {
        let (editor, devices) = (&self.editor, &mut self.devices);
        let killed: Vec<Shown> = (devices.shown)
            .extract_if(.., |shown| editor.buffer(shown.buffer).is_none())
            .collect();
        let gone: Vec<DeviceId> = killed.iter().map(|shown| shown.id.clone()).collect();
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
                    id: shown.id,
                    name: shown.name,
                    process: shown.process,
                    asked: shown.state == State::GoingOff,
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
            let id = left.id.clone();
            self.ask_about_device(id);
        }
        for id in &gone {
            self.simulator_goes(id.text(), id.is_emulator());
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
            // One that is off says nothing, and comes up open.
            let folded = match shown.state {
                State::On(_) => shown.fold.said(),
                _ => None,
            };
            let refolded = self.editor.set_device_folded(shown.buffer, folded);
            changed |= new_text || new_note || refolded;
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
                let id = self.devices.shown[at].id.clone();
                self.devices.shown[at].takes();
                self.send_device(Job::Still(id));
            }
            let shown = &self.devices.shown[at];
            let refits = [shown.picture.refit, shown.fits_at()].into_iter().flatten();
            if refits.min().is_some_and(|refit| refit <= now) {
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
                let fit = shown.fits_at().filter(|_| seen.0);
                [shown.wakes(now, seen), refit, fit]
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
                    let emulators = Emulators::new(live::helper(), Places::new());
                    Worker::start((simctl, emulators), state_dir(), move |told| {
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
            Told::Live(id, run, came) => {
                if !self.device_live(&id, run, came, now) {
                    return;
                }
            }
            Told::Looked(id, number, saw) => {
                if !self.device_looked(&id, number, saw) {
                    return;
                }
            }
            Told::Answer(number, answer) => return self.device_look_answered(number, answer),
            Told::Listed {
                whose,
                simulators,
                emulators,
            } => self.lists_came(whose, simulators, emulators),
            Told::TurnedOn(id, process) => match self.devices.of_id(&id) {
                Some(shown) => (shown.turned_on, shown.process) = (true, process),
                // Its buffer was killed meanwhile: it is asked about as any other.
                None => {
                    let name = (self.devices.known.iter())
                        .find(|device| device.id == id)
                        .map_or_else(|| "the device".into(), |device| device.name.clone());
                    self.devices.left.push(Left {
                        id,
                        name,
                        process,
                        asked: false,
                    });
                }
            },
            Told::Up(id, up) => {
                let on = up == Ok(true);
                match self.devices.of_id(&id) {
                    // Its wait was stopped, and it was asked for again since.
                    Some(shown) if shown.again && up == Ok(false) => {
                        let buffer = shown.buffer;
                        self.boot_device(&id, buffer);
                    }
                    shown => {
                        let lost = id.is_emulator() && up.is_err();
                        if let Some(shown) = shown {
                            shown.booted(up, now);
                        }
                        if lost {
                            self.devices.left.retain(|left| left.id != id);
                        }
                        self.simulator_woke(id.text(), id.is_emulator(), on);
                    }
                }
            }
            Told::Still(id, still) => {
                let time = self.editor.utc_offset().and_then(clock);
                if let Some(shown) = self.devices.of_id(&id) {
                    shown.took(still, time, now);
                }
            }
            Told::Runs(id, runs) => {
                if let Some(shown) = self.devices.of_id(&id) {
                    shown.runs(runs);
                }
            }
            Told::Saved(path, saved) => {
                let path = path.display();
                self.editor.echo(match saved {
                    Ok(()) => format!("Saved the picture to {path}"),
                    Err(why) => format!("The picture was not saved to {path}: {why}"),
                });
            }
            Told::Down(id, down) => self.device_down(&id, down),
            Told::Pasted(id, copied) => self.device_pasted(&id, copied),
            Told::Turned(id, turned) => self.device_turned(&id, turned, now),
            Told::Folded(id, folded) => self.device_folded(&id, folded, now),
        }
        self.sync_devices();
        self.request_redraw();
    }

    fn save_picture(&mut self, buffer: BufferId, path: String) {
        let Some(shown) = self.devices.of_buffer(buffer) else {
            return;
        };
        if !matches!(shown.state, State::On(_)) {
            let said = format!("{} shows no picture to save", shown.name);
            return self.editor.echo(said);
        }
        let id = shown.id.clone();
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return self.editor.echo("The picture needs a whole path");
        }
        self.send_device(Job::Save(id, path));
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
