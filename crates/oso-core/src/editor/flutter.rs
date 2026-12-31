//! What commands ask of the host for Flutter (ADR 0343): choosing the device an app runs on,
//! forgetting what is kept for a package, running the app and ending it, and getting its packages;
//! and the logs that the runs write in.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host finds the SDK, asks Flutter's tool and keeps the file off the UI thread.
//!
//! - A run's log is internal, read-only and of [`Mode::FlutterLog`]. It keeps its last
//!   8 MiB, in whole lines, its errors in the error face.
//! - Agents read it, unless a run that wrote there was given what may be a secret: then it is
//!   withheld for as long as it lives, and its headers say `private`.
//! - While the app runs, `C-x k` asks before its log goes, `C-x C-c` names it, and the host ends
//!   the run once the log is gone.
//! - Whether the person's saves reload the app that runs is one switch for every project, and an
//!   agent's save leaves `reload` waiting in its buffer (ADR 0118) until any reload takes its file.

use std::ops::Range;
use std::path::Path;

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode, Start};
use crate::syntax::Highlight;

/// The most bytes a run's log keeps: its last ones, in whole lines (ADR 0343).
const MAX_FLUTTER_LOG: usize = 8 * 1024 * 1024;

/// What a command asks of the host for Flutter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlutterRequest {
    /// List the devices and the emulators in a prompt, for the package that `buffer` is in.
    SelectDevice { buffer: BufferId },
    /// Take the device or the emulator whose row that prompt gave as `answer`.
    UseDevice { answer: String },
    /// Forget the device and the arguments kept for the package that `buffer` is in.
    Forget { buffer: BufferId },
    /// Forget those kept for every package.
    ForgetAll,
    /// Run the app of the package that `buffer` is in; with `ask`, read its extra arguments first.
    Run { buffer: BufferId, ask: bool },
    /// Run the app that waits for its arguments with those `line` holds, into which a secret was
    /// yanked if `secret`.
    RunWith { line: String, secret: bool },
    /// End the app that runs for the project `buffer` is in, or that writes in it.
    Quit { buffer: BufferId },
    /// Show the log of the app run last for that project.
    ShowLog { buffer: BufferId },
    /// Reload the code of the app that runs for that project, or with `full` restart the app.
    Reload { buffer: BufferId, full: bool },
    /// Get what the package that `buffer` is in depends on, or with `stop` end that under way.
    PubGet { buffer: BufferId, stop: bool },
    /// Open the file that `place` in the log `log` names, at `line` and `column`, both from 1.
    Visit {
        log: BufferId,
        place: String,
        line: usize,
        column: usize,
    },
}

/// How a project's Flutter app does, as the headers of the project's Dart buffers say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlutterState {
    Building,
    /// It runs on the device of this name.
    Runs(String),
    /// Its last reload or restart failed.
    ReloadFailed,
    Stopping,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_flutter(&mut self, request: FlutterRequest) {
        self.tools.flutter.push(request);
    }

    /// What commands asked of the host for Flutter, oldest first.
    pub fn take_flutter_requests(&mut self) -> Vec<FlutterRequest> {
        std::mem::take(&mut self.tools.flutter)
    }

    /// Adds a run's log named `name`: internal, read-only, and read by agents.
    pub fn add_flutter_log(&mut self, name: impl Into<String>) -> BufferId {
        self.add_internal_buffer(name, Mode::FlutterLog)
    }

    /// The runs' logs, in the order they were added. [`Editor::buffers`] leaves them out, as every
    /// internal buffer.
    pub fn flutter_logs(&self) -> impl Iterator<Item = (BufferId, &Buffer)> {
        (self.buffers.iter())
            .filter(|(_, buffer)| is_flutter_log(buffer))
            .map(|(id, buffer)| (*id, buffer))
    }

    /// Withholds the log `id` from agents for as long as it lives: what writes there may tell a
    /// secret. Nothing happens to another buffer.
    pub fn withhold_flutter_log(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffer_mut(id).filter(|buffer| is_flutter_log(buffer)) {
            buffer.withhold_from_agents();
        }
    }

    /// Adds `text` at the end of the log `id`, its byte ranges `errors`, in order, in the error
    /// face, taking out the oldest lines past 8 MiB. Cursors at the end stay at the end. Nothing
    /// happens to another buffer.
    pub fn append_flutter_log(&mut self, id: BufferId, text: &str, errors: &[Range<usize>]) {
        if self.buffer(id).is_some_and(is_flutter_log) {
            let marks: Vec<_> = (errors.iter())
                .map(|error| (error.clone(), Highlight::SessionFailed))
                .collect();
            self.append_marked(id, text, MAX_FLUTTER_LOG, &marks);
        }
    }

    /// Notes how the Flutter app of the project at `root` does, or that none runs, for the
    /// headers of its Dart buffers.
    pub fn set_flutter_state(&mut self, root: &Path, state: Option<FlutterState>) {
        let states = &mut self.tools.flutter_states;
        states.retain(|(of, _)| of != root);
        states.extend(state.map(|state| (root.to_owned(), state)));
    }

    /// How the Flutter app of `buffer`'s project does, if `buffer` is a Dart file's and one runs.
    pub(super) fn flutter_state_for(&self, buffer: &Buffer) -> Option<&FlutterState> {
        if buffer.mode() != Mode::Dart || self.tools.flutter_states.is_empty() {
            return None;
        }
        let root = self.project(buffer.project()?)?.root();
        (self.tools.flutter_states.iter())
            .find(|(of, _)| of == root)
            .map(|(_, state)| state)
    }

    /// Whether the person's save of a package's Dart file reloads the app that runs for it.
    pub fn flutter_reload_on_save(&self) -> bool {
        !self.tools.no_reload_on_save
    }

    /// Turns that on or off, in every project. Off lets go of what agents' saves left waiting for it
    /// (ADR 0118).
    pub fn set_flutter_reload_on_save(&mut self, on: bool) {
        self.tools.no_reload_on_save = !on;
        if !on {
            self.drop_reload_waits(|_| true);
        }
    }

    /// Whether `id` visits a `.dart` file under `directory`, by where its path leads.
    pub fn is_dart_file_in(&self, id: BufferId, directory: &Path) -> bool {
        self.buffer(id)
            .is_some_and(|buffer| is_dart_file_in(buffer, directory))
    }

    /// The app of the package at `directory` takes its files as they are on disk now, or runs no
    /// more: no reload waits in the buffers of its Dart files (ADR 0118).
    pub fn let_reload_waits_go(&mut self, directory: &Path) {
        self.drop_reload_waits(|buffer| is_dart_file_in(buffer, directory));
    }

    fn drop_reload_waits(&mut self, of: impl Fn(&Buffer) -> bool) {
        for (_, buffer) in &mut self.buffers {
            let (open, save) = (buffer.open_waits(), buffer.save_waits());
            if save.contains(Start::HotReload) && of(buffer) {
                buffer.carry_waits(open, save.without(Start::HotReload));
            }
        }
    }

    /// Notes whether an app runs that writes in the log `id`: `C-x k` asks before it goes, and
    /// `C-x C-c` names it. Nothing happens to another buffer.
    pub fn set_flutter_running(&mut self, id: BufferId, running: bool) {
        let Some(buffer) = self.buffer_mut(id).filter(|buffer| is_flutter_log(buffer)) else {
            return;
        };
        buffer.set_running(running);
        self.tools.flutter_runs.retain(|of| *of != id);
        if running {
            self.tools.flutter_runs.push(id);
        }
    }

    /// The logs of the apps that run now, still there, in the order they began.
    pub fn flutter_runs(&self) -> impl Iterator<Item = BufferId> + '_ {
        (self.tools.flutter_runs.iter().copied()).filter(|id| self.buffer(*id).is_some())
    }
}

/// Whether `buffer` visits a `.dart` file under `directory`, by where its path leads.
fn is_dart_file_in(buffer: &Buffer, directory: &Path) -> bool {
    let real = buffer
        .baseline()
        .map(|baseline| baseline.location.as_path());
    (real.or(buffer.path())).is_some_and(|path| {
        path.extension()
            .is_some_and(|extension| extension == "dart")
            && path.starts_with(directory)
    })
}

/// Whether `buffer` is a Flutter run's log.
fn is_flutter_log(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::FlutterLog
}

#[cfg(test)]
mod tests {
    use std::slice;

    use std::path::Path;

    use super::{FlutterRequest, FlutterState, MAX_FLUTTER_LOG};
    use crate::buffer::{Baseline, Buffer, Mode, Start, Starts};
    use crate::editor::{Editor, KillRefused};
    use crate::syntax::Highlight;

    #[test]
    fn a_dart_file_counts_by_where_its_path_leads() {
        let mut editor = Editor::default();
        let mut visits = |path: &str, real: Option<&str>| {
            let mut buffer = Buffer::visiting(path.into());
            if let Some(real) = real {
                buffer.set_baseline(Baseline {
                    location: real.into(),
                    file: None,
                });
            }
            editor.add_buffer(buffer)
        };
        let inside = visits("/w/app/lib/a.dart", None);
        let other_kind = visits("/w/app/lib/a.txt", None);
        let beside = visits("/w/app2/lib/a.dart", None);
        let leads_out = visits("/w/app/lib/b.dart", Some("/w/shared/b.dart"));
        let leads_in = visits("/w/link/c.dart", Some("/w/app/lib/c.dart"));
        let no_file = editor.add_buffer(Buffer::new("a.dart"));
        let counts = |id| editor.is_dart_file_in(id, Path::new("/w/app"));
        assert!(counts(inside) && counts(leads_in));
        for id in [other_kind, beside, leads_out, no_file] {
            assert!(!counts(id));
        }
    }

    #[test]
    fn what_waits_for_a_reload_goes_with_one_of_its_package_or_once_saves_reload_none() {
        let mut editor = Editor::default();
        let both = Starts::of(Start::ServerSave).with(Start::HotReload);
        let told = Starts::of(Start::ServerSave);
        let open = Starts::of(Start::ServerOpen);
        let [app, other] = ["/w/app/a.dart", "/w/other/b.dart"].map(|path| {
            let mut buffer = Buffer::visiting(path.into());
            buffer.carry_waits(open, both);
            editor.add_buffer(buffer)
        });
        let waits = |editor: &Editor, id| {
            let buffer = editor.buffer(id).unwrap();
            (buffer.open_waits(), buffer.save_waits())
        };
        editor.let_reload_waits_go(Path::new("/w/app"));
        assert_eq!(waits(&editor, app), (open, told));
        assert_eq!(waits(&editor, other), (open, both));
        assert!(editor.flutter_reload_on_save(), "on by itself");
        editor.set_flutter_reload_on_save(false);
        assert!(!editor.flutter_reload_on_save());
        assert_eq!(waits(&editor, other), (open, told));
        editor.set_flutter_reload_on_save(true);
        assert!(editor.flutter_reload_on_save());
    }

    #[test]
    fn requests_are_taken_once_in_order() {
        let mut editor = Editor::default();
        let buffer = editor.window().buffer();
        let asked = [
            FlutterRequest::SelectDevice { buffer },
            FlutterRequest::ForgetAll,
        ];
        for request in asked.clone() {
            editor.request_flutter(request);
        }
        assert_eq!(editor.take_flutter_requests(), asked);
        assert!(editor.take_flutter_requests().is_empty());
    }

    #[test]
    fn a_running_app_s_log_asks_before_it_goes_and_is_named() {
        let mut editor = Editor::default();
        let id = editor.add_flutter_log("*flutter: app*");
        editor.set_flutter_running(id, true);
        assert_eq!(editor.flutter_runs().collect::<Vec<_>>(), [id]);
        assert_eq!(editor.kill_by_person(id, false), Err(KillRefused::Running));
        editor.set_flutter_running(id, false);
        assert_eq!(editor.flutter_runs().count(), 0);
        editor.set_flutter_running(id, true);
        assert_eq!(editor.kill_by_person(id, false), Err(KillRefused::Running));
        assert_eq!(editor.kill_by_person(id, true), Ok(()));
        assert_eq!(editor.flutter_runs().count(), 0);
    }

    #[test]
    fn a_log_is_read_by_agents_until_it_is_withheld_which_its_header_says() {
        let mut editor = Editor::default();
        let id = editor.add_flutter_log("*flutter: app*");
        editor.show(id);
        let shown = |editor: &Editor| {
            let mut status = crate::editor::Status::default();
            editor.status_into(editor.window().id(), &mut status);
            status.flutter
        };
        assert!(!editor.buffer(id).unwrap().withheld_from_agents());
        assert_eq!(shown(&editor), "");
        editor.withhold_flutter_log(id);
        editor.set_internal_text(id, "");
        assert!(editor.buffer(id).unwrap().withheld_from_agents());
        assert_eq!(shown(&editor), "private  ");
        let other = editor.add_internal_buffer("*other*", Mode::Help);
        editor.withhold_flutter_log(other);
        assert!(!editor.buffer(other).unwrap().withheld_from_agents());
    }

    #[test]
    fn a_log_keeps_its_last_whole_lines_and_another_buffer_takes_none() {
        let mut editor = Editor::default();
        let id = editor.add_flutter_log("*flutter: app*");
        editor.append_flutter_log(id, &"line\n".repeat(MAX_FLUTTER_LOG / 5), &[]);
        editor.append_flutter_log(id, "last\n", &[]);
        let kept = editor.buffer(id).unwrap().text().to_string();
        assert!(kept.len() <= MAX_FLUTTER_LOG);
        assert!(kept.starts_with("line\n") && kept.ends_with("last\n"));
        let other = editor.window().buffer();
        let before = editor.buffer(other).unwrap().text().to_string();
        editor.append_flutter_log(other, "x", &[]);
        editor.set_flutter_running(other, true);
        assert_eq!(editor.buffer(other).unwrap().text().to_string(), before);
        assert_eq!(editor.flutter_runs().count(), 0);
    }

    #[test]
    fn errors_keep_their_face_as_lines_come_and_the_oldest_go() {
        let mut editor = Editor::default();
        let id = editor.add_flutter_log("*flutter: app*");
        let failed = |editor: &Editor| -> Vec<String> {
            let buffer = editor.buffer(id).unwrap();
            let highlights = buffer.highlights().unwrap();
            assert_eq!(highlights.len(), buffer.text().len());
            (highlights.runs(0..highlights.len()))
                .filter(|(_, highlight)| *highlight == Some(Highlight::SessionFailed))
                .map(|(range, _)| buffer.text().slice(range).to_string())
                .collect()
        };
        editor.append_flutter_log(id, "one\noops\ntwo\n", slice::from_ref(&(4..9)));
        editor.append_flutter_log(id, "three\n", &[]);
        assert_eq!(failed(&editor), ["oops\n"]);
        editor.append_flutter_log(id, "bad\n", slice::from_ref(&(0..4)));
        // After an error, plain text is plain.
        editor.append_flutter_log(id, "four\n", &[]);
        assert_eq!(failed(&editor), ["oops\n", "bad\n"]);
        // The first four lines go, the first error with them.
        let most = "x".repeat(MAX_FLUTTER_LOG - 10) + "\n";
        editor.append_flutter_log(id, &most, &[]);
        assert_eq!(failed(&editor), ["bad\n"]);
        // A text past the whole keeps its end, with its errors in place.
        let whole = "y\n".repeat(MAX_FLUTTER_LOG / 2) + "end\n";
        let last = whole.len() - 4..whole.len();
        editor.append_flutter_log(id, &whole, slice::from_ref(&last));
        assert_eq!(failed(&editor), ["end\n"]);
        editor.set_internal_text(id, "");
        editor.append_flutter_log(id, "new\n", &[]);
        assert!(failed(&editor).is_empty());
    }

    #[test]
    fn the_dart_buffers_of_a_project_say_how_its_app_does() {
        use std::path::PathBuf;
        let mut editor = Editor::default();
        editor.set_frame_size(crate::frame::FrameSize {
            rows: 10,
            columns: 120,
        });
        let id = editor.window().buffer();
        let found = crate::project::Found {
            root: crate::project::RootIdentity {
                path: PathBuf::from("/work/app"),
                identity: None,
            },
            worktree_of: None,
            checked_main: None,
        };
        editor.set_buffer_project(id, Some(found));
        let shown = |editor: &Editor| {
            let mut status = crate::editor::Status::default();
            editor.status_into(editor.window().id(), &mut status);
            assert_eq!(
                status.modeline().contains("flutter: "),
                !status.flutter.is_empty()
            );
            (status.flutter, status.flutter_failed)
        };
        let root = Path::new("/work/app");
        editor.set_flutter_state(root, Some(FlutterState::Building));
        assert_eq!(shown(&editor).0, "", "not a Dart file");
        editor.buffer_mut(id).unwrap().set_mode(Mode::Dart);
        assert_eq!(shown(&editor), ("flutter: building  ".into(), false));
        editor.set_flutter_state(root, Some(FlutterState::Runs("iPhone 16".into())));
        assert_eq!(shown(&editor).0, "flutter: iPhone 16  ");
        editor.set_flutter_state(root, Some(FlutterState::ReloadFailed));
        assert_eq!(shown(&editor), ("flutter: reload failed  ".into(), true));
        editor.set_flutter_state(Path::new("/work/other"), Some(FlutterState::Building));
        editor.set_flutter_state(root, None);
        assert_eq!(shown(&editor), (String::new(), false));
    }
}
