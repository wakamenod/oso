//! Running a package's app, on the UI thread (ADR 0343, `flutter run`): the device it runs on, one
//! run a project root, its log, and its end.
//!
//! Must not depend on: processes or the file system; the daemon's thread finds the package and
//! the devices, and `run`'s starts and stops the tool.
//!
//! - A start waits for the package, what is kept for it, and the devices, which `flutter daemon`
//!   tells. It goes on once the device wanted is there. The choice opens only when every device
//!   is told and that one is not among them, or none is wanted and there is not just one; and
//!   only while the person is where they asked, with nothing else under way.
//! - The log is made at the start and not shown. A new run of the same root empties it.
//! - A run ends when its log is killed or its project is no longer trusted.
//! - What Flutter's tool wrote goes to the log's buffer, never to `*Messages*` or oso's log.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_core::buffer::{BufferId, Mode};

use super::super::App;
use super::daemon::Place;
use super::kept::Chosen;
use super::run::{self, Ended, Handle, Ran, Start, Times};
use super::wire::Device;
use crate::app::UserEvent;
use crate::git::TrustedRoot;

/// The most apps that run at once.
const MAX_RUNS: usize = 4;
/// How long oso's exit waits for the apps asked to stop, all of them together.
const EXIT_WAIT: Duration = Duration::from_millis(300);

/// The runs' state on the UI thread.
#[derive(Default)]
pub(super) struct Runs {
    next: u64,
    runs: Vec<Run>,
    /// Each root's log, of its last run.
    logs: Vec<(PathBuf, BufferId)>,
    starting: Option<Starting>,
}

impl Runs {
    /// The daemon that a start waits for ends, so the start does too.
    pub(super) fn starting_ends(&mut self) {
        self.starting = None;
    }
}

/// An app that runs, or is on its way up or down.
struct Run {
    number: u64,
    trust: TrustedRoot,
    /// The package's name and the device's.
    package: String,
    device: String,
    log: BufferId,
    handle: Handle,
    stopping: bool,
}

/// A run asked for whose device is not settled yet.
struct Starting {
    /// The daemon's job that finds the package and the devices.
    job: u64,
    buffer: BufferId,
    trust: TrustedRoot,
    place: Option<Place>,
    /// The devices told since, and whether that is all.
    devices: Vec<Device>,
    whole: bool,
}

/// What a run of this number did.
#[derive(Debug)]
pub(crate) struct RunEvent {
    number: u64,
    what: Ran,
}

/// The device a package's app is to run on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted<'a> {
    /// The one kept for the package, by its id.
    Kept(&'a Chosen),
    /// `[flutter] device`, an id or a name.
    Named(&'a str),
    /// The only one there is.
    Only,
}

/// What is to be done about the device.
#[derive(Debug, PartialEq, Eq)]
enum Settled {
    Run(Chosen),
    /// It may still be told of.
    Wait,
    Choose,
}

/// Settles the device `wanted` among `devices`, `whole` if no more are on their way.
fn settle(wanted: Wanted<'_>, devices: &[Device], whole: bool) -> Settled {
    let found = match wanted {
        Wanted::Kept(kept) => devices.iter().find(|device| device.id == kept.id),
        Wanted::Named(named) => (devices.iter().find(|device| device.id == named))
            .or_else(|| devices.iter().find(|device| device.name == named)),
        // Another may still come.
        Wanted::Only => devices.first().filter(|_| whole && devices.len() == 1),
    };
    match found {
        Some(device) => Settled::Run(Chosen {
            id: device.id.clone(),
            name: device.name.clone(),
        }),
        None if whole => Settled::Choose,
        None => Settled::Wait,
    }
}

impl App {
    /// `flutter-run`: runs the app of the package that `buffer` is in.
    pub(super) fn run_flutter(&mut self, buffer: BufferId) {
        let Some(trust) = self.flutter_project(buffer) else {
            return;
        };
        let runs = &self.flutter.runs.runs;
        if let Some(run) = runs.iter().find(|run| run.trust.path() == trust.path()) {
            let (package, device) = (&run.package, &run.device);
            let said = if run.stopping {
                format!("{package} is still stopping")
            } else {
                format!("{package} runs on {device} already: M-x flutter-quit ends it")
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
            place: None,
            devices: Vec::new(),
            whole: false,
        });
        self.editor.echo("Looking for the device…");
    }

    /// The package of the job `number` is found, or not.
    pub(super) fn run_placed(&mut self, number: u64, place: &Result<Place, String>) {
        let starting = &mut self.flutter.runs.starting;
        let Some(waiting) = starting.as_mut().filter(|waiting| waiting.job == number) else {
            return;
        };
        match place {
            Ok(place) => waiting.place = Some(place.clone()),
            Err(why) => {
                *starting = None;
                self.editor.message(why.clone());
            }
        }
    }

    /// The daemon told of its devices. What it told before the start's own question, by its
    /// package, may be another daemon's.
    pub(super) fn run_devices(&mut self, devices: Option<&Vec<Device>>, whole: bool) {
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
    pub(super) fn run_not_placed(&mut self, number: u64) -> bool {
        (self.flutter.runs.starting)
            .take_if(|waiting| waiting.job <= number)
            .is_some()
    }

    /// Starts the run asked for once its device is known, or opens the choice.
    pub(super) fn settle_run(&mut self) {
        let Some(waiting) = &self.flutter.runs.starting else {
            return;
        };
        let Some(place) = waiting.place.as_ref().filter(|_| self.kept_is_known()) else {
            return;
        };
        let named = self.configuration.flutter().device.as_deref();
        let wanted = (self.kept_device(&place.package).map(Wanted::Kept))
            .or(named.map(Wanted::Named))
            .unwrap_or(Wanted::Only);
        let settled = settle(wanted, &waiting.devices, waiting.whole);
        if settled == Settled::Wait {
            return;
        }
        let Some(waiting) = self.flutter.runs.starting.take() else {
            return;
        };
        match settled {
            Settled::Wait => {}
            Settled::Run(device) => self.start_app(waiting, device),
            Settled::Choose => {
                let there = self.editor.current().0.buffer() == waiting.buffer;
                if there && self.agent_question_may_open() {
                    self.select_device(waiting.buffer, true);
                } else {
                    self.editor
                        .echo("No device to run on: choose one with M-x flutter-select-device");
                }
            }
        }
        self.request_redraw();
    }

    fn start_app(&mut self, waiting: Starting, device: Chosen) {
        let Some(place) = waiting.place else {
            return;
        };
        let trust = waiting.trust;
        let start = Start {
            project: self.flutter_program(waiting.buffer, &trust),
            directory: trust.path().join(&place.package.path),
            device: device.id,
        };
        let log = self.flutter_log(&trust, &place.name);
        let runs = &mut self.flutter.runs;
        runs.next += 1;
        let number = runs.next;
        let waker = self.waker.clone();
        let started = run::start(start, Times::default(), move |what| {
            let event = RunEvent { number, what };
            let _ = waker.send(UserEvent::Flutter(super::Done::Ran(event)));
        });
        match started {
            Ok(handle) => {
                self.editor.set_flutter_running(log, true);
                self.editor.echo(format!("flutter run on {}…", device.name));
                self.flutter.runs.runs.push(Run {
                    number,
                    trust,
                    package: place.name,
                    device: device.name,
                    log,
                    handle,
                    stopping: false,
                });
            }
            Err(e) => self.editor.echo(format!("flutter could not start: {e}")),
        }
    }

    /// The log for a run of the package `name` at the root of `trust`, emptied: the root's last
    /// one if it has that name, else a new one, whose name no other root's has.
    fn flutter_log(&mut self, trust: &TrustedRoot, name: &str) -> BufferId {
        let base = format!("*flutter: {name}*");
        let named = |app: &Self, id: BufferId| {
            (app.editor.buffer(id)).map(|buffer| buffer.name().to_owned())
        };
        let mut logs = std::mem::take(&mut self.flutter.runs.logs);
        logs.retain(|(_, id)| self.editor.buffer(*id).is_some());
        let last = (logs.iter()).position(|(root, _)| root == trust.path());
        let last = last.map(|at| logs.remove(at).1);
        let taken: Vec<String> = logs.iter().filter_map(|(_, id)| named(self, *id)).collect();
        let is_base = |name: &str| {
            (name.strip_prefix(&base)).is_some_and(|rest| rest.is_empty() || rest.starts_with('<'))
        };
        let log = match last.filter(|id| named(self, *id).is_some_and(|name| is_base(&name))) {
            Some(log) => log,
            None => {
                let mut name = base.clone();
                for n in 2.. {
                    if !taken.contains(&name) {
                        break;
                    }
                    name = format!("{base}<{n}>");
                }
                self.editor.add_flutter_log(name)
            }
        };
        self.editor.set_internal_text(log, "");
        logs.push((trust.path().to_owned(), log));
        self.flutter.runs.logs = logs;
        log
    }

    /// A run did something.
    pub(super) fn flutter_ran(&mut self, event: RunEvent) {
        let runs = &mut self.flutter.runs.runs;
        let Some(at) = runs.iter().position(|run| run.number == event.number) else {
            return;
        };
        match event.what {
            Ran::Text(text) => {
                runs[at].handle.taken();
                self.editor.append_flutter_log(runs[at].log, &text);
            }
            Ran::Started => {
                let (package, device) = (&runs[at].package, &runs[at].device);
                self.editor.echo(format!("{package} runs on {device}"));
            }
            Ran::Ended(ended) => {
                let run = runs.remove(at);
                self.editor.set_flutter_running(run.log, false);
                let said = said_at_end(&run.package, &ended);
                self.editor
                    .append_flutter_log(run.log, &format!("{said}\n"));
                let failed = matches!(ended, Ended::NotStarted(_) | Ended::Failed(_));
                let more = if failed && self.editor.buffer(run.log).is_some() {
                    ": M-x flutter-show-log says more"
                } else {
                    ""
                };
                self.editor.echo(format!("{said}{more}"));
            }
        }
        self.request_redraw();
    }

    /// After an event: ends the runs whose log went or whose project is no longer trusted.
    pub(super) fn sync_apps(&mut self) {
        let editor = &self.editor;
        for run in &mut self.flutter.runs.runs {
            let trusted = run.trust.project_trusted(editor);
            if !trusted {
                run.trust.revoke();
            }
            if !run.stopping && (!trusted || editor.buffer(run.log).is_none()) {
                run.stopping = true;
                run.handle.stop();
            }
        }
        (self.flutter.runs.starting).take_if(|waiting| !waiting.trust.project_trusted(editor));
    }

    /// The root that `buffer` is for: its project's, or that of the run whose log it is.
    fn flutter_root(&self, buffer: BufferId) -> Option<PathBuf> {
        let log = (self.flutter.runs.logs.iter()).find(|(_, log)| *log == buffer);
        log.map(|(root, _)| root.clone()).or_else(|| {
            let project = self.editor.buffer(buffer)?.project()?;
            Some(self.editor.project(project)?.root().to_path_buf())
        })
    }

    /// `flutter-quit`: ends the app of `buffer`'s root.
    pub(super) fn quit_flutter_app(&mut self, buffer: BufferId) {
        let root = self.flutter_root(buffer);
        let runs = &mut self.flutter.runs;
        if (runs.starting)
            .take_if(|waiting| Some(waiting.trust.path()) == root.as_deref())
            .is_some()
        {
            return self.editor.echo("The app is not started");
        }
        let run = (runs.runs.iter_mut()).find(|run| Some(run.trust.path()) == root.as_deref());
        let Some(run) = run else {
            return self.editor.echo("No Flutter app runs here");
        };
        if !std::mem::replace(&mut run.stopping, true) {
            run.handle.stop();
        }
        let said = format!("Stopping {}…", run.package);
        self.editor.echo(said);
    }

    /// `flutter-show-log`: shows the log of the last run of `buffer`'s root in another window.
    pub(super) fn show_flutter_log(&mut self, buffer: BufferId) {
        let root = self.flutter_root(buffer);
        let log = (self.flutter.runs.logs.iter())
            .find(|(of, log)| Some(of) == root.as_ref() && self.editor.buffer(*log).is_some())
            .map(|(_, log)| *log);
        let Some(log) = log else {
            return self.editor.echo("No Flutter app was run here");
        };
        if self.editor.display_buffer(log, shows_log, false).is_err() {
            self.editor.show(log);
        }
    }

    /// Ends every run at oso's exit (the author, 2026-12-23): each app is asked to stop, all are
    /// waited for at most [`EXIT_WAIT`], and what still runs gets `SIGTERM`.
    pub(super) fn leave_runs(&mut self) {
        let runs = std::mem::take(&mut self.flutter.runs.runs);
        for run in &runs {
            run.handle.leave();
        }
        let until = Instant::now() + EXIT_WAIT;
        for run in &runs {
            run.handle.end(until);
        }
    }
}

/// Whether a log may go in `window` in place of what it shows: one that shows a log, or help.
fn shows_log(editor: &oso_core::editor::Editor, window: &oso_core::window::Window) -> bool {
    (editor.buffer(window.buffer()))
        .is_some_and(|buffer| matches!(buffer.mode(), Mode::FlutterLog | Mode::Help))
}

/// What is said of the run of `package` that ended so.
fn said_at_end(package: &str, ended: &Ended) -> String {
    match ended {
        Ended::NotStarted(why) => format!("{package} did not start: {why}"),
        Ended::Stopped => format!("{package} stopped"),
        Ended::Done => format!("{package} ended"),
        Ended::Failed(how) => format!("{package}: flutter run failed ({how})"),
    }
}

#[cfg(test)]
mod tests;
