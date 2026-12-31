//! Running a package's app, on the UI thread (ADR 0343, `flutter run`): the device it runs on, one
//! run a project root, its log, its reloads, and its end.
//!
//! Must not depend on: processes or the file system; the daemon's thread finds the package and
//! the devices, and `run`'s starts and stops the tool.
//!
//! - `start` settles a run's arguments and its device, and starts it.
//! - The log is made at the start and not shown. A new run of the same root empties it. What fails
//!   shows it in another window, never the selected one, or in none: a run that does not start or ends in failure, a
//!   failed reload, and the first error since the start or the last reload.
//! - The person's save of a Dart file of the package reloads the app (`on_save`).
//! - The headers of the project's Dart buffers say how the app does.
//! - A run ends when its log is killed or its project is no longer trusted.
//! - What Flutter's tool wrote goes to the log's buffer, never to `*Messages*` or oso's log.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::FlutterState;

use super::super::App;
use super::places::Base;
use super::run::{Ended, Handle, Piece, Ran, Reload};
use crate::git::TrustedRoot;
use on_save::{OnSave, with_tests};
use start::Starting;
pub(super) use start::Wanted;

mod on_save;
mod start;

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
    logs: Vec<Log>,
    starting: Option<Starting>,
}

impl Runs {
    /// The daemon that a start waits for ends, so the start does too.
    pub(super) fn starting_ends(&mut self) {
        self.starting = None;
    }
}

/// The log of a root's last run, and where the places in it are looked for.
struct Log {
    id: BufferId,
    base: Base,
}

/// An app that runs, or is on its way up or down.
struct Run {
    number: u64,
    trust: TrustedRoot,
    /// The package's name and the device's.
    package: String,
    device: String,
    /// The package's directory.
    directory: PathBuf,
    log: BufferId,
    handle: Handle,
    started: bool,
    stopping: bool,
    reloading: bool,
    /// An error showed the log since the start or the last reload.
    error_shown: bool,
    /// What the person's saves ask of it.
    saves: OnSave,
}

impl Run {
    /// Why it cannot be reloaded now, if it cannot.
    fn busy(&self) -> Option<&'static str> {
        match () {
            () if self.stopping => Some("is still stopping"),
            () if !self.started => Some("does not run yet"),
            () if self.reloading => Some("is still reloading"),
            () => None,
        }
    }
}

/// What a run of this number did.
#[derive(Debug)]
pub(crate) struct RunEvent {
    number: u64,
    what: Ran,
}

impl App {
    /// The log for a run of the package `name` whose places are at `base`, emptied: the root's
    /// last one if it has that name, else a new one, whose name no other root's has.
    fn flutter_log(&mut self, base: Base, name: &str) -> BufferId {
        let plain = format!("*flutter: {name}*");
        let named = |app: &Self, id: BufferId| {
            (app.editor.buffer(id)).map(|buffer| buffer.name().to_owned())
        };
        let mut logs = std::mem::take(&mut self.flutter.runs.logs);
        logs.retain(|log| self.editor.buffer(log.id).is_some());
        let last = (logs.iter()).position(|log| log.base.root == base.root);
        let last = last.map(|at| logs.remove(at).id);
        let taken: Vec<String> = logs.iter().filter_map(|log| named(self, log.id)).collect();
        let is_base = |name: &str| {
            (name.strip_prefix(&plain)).is_some_and(|rest| rest.is_empty() || rest.starts_with('<'))
        };
        let log = match last.filter(|id| named(self, *id).is_some_and(|name| is_base(&name))) {
            Some(log) => log,
            None => {
                let mut name = plain.clone();
                for n in 2.. {
                    if !taken.contains(&name) {
                        break;
                    }
                    name = format!("{plain}<{n}>");
                }
                self.editor.add_flutter_log(name)
            }
        };
        self.editor.set_internal_text(log, "");
        logs.push(Log { id: log, base });
        self.flutter.runs.logs = logs;
        log
    }

    /// Where the places of the log `log` are looked for.
    pub(super) fn flutter_base(&self, log: BufferId) -> Option<Base> {
        let logs = &self.flutter.runs.logs;
        (logs.iter().find(|of| of.id == log)).map(|of| of.base.clone())
    }

    /// A run did something.
    pub(super) fn flutter_ran(&mut self, event: RunEvent) {
        let runs = &mut self.flutter.runs.runs;
        let Some(at) = runs.iter().position(|run| run.number == event.number) else {
            return;
        };
        let run = &mut runs[at];
        match event.what {
            Ran::From(sdk) => {
                let logs = &mut self.flutter.runs.logs;
                if let Some(log) = logs.iter_mut().find(|log| log.id == run.log) {
                    log.base.sdk = Some(sdk);
                }
            }
            Ran::Text(Piece { text, errors }) => {
                run.handle.taken();
                let log = run.log;
                let shows = !errors.is_empty()
                    && !run.stopping
                    && !std::mem::replace(&mut run.error_shown, true);
                self.editor.append_flutter_log(log, &text, &errors);
                if shows {
                    self.show_failed_log(log);
                }
            }
            Ran::Begun { on_save } => {
                run.saves.begun(on_save);
                if !on_save {
                    self.editor.let_reload_waits_go(&run.directory);
                }
            }
            Ran::Started => {
                run.started = true;
                let said = format!("{} runs on {}", run.package, run.device);
                if !run.stopping {
                    self.tell_flutter_state(at, false);
                }
                self.editor.echo(said);
            }
            Ran::Reloaded { what, result, took } => self.flutter_reloaded(at, what, result, took),
            Ran::Ended(ended) => {
                let run = runs.remove(at);
                self.editor.set_flutter_running(run.log, false);
                self.editor.set_flutter_state(run.trust.path(), None);
                self.editor.let_reload_waits_go(&run.directory);
                let said = said_at_end(&run.package, &ended);
                if matches!(ended, Ended::NotStarted(_) | Ended::Failed(_)) {
                    self.log_flutter_failure(run.log, &said, true);
                    self.echo_flutter_failure(run.log, said);
                } else {
                    (self.editor).append_flutter_log(run.log, &format!("{said}\n"), &[]);
                    self.editor.echo(said);
                }
            }
        }
        self.request_redraw();
    }

    /// Has the headers say how the run at `at` does: that its last reload failed, if `failed`.
    fn tell_flutter_state(&mut self, at: usize, failed: bool) {
        let run = &self.flutter.runs.runs[at];
        let state = match () {
            () if run.stopping => FlutterState::Stopping,
            () if failed => FlutterState::ReloadFailed,
            () => FlutterState::Runs(run.device.clone()),
        };
        (self.editor).set_flutter_state(run.trust.path(), Some(state));
    }

    /// Writes `said`, a failure of the run that writes in `log`, there, and shows the log if `shows`.
    fn log_flutter_failure(&mut self, log: BufferId, said: &str, shows: bool) {
        let line = format!("{said}\n");
        let whole = 0..line.len();
        (self.editor).append_flutter_log(log, &line, std::slice::from_ref(&whole));
        if shows {
            self.show_failed_log(log);
        }
    }

    /// Says `said`, a failure of the run that writes in `log`, in the echo area.
    fn echo_flutter_failure(&mut self, log: BufferId, said: String) {
        let private = (self.editor.buffer(log)).is_some_and(|log| log.withheld_from_agents());
        if private {
            // The tool's own words may quote the arguments.
            self.editor.echo_withheld_text(said);
        } else {
            self.editor.echo(said);
        }
    }

    /// Shows `log` in another window than the selected one, where the person may type; not where no other may show it.
    fn show_failed_log(&mut self, log: BufferId) {
        let _ = self.editor.display_buffer_beside(log, shows_log);
    }

    /// `flutter-hot-reload` or `flutter-hot-restart`, as `what` says, for the app of `buffer`'s root.
    pub(super) fn reload_flutter_app(&mut self, buffer: BufferId, what: Reload) {
        let root = self.flutter_root(buffer);
        let runs = &self.flutter.runs.runs;
        let at = (runs.iter()).position(|run| Some(run.trust.path()) == root.as_deref());
        let Some(at) = at else {
            return self.editor.echo("No Flutter app runs here");
        };
        let run = &runs[at];
        if let Some(why) = run.busy() {
            let said = format!("{} {why}", run.package);
            return self.editor.echo(said);
        }
        let doing = if what == Reload::Restart {
            "Restarting"
        } else {
            "Reloading"
        };
        let said = format!("{doing} {}…", run.package);
        self.send_reload(at, what);
        self.editor.echo(said);
    }

    /// Asks the run at `at`, which is not busy, for `what`. It takes the files as they are on disk now,
    /// so none waits for one any more.
    fn send_reload(&mut self, at: usize, what: Reload) {
        let run = &mut self.flutter.runs.runs[at];
        run.reloading = true;
        run.error_shown = run.saves.sent(what);
        run.handle.reload(what);
        self.editor.let_reload_waits_go(&run.directory);
    }

    /// The reload that the run at `at` was asked for is done, or why not.
    fn flutter_reloaded(
        &mut self,
        at: usize,
        what: Reload,
        result: Result<(), String>,
        took: Duration,
    ) {
        let run = &mut self.flutter.runs.runs[at];
        run.reloading = false;
        let log = run.log;
        let said = said_of_reload(&run.package, what, &result, took);
        if run.stopping {
            // Asked to end meanwhile, so its answer tells nothing.
            return;
        }
        let again = run.saves.answered(result.is_ok());
        if again && result.is_ok() {
            run.error_shown = false;
        }
        let not_tested = run.saves.not_tested();
        self.tell_flutter_state(at, result.is_err());
        if result.is_err() {
            self.log_flutter_failure(log, &said, !(again && what == Reload::Saved));
        }
        let columns = self.editor.frame().echo.columns;
        let said = with_tests(said, result.is_ok(), not_tested.as_ref(), columns);
        if result.is_err() {
            self.echo_flutter_failure(log, said);
        } else {
            #[cfg(target_os = "macos")]
            self.devices_changed();
            self.editor.echo(said);
        }
    }

    /// After an event: ends the runs whose log went or whose project is no longer trusted.
    pub(super) fn sync_apps(&mut self) {
        let editor = &self.editor;
        let mut stopped = Vec::new();
        for run in &mut self.flutter.runs.runs {
            let trusted = run.trust.project_trusted(editor);
            if !trusted {
                run.trust.revoke();
            }
            if !run.stopping && (!trusted || editor.buffer(run.log).is_none()) {
                run.stopping = true;
                run.handle.stop();
                stopped.push(run.trust.path().to_owned());
            }
        }
        let prompts = editor.prompts();
        (self.flutter.runs.starting).take_if(|waiting| {
            let closed = |id| !prompts.iter().any(|prompt| prompt.id() == id);
            !waiting.trust.project_trusted(editor) || waiting.prompt().is_some_and(closed)
        });
        for root in stopped {
            (self.editor).set_flutter_state(&root, Some(FlutterState::Stopping));
        }
        self.reload_saved_apps();
    }

    /// The root that `buffer` is for: its project's, or that of the run whose log it is.
    pub(super) fn flutter_root(&self, buffer: BufferId) -> Option<PathBuf> {
        let log = (self.flutter.runs.logs.iter()).find(|log| log.id == buffer);
        log.map(|log| log.base.root.clone()).or_else(|| {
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
        if self.stop_simulator_wait_of(root.as_deref()) {
            return self.editor.echo("The app is not started");
        }
        let runs = &mut self.flutter.runs;
        let run = (runs.runs.iter_mut()).find(|run| Some(run.trust.path()) == root.as_deref());
        let Some(run) = run else {
            return self.editor.echo("No Flutter app runs here");
        };
        if !std::mem::replace(&mut run.stopping, true) {
            run.handle.stop();
        }
        let said = format!("Stopping {}…", run.package);
        (self.editor).set_flutter_state(run.trust.path(), Some(FlutterState::Stopping));
        self.editor.echo(said);
    }

    /// `flutter-show-log`: shows the log of the last run of `buffer`'s root in another window.
    pub(super) fn show_flutter_log(&mut self, buffer: BufferId) {
        let root = self.flutter_root(buffer);
        let log = (self.flutter.runs.logs.iter())
            .find(|log| {
                Some(&log.base.root) == root.as_ref() && self.editor.buffer(log.id).is_some()
            })
            .map(|log| log.id);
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

    /// The apps that run, by their numbers, with the log of each, but one whose log was killed,
    /// which ends: what a restart refuses for, or was agreed to end.
    pub(in crate::app) fn flutter_apps_running(&self) -> Vec<(u64, BufferId)> {
        (self.flutter.runs.runs.iter())
            .filter(|run| self.editor.flutter_runs().any(|log| log == run.log))
            .map(|run| (run.number, run.log))
            .collect()
    }
}

/// Whether a log may go in `window` in place of what it shows: one that shows a log, or help.
fn shows_log(editor: &oso_core::editor::Editor, window: &oso_core::window::Window) -> bool {
    (editor.buffer(window.buffer()))
        .is_some_and(|buffer| matches!(buffer.mode(), Mode::FlutterLog | Mode::Help))
}

/// What is said of `what`, a reload or a restart of `package`, that went so.
fn said_of_reload(
    package: &str,
    what: Reload,
    result: &Result<(), String>,
    took: Duration,
) -> String {
    let full = what == Reload::Restart;
    match result {
        Err(why) => {
            let what = if full { "restart" } else { "reload" };
            format!("{package}: {what} failed: {why}")
        }
        Ok(()) => {
            let done = if full { "Restarted" } else { "Reloaded" };
            let millis = took.as_millis();
            if millis < 1000 {
                format!("{done} {package} in {millis} ms")
            } else {
                format!("{done} {package} in {:.1} s", took.as_secs_f64())
            }
        }
    }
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
