//! Choosing the device a package runs on, on the UI thread (ADR 0343, Devices and emulators): the
//! prompt, its rows as `flutter daemon` tells of them, the choice kept, and an emulator started.
//!
//! Must not depend on: processes or the file system; the daemon's thread looks, and `kept`'s
//! writes.
//!
//! - The prompt opens at once with the rows last known, and its label says the device kept once
//!   the package is known. What is chosen before then waits for it.
//! - What Flutter's tool wrote, a device's name among it, goes to the echo area and the prompt,
//!   never to `*Messages*` or the log.

use std::path::PathBuf;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::FlutterRequest;
use oso_core::minibuffer::PromptId;

use super::super::App;
use super::daemon::{Daemon, Job, Place, Project, Times, Told};
use super::kept::Chosen;
use super::near::Near;
use super::run::Reload;
use super::simulators::{Simulator, Simulators, Waking, rows};
use super::wire::{Device, Emulator};
use crate::app::UserEvent;
use crate::commands::flutter::{DEVICE_COMMAND, DEVICES_LIST};
use crate::git::TrustedRoot;

const LOOKING: &str = "Looking for devices…";

/// The devices' state on the UI thread.
#[derive(Default)]
pub(super) struct Devices {
    daemon: Option<Daemon>,
    /// The number of the last job sent.
    jobs: u64,
    /// The roots the daemon was asked for: one no longer trusted ends it.
    served: Vec<TrustedRoot>,
    /// What was told last, by this daemon or one before.
    devices: Vec<Device>,
    emulators: Vec<Emulator>,
    /// Both were told, by this daemon.
    whole: bool,
    pub(super) simulators: Simulators,
    choosing: Option<Choosing>,
    pub(super) launching: Option<Launching>,
    /// The job that finds the package to forget.
    forgetting: Option<u64>,
}

impl Devices {
    /// An emulator on its way up is not waited for any more.
    pub(super) fn stop_launching(&mut self) {
        self.launching = None;
    }
}

/// A device being chosen.
struct Choosing {
    number: u64,
    prompt: PromptId,
    trust: TrustedRoot,
    place: Option<Place>,
    /// What was chosen, while the package is not known yet.
    picked: Option<Pick>,
    /// `flutter-run` asked: the buffer whose package's app runs once the device is chosen.
    run: Option<BufferId>,
}

/// An emulator on its way up, or a simulator that Flutter is to list, and the package it is for.
pub(super) struct Launching {
    pub(super) number: u64,
    pub(super) place: Place,
    /// Its project's root.
    pub(super) root: PathBuf,
    /// As a choice's.
    pub(super) run: Option<BufferId>,
    /// It becomes the package's device.
    pub(super) keep: bool,
    pub(super) simulator: Option<Simulator>,
}

/// What a row stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pick {
    Device(Chosen),
    /// One that Flutter does not list: it is off, or on since a moment ago.
    Simulator(Simulator),
    Emulator {
        id: String,
        name: String,
    },
}

/// A row of the prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    /// What it reads, which is the prompt's answer: no two read the same.
    pub(super) text: String,
    pub(super) note: String,
    /// A simulator's, which tells two of one name apart.
    pub(super) system: Option<String>,
    pub(super) pick: Pick,
}

impl App {
    /// After an event: carries out what commands asked of Flutter, forgets a prompt closed
    /// without an answer, and ends the daemon if a project it served is no longer trusted.
    pub(in crate::app) fn sync_flutter(&mut self) {
        for request in self.editor.take_flutter_requests() {
            // Its first command reads what is kept (ADR 0343).
            self.read_flutter_projects();
            match request {
                FlutterRequest::SelectDevice { buffer } => self.select_device(buffer, false),
                FlutterRequest::UseDevice { answer } => self.use_device(&answer),
                FlutterRequest::Forget { buffer } => self.forget_flutter(buffer),
                FlutterRequest::Run { buffer, ask } => self.run_flutter(buffer, ask),
                FlutterRequest::RunWith { line, secret } => self.run_flutter_with(&line, secret),
                FlutterRequest::Quit { buffer } => self.quit_flutter_app(buffer),
                FlutterRequest::ShowLog { buffer } => self.show_flutter_log(buffer),
                FlutterRequest::Reload { buffer, full } => {
                    let what = if full {
                        Reload::Restart
                    } else {
                        Reload::ByHand
                    };
                    self.reload_flutter_app(buffer, what);
                }
                FlutterRequest::Visit {
                    log,
                    place,
                    line,
                    column,
                } => self.visit_flutter_place(log, place, (line, column)),
                FlutterRequest::PubGet { buffer, stop } => self.flutter_pub_get(buffer, stop),
                FlutterRequest::ForgetAll => {
                    self.forget_every_package();
                    self.editor
                        .message("Forgot the device and arguments of every Flutter package");
                }
            }
        }
        let prompts = self.editor.prompts();
        let open = |id: PromptId| prompts.iter().any(|prompt| prompt.id() == id);
        (self.flutter.devices.choosing)
            .take_if(|choosing| choosing.picked.is_none() && !open(choosing.prompt));
        self.stop_untrusted_daemon();
        self.sync_apps();
        self.sync_gets();
        self.look_for_flutter_package();
    }

    fn stop_untrusted_daemon(&mut self) {
        let editor = &self.editor;
        let devices = &mut self.flutter.devices;
        if devices
            .served
            .iter()
            .all(|root| root.project_trusted(editor))
        {
            return;
        }
        for root in devices.served.drain(..) {
            // The others' next question starts another.
            root.revoke();
        }
        devices.choosing = None;
        devices.launching = None;
        devices.simulators.sleep();
        self.flutter.runs.starting_ends();
        if let Some(daemon) = &self.flutter.devices.daemon {
            daemon.send(Job::Stop);
        }
    }

    /// Ends at oso's exit the apps that run, waiting at most 300 ms, and each `pub get` and the
    /// daemon, waiting for nothing.
    pub(in crate::app) fn leave_flutter(&mut self) {
        self.leave_gets();
        self.leave_runs();
        if let Some(daemon) = self.flutter.devices.daemon.take() {
            daemon.leave();
        }
    }

    /// Hands the thread, started at the first, the job that `make` makes of its number, which it
    /// gives.
    pub(super) fn send_flutter(&mut self, make: impl FnOnce(u64) -> Job) -> Option<u64> {
        if self.flutter.devices.daemon.is_none() {
            let waker = self.waker.clone();
            let started = Daemon::start(Times::default(), move |told| {
                let _ = waker.send(UserEvent::Flutter(super::Done::Told(told)));
            });
            match started {
                Ok(daemon) => self.flutter.devices.daemon = Some(daemon),
                Err(e) => {
                    self.editor
                        .error(format!("Flutter's thread could not start: {e}"));
                    return None;
                }
            }
        }
        let devices = &mut self.flutter.devices;
        devices.jobs += 1;
        let number = devices.jobs;
        (devices.daemon.as_ref()?).send(make(number));
        Some(number)
    }

    /// The project of `buffer`, if it is trusted; else the echo area says why Flutter's tool is
    /// not started.
    pub(super) fn flutter_project(&mut self, buffer: BufferId) -> Option<TrustedRoot> {
        let project = self.editor.buffer(buffer).and_then(|shown| shown.project());
        let Some(project) = project else {
            self.editor.message("Not in a project");
            return None;
        };
        let trust = TrustedRoot::of(&self.editor, project);
        if trust.is_none() {
            (self.editor)
                .message("The project is not trusted: flutter is not started (M-x trust-project)");
        }
        trust
    }

    /// What Flutter's tool is started from for `buffer`'s package, in the project of `trust`.
    pub(super) fn flutter_program(&self, buffer: BufferId, trust: &TrustedRoot) -> Project {
        let settings = self.configuration.flutter();
        Project {
            trust: trust.clone(),
            near: Near::of(&self.editor, buffer),
            sdk: settings.sdk.clone(),
            env: settings.env.clone(),
        }
    }

    /// Asks the daemon for the package of `buffer` and the devices; the job's number.
    pub(super) fn ask_for_devices(&mut self, buffer: BufferId, trust: &TrustedRoot) -> Option<u64> {
        let project = Box::new(self.flutter_program(buffer, trust));
        let number = self.send_flutter(|number| Job::Ask { number, project })?;
        let served = &mut self.flutter.devices.served;
        served.retain(|root| root.path() != trust.path());
        served.push(trust.clone());
        self.flutter.devices.simulators.ask_again();
        Some(number)
    }

    /// Opens the prompt for the package of `buffer`, and asks for its rows; with `run`, its app
    /// runs on what is chosen.
    pub(super) fn select_device(&mut self, buffer: BufferId, run: bool) {
        let Some(trust) = self.flutter_project(buffer) else {
            return;
        };
        let rows = self.device_candidates();
        let known = !rows.is_empty();
        self.editor.set_listed(DEVICES_LIST, rows);
        let Some(prompt) = self.open_host_prompt(DEVICE_COMMAND) else {
            return;
        };
        if !known {
            self.editor.await_rows(prompt);
        }
        self.editor.prompt_says(LOOKING);
        let Some(number) = self.ask_for_devices(buffer, &trust) else {
            return;
        };
        self.flutter.devices.choosing = Some(Choosing {
            number,
            prompt,
            trust,
            place: None,
            picked: None,
            run: run.then_some(buffer),
        });
    }

    fn device_rows(&self) -> Vec<Row> {
        rows(
            &self.flutter.devices.devices,
            &self.flutter.devices.emulators,
            &self.flutter.devices.simulators,
        )
    }

    fn device_candidates(&self) -> Arc<[Candidate]> {
        (self.device_rows().iter())
            .map(|row| Candidate::new(row.text.as_str(), "", row.note.as_str()))
            .collect()
    }

    /// Takes the row that reads `answer`.
    fn use_device(&mut self, answer: &str) {
        let row = self
            .device_rows()
            .into_iter()
            .find(|row| row.text == answer);
        let Some(mut choosing) = self.flutter.devices.choosing.take() else {
            return self.editor.message("Choose with M-x flutter-select-device");
        };
        let Some(Row { pick, .. }) = row else {
            return self.editor.message("That device is gone: choose again");
        };
        match choosing.place.take() {
            Some(place) => self.take_pick(pick, place, &choosing.trust, choosing.run),
            None => {
                choosing.picked = Some(pick);
                self.flutter.devices.choosing = Some(choosing);
            }
        }
    }

    fn take_pick(&mut self, pick: Pick, place: Place, trust: &TrustedRoot, run: Option<BufferId>) {
        match pick {
            Pick::Device(device) => self.take_device(&place, device, run),
            Pick::Simulator(simulator) => self.wake_simulator(Waking {
                simulator,
                place,
                trust: trust.clone(),
                run,
                keep: true,
            }),
            Pick::Emulator { id, name } => {
                self.flutter.devices.simulators.sleep();
                let root = trust.path().to_owned();
                let trust = trust.clone();
                let number = self.send_flutter(|number| Job::Launch {
                    number,
                    trust,
                    emulator: id,
                });
                if let Some(number) = number {
                    self.flutter.devices.launching = Some(Launching {
                        number,
                        place,
                        root,
                        run,
                        keep: true,
                        simulator: None,
                    });
                    self.editor.echo(format!("Starting {name}…"));
                }
            }
        }
    }

    /// Keeps `device` for the package at `place`, and says so, or runs the app of `run`'s package
    /// on it.
    fn take_device(&mut self, place: &Place, device: Chosen, run: Option<BufferId>) {
        // The device chosen last is the one: an emulator still on its way is not taken after it.
        self.flutter.devices.launching = None;
        self.flutter.devices.simulators.sleep();
        let name = device.name.clone();
        let said = if self.keep_device(&place.package, device) {
            if let Some(buffer) = run {
                return self.run_flutter(buffer, false);
            }
            format!("{} runs on {name}", place.name)
        } else {
            format!("{name} cannot be kept for {}", place.name)
        };
        self.editor.echo(said);
    }

    fn forget_flutter(&mut self, buffer: BufferId) {
        let root = (self.editor.buffer(buffer))
            .and_then(|shown| shown.project())
            .and_then(|id| self.editor.project(id))
            .map(|project| project.root().to_path_buf());
        let Some(root) = root else {
            return self.editor.message("Not in a project");
        };
        let near = Near::of(&self.editor, buffer);
        self.flutter.devices.forgetting =
            self.send_flutter(|number| Job::Place { number, root, near });
    }

    /// The daemon's thread told something.
    pub(super) fn flutter_told(&mut self, told: Told) {
        match told {
            Told::Placed { number, place } => {
                self.run_placed(number, &place);
                self.pub_get_placed(number, &place);
                #[cfg(target_os = "macos")]
                self.kept_simulator_placed(number, place.as_ref());
                self.package_placed(number, place);
            }
            Told::Listed {
                devices,
                emulators,
                whole,
            } => {
                self.look_for_simulators(emulators.as_ref());
                let coming = self.flutter.devices.simulators.coming();
                self.run_devices(devices.as_ref(), whole && !coming);
                let known = &mut self.flutter.devices;
                known.whole = whole;
                known.devices = devices.unwrap_or(std::mem::take(&mut known.devices));
                known.emulators = emulators.unwrap_or(std::mem::take(&mut known.emulators));
                self.fill_device_prompt(whole && !coming);
            }
            Told::Up { number, device } => {
                let launching = &mut self.flutter.devices.launching;
                if let Some(launched) = launching.take_if(|wait| wait.number == number) {
                    // An emulator's own ID, and not the serial it has for now.
                    let (id, name) = (launched.simulator)
                        .map_or((device.id, device.name), |its| (its.id, its.name));
                    let device = Chosen { id, name };
                    match launched.run {
                        // Its device is kept or named already.
                        Some(buffer) if !launched.keep => self.run_flutter(buffer, false),
                        run => self.take_device(&launched.place, device, run),
                    }
                }
            }
            Told::Failed { number, why } => {
                let launching = &mut self.flutter.devices.launching;
                let launched = launching.take_if(|wait| wait.number == number).is_some();
                let running = self.run_not_placed(number);
                if running || launched || self.choosing_is(number) {
                    self.device_prompt_fails(why);
                }
            }
            Told::Said(said) => self.editor.echo(said),
        }
        self.request_redraw();
    }

    /// The simulators came, the last of what a choice or a run waits for.
    #[cfg(target_os = "macos")]
    pub(super) fn devices_known(&mut self) {
        let whole = self.flutter.devices.whole;
        self.run_devices(None, whole);
        self.fill_device_prompt(whole);
    }

    fn choosing_is(&self, number: u64) -> bool {
        (self.flutter.devices.choosing.as_ref()).is_some_and(|choosing| choosing.number == number)
    }

    /// Says why no more rows come, in the prompt if it is the innermost, else in the echo area.
    fn device_prompt_fails(&mut self, why: String) {
        let prompt = (self.flutter.devices.choosing.as_ref()).map(|choosing| choosing.prompt);
        let innermost = self.editor.prompt().map(oso_core::minibuffer::Prompt::id);
        match prompt {
            Some(prompt) if innermost == Some(prompt) => {
                // `RET` waits no more: with no row, it says that nothing matches.
                self.editor
                    .give_rows(prompt, self.device_candidates(), false);
                self.editor.prompt_says(why);
            }
            _ => self.editor.echo(why),
        }
    }

    /// The package of the job `number` is found, or not.
    fn package_placed(&mut self, number: u64, place: Result<Place, String>) {
        let devices = &mut self.flutter.devices;
        if devices.forgetting.take_if(|job| *job == number).is_some() {
            return match place {
                Ok(place) => {
                    self.forget_package(&place.package);
                    let name = place.name;
                    self.editor
                        .echo(format!("Forgot the device and arguments of {name}"));
                }
                Err(why) => self.editor.message(why),
            };
        }
        let Some(choosing) = devices.choosing.as_mut().filter(|c| c.number == number) else {
            return;
        };
        match place {
            Err(why) => {
                let picked = choosing.picked.is_some();
                self.device_prompt_fails(why);
                if picked {
                    self.flutter.devices.choosing = None;
                }
            }
            Ok(place) => match choosing.picked.take() {
                Some(pick) => {
                    let (trust, run) = (choosing.trust.clone(), choosing.run);
                    devices.choosing = None;
                    self.take_pick(pick, place, &trust, run);
                }
                None => {
                    choosing.place = Some(place);
                    self.say_kept_device();
                }
            },
        }
    }

    /// Says in the prompt's label which device is kept for its package, once both are known.
    pub(super) fn say_kept_device(&mut self) {
        let Some(choosing) = &self.flutter.devices.choosing else {
            return;
        };
        let kept = (choosing.place.as_ref()).and_then(|place| self.kept_device(&place.package));
        if let Some(name) = kept.map(|kept| kept.name.clone()) {
            let prompt = choosing.prompt;
            self.editor
                .set_prompt_label(prompt, &format!("Device (now {name}): "));
        }
    }

    /// Gives the prompt, if it is open, the rows there are now; `whole` once no more are on their
    /// way.
    fn fill_device_prompt(&mut self, whole: bool) {
        let rows = self.device_candidates();
        self.editor.set_listed(DEVICES_LIST, Arc::clone(&rows));
        let Some(choosing) = &self.flutter.devices.choosing else {
            return;
        };
        let prompt = choosing.prompt;
        let none = rows.is_empty();
        if none && !whole {
            return;
        }
        self.editor.give_rows(prompt, rows, false);
        if self.editor.prompt().map(oso_core::minibuffer::Prompt::id) != Some(prompt) {
            return;
        }
        if !whole {
            self.editor.prompt_says(LOOKING);
        } else if none {
            self.editor.prompt_says("No device or emulator was found");
        }
    }
}

#[cfg(test)]
mod tests;
