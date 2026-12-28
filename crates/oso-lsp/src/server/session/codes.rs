//! The codes of diagnostics a session leaves out of a server's reports, by the mode of the file
//! (ADR 0372), published and pulled alike: a report is read without them, so nothing that shows,
//! counts, lists or sends diagnostics has them. `*LSP*` says which at each start.
//!
//! Must not depend on: the pipes, the outbox's inner state or the store of reports; this only picks
//! codes.

use std::path::Path;

use super::Session;
use crate::uri;

impl Session {
    /// The codes left out of a report of the file `uri` names.
    pub(super) fn codes_left_out_at(&self, uri: &str) -> &[String] {
        uri::to_path(uri).map_or(&[], |path| self.codes_left_out(&path))
    }

    /// The codes left out of a report of `document`.
    pub(super) fn codes_left_out_of(&self, document: u64) -> &[String] {
        (self.documents.path_of(document)).map_or(&[], |path| self.codes_left_out(&path))
    }

    fn codes_left_out(&self, path: &Path) -> &[String] {
        if self.start.leaves_out.is_empty() {
            return &[];
        }
        let mode = self.documents.mode_at(path);
        (self.start.leaves_out.iter())
            .find(|(of, _)| *of == mode)
            .map_or(&[], |(_, codes)| codes)
    }

    /// Says in `*LSP*` what is left out.
    pub(super) fn say_codes_left_out(&mut self) {
        for (mode, codes) in &self.start.leaves_out {
            if !codes.is_empty() {
                let (mode, codes) = (mode.name(), codes.join(", "));
                self.reporter.log(format!("leaves out in {mode}: {codes}"));
            }
        }
    }
}
