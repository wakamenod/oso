//! The rules of a worker's report (ADR 0352, sections 1, 4a and 7): who files one with `session_report`, and who reads
//! which part of it with `session_report_read`.
//!
//! Must not depend on: the app, threads or files; the rules are plain data and functions.
//!
//! - Only a session that another session started files one, and only for itself.
//! - The commands a worker ran are given to its space's current orchestrator and to the session that started it, and to
//!   nobody else. A session the person started is no worker, so nobody is given its commands.

use oso_core::command::Reach;

use super::{Asks, Tool};

/// It changes oso's record only, with no question, and counts toward the rate (ADR 0178).
pub const FILE: Tool = Tool {
    name: "session_report",
    reach: Reach::Change,
    asks: Asks::No,
    destructive: false,
    outside: false,
    starts: false,
};

pub const READ: Tool = Tool {
    outside: false,
    ..super::reads("session_report_read")
};

/// Why a session that no other started files none.
pub const NO_WORKER: &str = "session_report is for a session that another session started";

const NOT_YOURS: &str = "only the current orchestrator of that worker's space, and the session that started it, read its report";

/// What a read knows of the session whose report it would read, and of its caller.
#[derive(Clone, Copy, Debug, Default)]
pub struct Readable {
    /// It is the caller itself.
    pub own: bool,
    /// Another session started it.
    pub worker: bool,
    /// The caller started it.
    pub callers_child: bool,
    /// The caller is the current orchestrator of the space it is a worker of.
    pub callers_worker: bool,
}

/// What a caller is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Its own report, without the commands it ran.
    Own,
    /// A worker's report and all its commands.
    All,
}

/// What of a session's report the caller reads.
///
/// # Errors
///
/// Why it reads nothing, for the agent.
pub fn readable(session: Readable) -> Result<Part, &'static str> {
    if session.own {
        return Ok(Part::Own);
    }
    if !session.worker {
        return Err("no other session started that one, so it files no report");
    }
    match session.callers_child || session.callers_worker {
        true => Ok(Part::All),
        false => Err(NOT_YOURS),
    }
}

#[cfg(test)]
mod tests {
    use super::{NOT_YOURS, Part, Readable, readable};

    #[test]
    fn a_workers_commands_go_to_who_started_it_and_its_orchestrator_alone() {
        for bits in 0..16 {
            let is = |bit: u8| bits & (1 << bit) != 0;
            let session = Readable {
                own: is(0),
                worker: is(1),
                callers_child: is(2),
                callers_worker: is(3),
            };
            let given = readable(session);
            if session.own {
                assert_eq!(given, Ok(Part::Own), "{session:?}");
            } else if session.worker && (session.callers_child || session.callers_worker) {
                assert_eq!(given, Ok(Part::All), "{session:?}");
            } else {
                assert!(given.is_err(), "{session:?}");
            }
        }
        let another = Readable {
            worker: true,
            ..Readable::default()
        };
        assert_eq!(readable(another), Err(NOT_YOURS));
    }
}
