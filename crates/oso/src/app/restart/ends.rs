//! What the person agreed to end with `oso-restart` (ADR 0133, ADR 0261, ADR 0343): the shell
//! commands and Flutter apps that ran as its question opened, on pipes, which no other instance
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

use oso_core::buffer::BufferId;

use super::super::App;

/// Shell commands and Flutter apps, by their numbers.
#[derive(Debug, Default)]
pub(in crate::app) struct Ends {
    commands: Vec<u64>,
    apps: Vec<u64>,
}

impl App {
    /// `oso-restart`'s question opened: it names what runs now, and nothing that starts later.
    pub(in crate::app) fn restart_asks(&mut self) {
        let numbers = |runs: Vec<(u64, BufferId)>| runs.into_iter().map(|(n, _)| n).collect();
        self.restart.named = Ends {
            commands: numbers(self.shell_commands_running()),
            apps: numbers(self.flutter_apps_running()),
        };
    }

    /// Refuses while a shell command or a Flutter app runs that is not in `agreed`: it is on
    /// pipes, with no screen to carry, and would end with this instance (ADR 0261, ADR 0343).
    pub(in crate::app) fn refuse_running(&self, agreed: &Ends) -> Result<(), String> {
        let names = |ids: &[_]| crate::commands::session::names(&self.editor, ids);
        let commands = others(&agreed.commands, self.shell_commands_running());
        if !commands.is_empty() {
            return Err(format!(
                "cannot hand over: a shell command runs in {}; C-c C-c or C-x k there stops it",
                names(&commands)
            ));
        }
        let apps = others(&agreed.apps, self.flutter_apps_running());
        if !apps.is_empty() {
            return Err(format!(
                "cannot hand over: a Flutter app runs in {}; M-x flutter-quit or C-x k there ends it",
                names(&apps)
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
