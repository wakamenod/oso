//! The language a run's server does not read (ADR 0367): judged as the server says who it is, before
//! any document goes to it, and said to the person once a run, when a document of it is there.
//!
//! Must not depend on: the pipes' threads or the process; this keeps documents and reports.

use serde_json::Value;

use super::Session;
use crate::protocol;
use crate::server::{Closed, Needs};

/// What a run knows of the language it leaves out.
#[derive(Debug, Default)]
pub(super) struct LeftOut {
    /// Why no server of this run could read it, as its gate found.
    lacks: Option<String>,
    /// What the person is told, until it is said.
    says: Option<String>,
}

impl LeftOut {
    pub(super) fn lacking(lacks: Option<String>) -> Self {
        Self { lacks, says: None }
    }
}

/// Whether the server that answered `initialize` with `result` is the one `needs` names.
fn is_it(needs: &Needs, result: &Value) -> bool {
    protocol::server_name(result) == Some(needs.server)
        && protocol::server_version(result).is_some_and(|version| version >= needs.from)
}

impl Session {
    /// The server answered `initialize` with `result`: the documents it cannot read are kept from
    /// it, and those a run before left out wait for it if it can.
    pub(super) fn judge_language(&mut self, result: &Value) {
        let left = self.start.needs.and_then(|needs| {
            let why = if is_it(&needs, result) {
                self.left_out.lacks.clone()?
            } else {
                needs.says.to_owned()
            };
            Some((needs.language, why))
        });
        let (language, says) = left.unzip();
        self.left_out.says = says;
        let changed = self.documents.leave(language);
        if changed
            .iter()
            .any(|(_, closed)| *closed == Some(Closed::Language))
        {
            self.say_left_out();
        }
        for (id, closed) in changed {
            self.reporter.document(id, closed);
        }
    }

    /// Says why a document is left out, the first time in the run.
    pub(super) fn say_left_out(&mut self) {
        if let Some(says) = self.left_out.says.take() {
            self.reporter.found(Vec::new(), vec![says]);
        }
    }
}
