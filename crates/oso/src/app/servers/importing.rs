//! `java-reload-project` on the UI thread (ADR 0356, step 6): the server of a buffer's project
//! that imports a build is asked to import it again, by the command its built-in entry names.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.
//!
//! - Only the person imports again: it runs the project's build. A build file that changed is
//!   said, and imports nothing.
//! - Any buffer of the project will do, as the build file just saved has no server of its own.

use oso_core::buffer::BufferId;
use oso_lsp::server::State;

use super::App;

/// Said once the server `name` found a build file changed.
pub(super) fn build_changed(name: &str) -> String {
    format!("{name}: a build file changed; M-x java-reload-project imports it again")
}

/// What asking a server in `state`, or `stopping`, to import again says, and whether it is asked.
fn asked(state: State, stopping: bool) -> (bool, &'static str) {
    match state {
        _ if stopping => (false, "stops: nothing was imported"),
        State::Ready | State::Working(_) => (true, "importing the project again"),
        State::Starting | State::Waiting => {
            (false, "still starts, and imports the project as it does")
        }
        State::Stopped | State::NotStarted | State::Ended => (
            false,
            "does not run: M-x lsp-restart in a Java file starts it",
        ),
    }
}

impl App {
    /// `java-reload-project`, from buffer `id`.
    pub(super) fn import_again(&mut self, id: BufferId) {
        let project = self.editor.buffer(id).and_then(|buffer| buffer.project());
        let server = (self.servers.running.iter())
            .filter(|running| Some(running.project) == project)
            .find_map(|running| Some((running, running.entry.imports_by?)));
        let Some((running, command)) = server else {
            self.editor.message(
                "No Java server runs for this project: one starts when a Java file is visited in a \
                 trusted project",
            );
            return;
        };
        let (ask, said) = asked(running.state, running.stopping);
        if ask {
            running.server.run_command(command);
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
        for state in [State::Ready, State::Working(None), State::Working(Some(3))] {
            assert!(asked(state, false).0);
            assert!(!asked(state, true).0, "one that stops");
        }
        let others = [
            State::Starting,
            State::Waiting,
            State::Stopped,
            State::NotStarted,
            State::Ended,
        ];
        assert!(others.iter().all(|state| !asked(*state, false).0));
    }
}
