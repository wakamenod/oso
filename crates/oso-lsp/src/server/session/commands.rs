//! A command of the server's that oso runs by a name of its own (ADR 0356), such as jdtls's
//! import of the project; and the server's word that a build file changed, which that import
//! answers. The commands of code actions are `asks`' and `actions`'.
//!
//! Must not depend on: the UI, or a name a server sent; the caller passes a constant.

use serde_json::{Value, json};

use crate::protocol::{self, Outcome};

use super::super::Import;
use super::run::Run;
use super::{Asked, Session};

/// What the person reads of a command asked of a server that cannot take it now.
pub(super) const NOT_READY: &str = "not ready: nothing was asked";

impl Session {
    /// Asks `run`'s server to import the project again, the way its start names. `Err` says why
    /// it stops the server.
    pub(super) fn import_again(&mut self, run: &mut Run) -> Result<(), String> {
        if !run.ready || run.stopping.is_some() {
            self.say(NOT_READY.to_owned());
            return Ok(());
        }
        match self.start.imports_by {
            Some(Import::Command(name)) => self.run_command(run, name),
            Some(Import::Reload) => self.reload(run),
            None => Ok(()),
        }
    }

    /// Asks `run`'s server, which is ready, to run its command `name`, if it declared it. `Err`
    /// says why it stops the server.
    fn run_command(&mut self, run: &mut Run, name: &'static str) -> Result<(), String> {
        if !run.actions.acting.commands.iter().any(|own| own == name) {
            self.say(format!("this version has no command {name}"));
            return Ok(());
        }
        self.reporter
            .log(format!("asked to run {name} (request {})", run.next_id));
        run.build_changed = false;
        run.request(
            Asked::Command(name),
            "workspace/executeCommand",
            json!({"command": name, "arguments": []}),
            self.waits.definition,
        )
    }

    /// The answer to command `name`, request `id`: only a failure is said.
    pub(super) fn ran_command(&mut self, id: i64, name: &str, outcome: &Outcome) {
        match outcome {
            Outcome::Result(_) => self.reporter.log(format!("request {id} answered")),
            Outcome::Error { code, message } => {
                let why = protocol::shown(message);
                self.say(format!("{name} failed: {why} ({code})"));
            }
        }
    }

    /// A notification that a build file changed: the UI is told once until oso runs a command,
    /// or the next run.
    pub(super) fn build_changed(&mut self, run: &mut Run, params: &Value) {
        if protocol::offers_import(params) && !std::mem::replace(&mut run.build_changed, true) {
            self.reporter.build_changed();
        }
    }
}
