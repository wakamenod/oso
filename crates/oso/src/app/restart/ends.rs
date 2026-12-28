//! What the person agreed to end with `oso-restart` (ADR 0133, ADR 0261, ADR 0343, ADR 0371): the
//! shell commands, Flutter apps and programs under the debugger that there were as its question opened, on pipes, which no other instance
//! can take over.
//!
//! Must not depend on: processes; the exit ends them.
//!
//! - They are kept by their numbers, which no later one gets, not by their buffers: another
//!   command may start in the buffer of one that ended.
//! - The `y` ends nothing by itself. They run on while the restart waits and while the new
//!   instance takes over, and end as this one exits (`App::ending`), which it does only once the
//!   new one holds everything. A restart that stays here has ended none.
//! - One that started since is not agreed to: the restart refuses as it begins, and again as this
//!   instance would exit.
//! - Only the person's `y` agrees. An agent's restart, one for a browser update and `oso dev`'s
//!   handoff have nothing agreed to, so any command or app refuses them.

use oso_core::buffer::{BufferId, Mode};

use super::super::App;
use super::super::shell_command::text::holds_handover;

/// Shell commands, Flutter apps and debugging sessions, by their numbers.
#[derive(Debug, Default)]
pub(in crate::app) struct Ends {
    commands: Vec<u64>,
    apps: Vec<u64>,
    debugged: Vec<u64>,
}

impl App {
    /// `oso-restart`'s question opened: it names what runs now, and nothing that starts later.
    pub(in crate::app) fn restart_asks(&mut self) {
        let numbers = |runs: Vec<(u64, BufferId)>| runs.into_iter().map(|(n, _)| n).collect();
        self.restart.named = Ends {
            commands: numbers(self.shell_commands_running()),
            apps: numbers(self.flutter_apps_running()),
            debugged: numbers(self.programs_debugged()),
        };
    }

    /// Refuses while a shell command or a Flutter app runs, or a program is debugged, that is not in
    /// `agreed`: it is on pipes, with no screen to carry, and would end with this instance (ADR 0261,
    /// ADR 0343, ADR 0371).
    pub(in crate::app) fn refuse_running(&self, agreed: &Ends) -> Result<(), String> {
        let names = |ids: &[_]| crate::commands::session::names(&self.editor, ids);
        let running = others(&agreed.commands, self.shell_commands_running());
        if !running.is_empty() {
            // A run is stopped by a key of its own (ADR 0361).
            let is_run = |id: &BufferId| {
                (self.editor.buffer(*id)).is_some_and(|buffer| buffer.mode() == Mode::Run)
            };
            let (runs, commands): (Vec<_>, Vec<_>) = running.into_iter().partition(is_run);
            return Err(holds_handover(&names(&commands), &names(&runs)));
        }
        let apps = others(&agreed.apps, self.flutter_apps_running());
        if !apps.is_empty() {
            return Err(format!(
                "cannot hand over: a Flutter app runs in {}; M-x flutter-quit or C-x k there ends it",
                names(&apps)
            ));
        }
        let debugged = others(&agreed.debugged, self.programs_debugged());
        if !debugged.is_empty() {
            return Err(format!(
                "cannot hand over: a program is debugged in {}; M-x debug-quit or C-x k there ends it",
                names(&debugged)
            ));
        }
        Ok(())
    }
}

/// The buffers of those in `running` whose numbers are not in `agreed`.
fn others(agreed: &[u64], running: Vec<(u64, BufferId)>) -> Vec<BufferId> {
    (running.into_iter())
        .filter(|(number, _)| !agreed.contains(number))
        .map(|(_, buffer)| buffer)
        .collect()
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use super::others;

    #[test]
    fn only_what_ran_as_the_question_opened_is_agreed_to() {
        let mut editor = Editor::default();
        let first = editor.add_shell_output_buffer("*Async Shell Command*");
        let second = editor.add_shell_output_buffer("*Async Shell Command*<2>");
        assert!(others(&[1, 2], vec![(1, first), (2, second)]).is_empty());
        assert!(others(&[1, 2], vec![(2, second)]).is_empty(), "one ended");
        // Another started in the buffer of one that ended.
        assert_eq!(others(&[1, 2], vec![(2, second), (3, first)]), [first]);
        // With nothing agreed to, each refuses, as for an agent's restart.
        assert_eq!(others(&[], vec![(1, first)]), [first]);
    }
}
