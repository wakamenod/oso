//! A restart's new instance while the oso before lingers after the pair has ended (ADR 0296):
//! the carried terminals stop waiting on their own clock, as their masters are held; the
//! browser's pages say what they wait for; the person is told once it has been long, and how
//! long it took once it went.
//!
//! Must not depend on: the pair, processes or files; it only says and asks the app.

use std::time::Duration;

use super::super::App;
use crate::carry::exit_record::{self, Record};

impl App {
    /// The oso before, `pid`, has not gone though the pair has ended with what it carried
    /// held; `long` once the person is to be told.
    pub(super) fn before_lingers(&mut self, pid: u32, long: bool) {
        self.restart.lingering = Some(pid);
        self.carried_masters_held();
        if long {
            self.editor.message(lingers_said(pid));
        }
    }

    /// The oso before has gone, `took` after the pair ended, its exit's `record` read if it
    /// wrote one: the person is told how long it took, and what took it.
    pub(super) fn before_ended_late(&mut self, took: Duration, record: Option<&Record>) {
        self.restart.lingering = None;
        self.editor.message(exit_record::said(took, record));
    }

    /// The oso before that the restart still waits for, after the pair has ended.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn restart_lingering(&self) -> Option<u32> {
        self.restart.lingering
    }
}

/// What the person is told of the oso before, `pid`, that has not gone after the wait.
pub(super) fn lingers_said(pid: u32) -> String {
    format!(
        "oso-restart: the oso before (pid {pid}) has not ended after {} s. Its terminals, \
         sessions and browser come here once it has. Quitting it in Activity Monitor loses \
         nothing carried here",
        crate::carry::coming::NOTICE_AFTER.as_secs()
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_notice_names_the_process_and_what_waits() {
        let said = super::lingers_said(75558);
        assert!(
            said.starts_with("oso-restart: the oso before (pid 75558) has not ended after 10 s.")
        );
        assert!(said.contains("terminals, sessions and browser"));
    }
}
