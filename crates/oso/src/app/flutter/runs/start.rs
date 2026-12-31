//! What comes before a run (ADR 0343, `flutter run`): the package, the arguments the person is
//! asked for, and the device, each waited for.
//!
//! Must not depend on: processes or the file system; the daemon's thread finds the package and
//! the devices, and `run`'s starts the tool.
//!
//! - A start waits for the package, what is kept for it, and the devices, which `flutter daemon`
//!   tells. It goes on once the device wanted is there. The choice opens only when every device
//!   is told and that one is not among them, or none is wanted and there is not just one; and
//!   only while the person is where they asked, with nothing else under way.
//! - With `C-u`, the arguments are read once the package and what is kept are known, in a prompt
//!   that opens holding those kept, by the same rule. A start whose prompt closes is given up.
//! - A run whose arguments may hold a secret writes in a log that agents never read.

use oso_core::buffer::BufferId;
use oso_core::editor::FlutterState;
use oso_core::minibuffer::PromptId;

use super::super::arguments;
use super::super::daemon::Place;
use super::super::kept::{Arguments, Chosen, Given};
use super::super::places::Base;
use super::super::run::{self, Start, Times, What};
use super::super::simulators::{self, Simulator, Waking};
use super::super::wire::Device;
use super::{MAX_RUNS, OnSave, Run, RunEvent};
use crate::app::{App, UserEvent};
use crate::commands::flutter::ARGUMENTS_COMMAND;
use crate::git::TrustedRoot;

/// A run asked for whose device is not settled yet.
pub(super) struct Starting {
    /// The daemon's job that finds the package and the devices.
    job: u64,
    buffer: BufferId,
    pub(super) trust: TrustedRoot,
    ask: Ask,
    place: Option<Place>,
    /// The devices told since, and whether that is all.
    devices: Vec<Device>,
    whole: bool,
}

/// Whether a start reads its arguments first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// It takes those kept.
    No,
    /// Once the package is known.
    Wanted,
    /// In this prompt.
    Open(PromptId),
}

impl Starting {
    /// The prompt that reads its arguments, if it is open.
    pub(super) fn prompt(&self) -> Option<PromptId> {
        match self.ask {
            Ask::Open(prompt) => Some(prompt),
            Ask::No | Ask::Wanted => None,
        }
    }
}

/// The device a package's app is to run on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::flutter) enum Wanted<'a> {
    /// The one kept for the package, by its id.
    Kept(&'a Chosen),
    /// `[flutter] device`, an id or a name.
    Named(&'a str),
    /// The simulator or emulator that is on in the device pane.
    Pane(&'a Simulator),
    /// The only one there is.
    Only,
}

/// What is to be done about the device.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Settled {
    Run(Chosen),
    /// It is a simulator that Flutter does not list: it is off, or on since a moment ago.
    Wake(Simulator),
    /// It may still be told of.
    Wait,
    Choose,
}

/// Settles the device `wanted` among `devices` and `simulators`, `whole` if no more are on their
/// way.
pub(super) fn settle(
    wanted: Wanted<'_>,
    devices: &[Device],
    simulators: &[Simulator],
    whole: bool,
) -> Settled {
    let found = match wanted {
        Wanted::Kept(kept) => devices.iter().find(|device| device.id == kept.id),
        Wanted::Pane(pane) => devices.iter().find(|device| pane.is(device)),
        Wanted::Named(named) => (devices.iter().find(|device| device.id == named))
            .or_else(|| devices.iter().find(|device| device.name == named)),
        // Another may still come.
        Wanted::Only => devices.first().filter(|_| whole && devices.len() == 1),
    };
    // An emulator that is on has another id for Flutter than the one that is kept or named.
    let meant = simulators::meant(wanted, simulators);
    let found = found.or_else(|| {
        let meant = meant.filter(|of| of.android)?;
        devices.iter().find(|device| meant.is(device))
    });
    match found {
        Some(device) => Settled::Run(Chosen {
            id: device.id.clone(),
            name: (simulators.iter().find(|of| of.is(device)))
                .map_or(&device.name, |of| &of.name)
                .clone(),
        }),
        None if whole => meant.map_or(Settled::Choose, |simulator| {
            Settled::Wake(simulator.clone())
        }),
        None => Settled::Wait,
    }
}

impl App {
    /// `flutter-run`: runs the app of the package that `buffer` is in, with `ask` once its
    /// arguments are read.
    pub(in crate::app::flutter) fn run_flutter(&mut self, buffer: BufferId, ask: bool) {
        let Some(trust) = self.flutter_project(buffer) else {
            return;
        };
        let runs = &self.flutter.runs.runs;
        if let Some(run) = runs.iter().find(|run| run.trust.path() == trust.path()) {
            let (package, device) = (&run.package, &run.device);
            let said = if run.stopping {
                format!("{package} is still stopping")
            } else if run.started {
                format!(
                    "{package} runs on {device} already: M-x flutter-hot-reload or flutter-quit"
                )
            } else {
                format!("{package} is on its way to {device} already: M-x flutter-quit ends it")
            };
            return self.editor.echo(said);
        }
        if runs.len() >= MAX_RUNS {
            return (self.editor).echo(format!("{MAX_RUNS} Flutter apps run already"));
        }
        let Some(job) = self.ask_for_devices(buffer, &trust) else {
            return;
        };
        // Of its own: the daemon's end takes back the trust it was given, for every project.
        let Some(trust) = self.flutter_project(buffer) else {
            return;
        };
        self.flutter.runs.starting = Some(Starting {
            job,
            buffer,
            trust,
            ask: if ask { Ask::Wanted } else { Ask::No },
            place: None,
            devices: Vec::new(),
            whole: false,
        });
        self.editor.echo("Looking for the device…");
    }

    /// The package of the job `number` is found, or not.
    pub(in crate::app::flutter) fn run_placed(
        &mut self,
        number: u64,
        place: &Result<Place, String>,
    ) {
        let starting = &mut self.flutter.runs.starting;
        let Some(waiting) = starting.as_mut().filter(|waiting| waiting.job == number) else {
            return;
        };
        match place {
            Ok(place) => {
                waiting.place = Some(place.clone());
                self.settle_run();
            }
            Err(why) => {
                *starting = None;
                self.editor.message(why.clone());
            }
        }
    }

    /// The daemon told of its devices. What it told before the start's own question, by its
    /// package, may be another daemon's.
    pub(in crate::app::flutter) fn run_devices(
        &mut self,
        devices: Option<&Vec<Device>>,
        whole: bool,
    ) {
        if let Some(waiting) = &mut self.flutter.runs.starting
            && waiting.place.is_some()
        {
            if let Some(devices) = devices {
                waiting.devices.clone_from(devices);
            }
            waiting.whole = whole;
            self.settle_run();
        }
    }

    /// The daemon's job `number` came to nothing. A later one than the start's took its place, so
    /// the start's comes to nothing too; whether there was one.
    pub(in crate::app::flutter) fn run_not_placed(&mut self, number: u64) -> bool {
        (self.flutter.runs.starting)
            .take_if(|waiting| waiting.job <= number)
            .is_some()
    }

    /// Starts the run asked for once its device is known, or opens the choice.
    pub(in crate::app::flutter) fn settle_run(&mut self) {
        let Some(waiting) = &self.flutter.runs.starting else {
            return;
        };
        let Some(place) = waiting.place.as_ref().filter(|_| self.kept_is_known()) else {
            return;
        };
        match waiting.ask {
            Ask::No => {}
            Ask::Wanted => return self.ask_arguments(),
            Ask::Open(_) => return,
        }
        let named = self.configuration.flutter().device.as_deref();
        let known = &self.flutter.devices.simulators;
        let simulators = known.list();
        let devices: Vec<Device> = (waiting.devices.iter())
            .filter(|device| known.is_on(device))
            .cloned()
            .collect();
        // One that Flutter runs nothing on, as with no Xcode of its liking, is not meant.
        let pane = self.device_in_pane().filter(|pane| {
            simulators.iter().any(|of| of.id == pane.id)
                || devices.iter().any(|device| pane.is(device))
        });
        let kept = self.kept_device(&place.package);
        let wanted = simulators::wanted(kept, named, pane.as_ref());
        let settled = settle(wanted, &devices, simulators, waiting.whole);
        if settled == Settled::Wait {
            return;
        }
        let Some(waiting) = self.flutter.runs.starting.take() else {
            return;
        };
        match settled {
            Settled::Wait => {}
            Settled::Run(device) => self.start_app(waiting, device),
            Settled::Wake(simulator) => {
                if !self.is_still_at(waiting.buffer) {
                    let name = simulator.name;
                    (self.editor).echo(format!("{name} is off: run again with M-x flutter-run"));
                } else if let Some(place) = waiting.place {
                    self.wake_simulator(Waking {
                        simulator,
                        place,
                        trust: waiting.trust,
                        run: Some(waiting.buffer),
                        keep: false,
                    });
                }
            }
            Settled::Choose => {
                if self.is_still_at(waiting.buffer) {
                    self.select_device(waiting.buffer, true);
                } else {
                    self.editor
                        .echo("No device to run on: choose one with M-x flutter-select-device");
                }
            }
        }
        self.request_redraw();
    }

    /// Whether the person is still in `buffer`, with nothing else under way.
    fn is_still_at(&self, buffer: BufferId) -> bool {
        self.editor.current().0.buffer() == buffer && self.agent_question_may_open()
    }

    /// Reads the arguments of the run that waits, its package known, in a prompt that holds those
    /// kept.
    fn ask_arguments(&mut self) {
        let runs = &mut self.flutter.runs;
        let Some(waiting) = runs.starting.take() else {
            return;
        };
        let Some(place) = &waiting.place else {
            return;
        };
        if !self.is_still_at(waiting.buffer) {
            return (self.editor)
                .echo("The app is not started: ask again with C-u M-x flutter-run");
        }
        let kept = self.kept_arguments(&place.package);
        self.open_arguments(waiting, arguments::join(&kept.words), kept.yanked);
    }

    /// Opens the prompt for the arguments of `waiting`, holding `line`, which has a secret yanked
    /// into it if `secret`; whether it opened. If not, the start is given up.
    fn open_arguments(&mut self, mut waiting: Starting, line: String, secret: bool) -> bool {
        let Some(prompt) = self.open_host_prompt(ARGUMENTS_COMMAND) else {
            return false;
        };
        if secret {
            self.editor.fill_prompt_with_secret(prompt, line);
        } else if !line.is_empty() {
            self.editor.fill_prompt(prompt, line);
        }
        waiting.ask = Ask::Open(prompt);
        self.flutter.runs.starting = Some(waiting);
        self.request_redraw();
        true
    }

    /// The person gave `line` as the arguments of the run that waits, a secret yanked into it if
    /// `secret`. A line not taken comes back in the prompt, which says why.
    pub(in crate::app::flutter) fn run_flutter_with(&mut self, line: &str, secret: bool) {
        let asked = (self.flutter.runs.starting).take_if(|waiting| waiting.prompt().is_some());
        let Some(mut waiting) = asked else {
            return self
                .editor
                .message("Give arguments with C-u M-x flutter-run");
        };
        let Some(place) = &waiting.place else {
            return;
        };
        let given =
            arguments::taken(line).map(|words| self.keep_arguments(&place.package, words, secret));
        let refused = match given {
            Ok(Given::Kept) => {
                self.editor.echo("Looking for the device…");
                None
            }
            Ok(Given::MemoryOnly) => {
                (self.editor).message("Arguments not kept: they may hold a secret");
                None
            }
            Ok(Given::Refused) => Some("The arguments are too long, or hold a control character"),
            Err(why) => Some(why),
        };
        if let Some(why) = refused {
            if self.open_arguments(waiting, line.to_owned(), secret) {
                self.editor.prompt_says(why);
            } else {
                self.editor.message(why);
            }
            return;
        }
        waiting.ask = Ask::No;
        self.flutter.runs.starting = Some(waiting);
        self.settle_run();
    }

    fn start_app(&mut self, waiting: Starting, device: Chosen) {
        let Some(place) = waiting.place else {
            return;
        };
        let trust = waiting.trust;
        let directory = trust.path().join(&place.package.path);
        let Arguments {
            words, memory_only, ..
        } = self.kept_arguments(&place.package);
        let private = memory_only || arguments::names_a_secret_file(&words, &directory);
        let with = match () {
            () if words.is_empty() => "",
            () if memory_only => ", with arguments",
            () => ", with kept arguments",
        };
        let start = Start {
            project: self.flutter_program(waiting.buffer, &trust),
            directory: directory.clone(),
            what: What::App {
                device: device.id,
                arguments: words,
            },
        };
        let package = directory.clone();
        let base = Base {
            root: trust.path().to_owned(),
            directory,
            sdk: None,
        };
        let log = self.flutter_log(base, &place.name);
        if private {
            self.editor.withhold_flutter_log(log);
        }
        let runs = &mut self.flutter.runs;
        runs.next += 1;
        let number = runs.next;
        let waker = self.waker.clone();
        let started = run::start(start, Times::default(), move |what| {
            let event = RunEvent { number, what };
            let _ = waker.send(UserEvent::Flutter(super::super::Done::Ran(event)));
        });
        match started {
            Ok(handle) => {
                self.editor.set_flutter_running(log, true);
                (self.editor).set_flutter_state(trust.path(), Some(FlutterState::Building));
                self.editor
                    .echo(format!("flutter run on {}{with}…", device.name));
                self.flutter.runs.runs.push(Run {
                    number,
                    trust,
                    package: place.name,
                    directory: package,
                    device: device.name,
                    log,
                    handle,
                    started: false,
                    stopping: false,
                    reloading: false,
                    error_shown: false,
                    saves: OnSave::default(),
                });
            }
            Err(e) => self.editor.error(format!("flutter could not start: {e}")),
        }
    }
}
