//! What commands ask of the host for Flutter (ADR 0343): choosing the device an app runs on,
//! forgetting what is kept for a package, running the app and ending it; and the logs that the
//! runs write in.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host finds the SDK, asks Flutter's tool and keeps the file off the UI thread.
//!
//! - A run's log is internal, read-only and of [`Mode::FlutterLog`]. It keeps its last
//!   8 MiB, in whole lines. It is withheld from agents.
//! - While the app runs, `C-x k` asks before its log goes, `C-x C-c` names it, and the host ends
//!   the run once the log is gone.

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};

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
    /// Run the app of the package that `buffer` is in.
    Run { buffer: BufferId },
    /// End the app that runs for the project `buffer` is in, or that writes in it.
    Quit { buffer: BufferId },
    /// Show the log of the app run last for that project.
    ShowLog { buffer: BufferId },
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

    /// Adds a run's log named `name`: internal, read-only, and withheld from agents.
    pub fn add_flutter_log(&mut self, name: impl Into<String>) -> BufferId {
        let id = self.add_internal_buffer(name, Mode::FlutterLog);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        id
    }

    /// Adds `text` at the end of the log `id`, taking out the oldest lines past
    /// 8 MiB. Cursors at the end stay at the end. Nothing happens to another
    /// buffer.
    pub fn append_flutter_log(&mut self, id: BufferId, text: &str) {
        if self.buffer(id).is_some_and(is_flutter_log) {
            self.append_keeping_last(id, text, MAX_FLUTTER_LOG);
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

/// Whether `buffer` is a Flutter run's log.
fn is_flutter_log(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::FlutterLog
}

#[cfg(test)]
mod tests {
    use super::{FlutterRequest, MAX_FLUTTER_LOG};
    use crate::editor::{Editor, KillRefused};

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
        assert!(editor.buffer(id).unwrap().withheld_from_agents());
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
    fn a_log_keeps_its_last_whole_lines_and_another_buffer_takes_none() {
        let mut editor = Editor::default();
        let id = editor.add_flutter_log("*flutter: app*");
        editor.append_flutter_log(id, &"line\n".repeat(MAX_FLUTTER_LOG / 5));
        editor.append_flutter_log(id, "last\n");
        let kept = editor.buffer(id).unwrap().text().to_string();
        assert!(kept.len() <= MAX_FLUTTER_LOG);
        assert!(kept.starts_with("line\n") && kept.ends_with("last\n"));
        let other = editor.window().buffer();
        let before = editor.buffer(other).unwrap().text().to_string();
        editor.append_flutter_log(other, "x");
        editor.set_flutter_running(other, true);
        assert_eq!(editor.buffer(other).unwrap().text().to_string(), before);
        assert_eq!(editor.flutter_runs().count(), 0);
    }
}
