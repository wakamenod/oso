//! Shutting devices down (ADR 0357, step 1; ADR 0380, step 3): the question, what came of it, and the exit
//! of oso.
//!
//! Must not depend on: processes or the file system, but for the exit, which starts what it leaves behind.
//!
//! - A device is shut down only after a question. An emulator goes through a state of its own, as it can
//!   take half a minute, or stay on.

use super::emulator::{Emulators, sdk::Places, still_runs};
use super::shown::{Shown, State};
use super::simctl::Simctl;
use super::which::DeviceId;
use super::worker::Job;
use super::{Question, live};
use crate::app::App;
use crate::commands::device::SHUT_DOWN_COMMAND;
use oso_core::buffer::BufferId;
use oso_core::editor::DeviceRequest;

impl Shown {
    /// Whether the emulator that oso started for it ended, before it could be shown or after. Another program's may
    /// run.
    pub(super) fn has_ended(&self) -> bool {
        matches!(self.state, State::Failed(_))
            && self.process.is_some()
            && !still_runs(self.process)
    }
}

impl App {
    pub(super) fn device_down(&mut self, id: &DeviceId, down: Result<(), String>) {
        let name = self.devices.name_of(id);
        match down {
            Ok(()) => {
                self.devices.left.retain(|left| left.id != *id);
                if let Some(shown) = self.devices.of_id(id) {
                    shown.is_off();
                }
                self.editor.echo(format!("{name} is off"));
            }
            Err(why) => {
                self.editor.echo(format!("{name} was not shut down: {why}"));
                if let Some(shown) = self.devices.of_id(id).filter(|_| id.is_emulator()) {
                    shown.stays_on(why);
                }
            }
        }
    }

    /// `k`: asks about the device `buffer` shows, whoever turned it on.
    pub(super) fn ask_to_shut_down(&mut self, buffer: BufferId) {
        let Some(shown) = self.devices.of_buffer(buffer) else {
            return;
        };
        if matches!(shown.state, State::Off | State::Gone) {
            let said = format!("{} is not on", shown.name);
            return self.editor.echo(said);
        }
        if shown.state == State::GoingOff {
            let said = format!("{} is shutting down", shown.name);
            return self.editor.echo(said);
        }
        if shown.has_ended() {
            return (self.editor)
                .echo("Nothing to shut down: the emulator that oso started has ended");
        }
        let id = shown.id.clone();
        self.ask_about_device(id);
    }

    pub(super) fn ask_about_device(&mut self, id: DeviceId) {
        let name = self.devices.name_of(&id);
        // An emulator that somebody else started may be in use there (ADR 0380). One that oso started and could
        // not reach is still oso's.
        let theirs = (self.devices.of_id(&id))
            .is_some_and(|shown| !shown.turned_on && !still_runs(shown.process));
        let question = if theirs && id.is_emulator() {
            format!("Shut down {name}, which oso did not start?")
        } else {
            format!("Shut down {name}?")
        };
        // Not asked with too many prompts open: the exit asks.
        match self.editor.ask(question, SHUT_DOWN_COMMAND) {
            Ok(prompt) => self.devices.question = Some(Question { prompt, id }),
            Err(e) => self.editor.echo(e.to_string()),
        }
        self.request_redraw();
    }

    pub(super) fn shut_device_down(&mut self) {
        let Some(Question { id, .. }) = self.devices.question.take() else {
            return self.editor.echo("Nothing asked to shut a device down");
        };
        let name = self.devices.name_of(&id);
        if let Some(boot) = self
            .devices
            .of_id(&id)
            .and_then(|shown| shown.boot.as_ref())
        {
            boot.stop();
        }
        let process = self.devices.process_of(&id);
        if self
            .send_device(Job::ShutDown(id.clone(), process))
            .is_some()
        {
            if let Some(shown) = self.devices.of_id(&id).filter(|_| id.is_emulator()) {
                shown.goes_off();
            }
            self.editor.echo(format!("Shutting {name} down…"));
        }
    }

    /// An exit was taken back: what the person said of the devices at it no longer counts.
    pub(in crate::app) fn devices_stay(&mut self) {
        self.sync_devices();
        self.devices.shut_down_at_exit = false;
    }

    /// At oso's exit: ends what runs, and starts the shutdowns the person agreed to, waiting for
    /// none of them.
    pub(in crate::app) fn leave_devices(&mut self) {
        let asked = self.editor.take_device_requests();
        let mut devices = std::mem::take(&mut self.devices);
        devices.lift();
        devices.shut_down_at_exit |= asked.contains(&DeviceRequest::ShutDownAtExit);
        if devices.shut_down_at_exit {
            let simctl = Simctl::find();
            let emulators = Emulators::new(live::helper(), Places::new()).calls;
            let shown = devices.shown.iter().filter(|shown| shown.turned_on);
            let on = (shown.map(|shown| &shown.id)).chain(devices.left.iter().map(|left| &left.id));
            for id in on {
                let begun = match (id, &simctl) {
                    (DeviceId::Simulator(udid), Ok(simctl)) => simctl.shut_down_alone(udid),
                    (DeviceId::Simulator(_), Err(_)) => continue,
                    (DeviceId::Emulator(avd), _) => emulators.shut_down_alone(avd),
                };
                if let Err(e) = begun {
                    log::warn!("A device's shutdown did not start: {e:?}");
                }
            }
        }
        if let Some(worker) = devices.worker {
            worker.leave();
        }
    }
}
