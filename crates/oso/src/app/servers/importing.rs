//! `java-reload-project` and `kotlin-reload-project` on the UI thread (ADR 0356, step 6; ADR 0359,
//! step 5b): the server of a buffer's project that imports a build for that language is asked to
//! import it again, the way its built-in entry names.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.
//!
//! - Only the person imports again: it runs the project's build. A build file that changed is
//!   said, and imports nothing.
//! - Any buffer of the project will do, as the build file just saved has no server of its own.

use oso_core::buffer::{BufferId, Mode};
use oso_lsp::server::{Import, State};

use super::App;
use crate::config::LspEntry;

/// Said once `entry`'s server, or oso for it, found a build file changed.
pub(super) fn build_changed(entry: &LspEntry) -> String {
    let command = if entry.modes.contains(&Mode::Kotlin) {
        "kotlin-reload-project"
    } else {
        "java-reload-project"
    };
    let name = &entry.name;
    format!("{name}: a build file changed; M-x {command} imports it again")
}

/// What asking a server in `state`, or `stopping`, to import again as `import` says, and whether it
/// is asked.
fn asked(state: State, stopping: bool, import: Import) -> (bool, &'static str) {
    match state {
        _ if stopping => (false, "stops: nothing was imported"),
        State::Ready | State::Working(_) => (true, "importing the project again"),
        State::Starting | State::Waiting => match import {
            Import::Command(_) => (false, "still starts, and imports the project as it does"),
            Import::Reload => (false, "still starts: nothing was imported"),
        },
        State::Stopped | State::NotStarted | State::Ended => (
            false,
            "does not run: M-x lsp-restart in a file of its language starts it",
        ),
    }
}

impl App {
    /// `java-reload-project` or `kotlin-reload-project`, by `mode`, from buffer `id`.
    pub(super) fn import_again(&mut self, id: BufferId, mode: Mode) {
        let project = self.editor.buffer(id).and_then(|buffer| buffer.project());
        let server = (self.servers.running.iter())
            .filter(|running| Some(running.project) == project)
            .filter(|running| running.entry.modes.contains(&mode))
            .find_map(|running| Some((running, running.entry.imports_by?)));
        let Some((running, import)) = server else {
            let language = mode.name();
            self.editor.message(format!(
                "No {language} server runs for this project: one starts when a {language} file is \
                 visited in a trusted project"
            ));
            return;
        };
        let (ask, said) = asked(running.state, running.stopping, import);
        if ask {
            running.server.import_again();
        }
        let said = format!("{}: {said}", running.entry.name);
        self.editor.message(said);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_server_that_runs_is_asked() {
        for import in [Import::Command("import"), Import::Reload] {
            for state in [State::Ready, State::Working(None), State::Working(Some(3))] {
                assert!(asked(state, false, import).0);
                assert!(!asked(state, true, import).0, "one that stops");
            }
            let others = [
                State::Starting,
                State::Waiting,
                State::Stopped,
                State::NotStarted,
                State::Ended,
            ];
            assert!(others.iter().all(|state| !asked(*state, false, import).0));
        }
    }
}
