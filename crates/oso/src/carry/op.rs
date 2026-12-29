//! What a restart asks of an instance's UI thread (ADR 0120, step 11; ADR 0133): the same
//! requests whether `oso dev`'s supervisor sends them over the dev socket or the threads of
//! `oso-restart` pass them over the pair, and what comes with each.
//!
//! Must not depend on: `app` or sockets; these are values.

// The restart needs the pair and terminals, which only Unix has for now; its parts are
// tested everywhere.
#![cfg_attr(not(unix), allow(dead_code, reason = "oso-restart runs on Unix only"))]

use super::State;
use super::fds::{Fd, Passing};
use super::host_looks::Look;
use super::pieces::CarriedPiece;

/// A request of a restart, answered on the UI thread.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// Report the generation, or why this instance's text would not survive a restart; with
    /// `terminals`, a running terminal holds nothing. Only the dev socket asks: `oso-restart`
    /// checks on the UI thread itself.
    #[cfg(feature = "dev")]
    CheckHandover { terminals: bool },
    /// Report what a new instance needs to take over; with `terminals`, the name of the
    /// terminal library the new instance reads, its terminals too. With `native_pipes`, the new
    /// instance said it takes running native sessions over with their pipes, and only then may
    /// the state carry them (ADR 0281). With `session_hosts`, it said it attaches the hosts of
    /// those a host runs, and only then does the exit let those hosts go (ADR 0312, step 5);
    /// `oso dev`'s order never says so. With `native_drafts`, it said it takes the drafts of
    /// native sessions' composers, and only then may the state carry them (ADR 0165, "Drafts
    /// across `oso-restart`"). With `native_outputs`, the same of their shell commands' output (ADR 0374).
    ExportState {
        library: Option<String>,
        native_pipes: bool,
        session_hosts: bool,
        native_drafts: bool,
        native_outputs: bool,
    },
    /// Report the hosts of the native sessions this instance would leave to them, for the new
    /// instance to look at before the export (ADR 0312, "The hosts looked at before a restart, as
    /// amended").
    NativeHosts,
    /// What the new instance's look said of each host [`Op::NativeHosts`] gave.
    HostsLooked(Vec<(u32, Look)>),
    /// Give the masters of the terminals the latest export carries, if the generation is still
    /// this one; the exit that follows lets them go.
    HandOverTerminals { generation: u64 },
    /// Give the pipes of the native sessions the latest export carries running, entries
    /// `first` to `first + count`, three each, if the generation is still this one (ADR 0281).
    HandOverPipes {
        generation: u64,
        first: usize,
        count: usize,
    },
    /// Take the pipes of the native sessions the import carried running, entries `first` to
    /// `first + count`, three each, as the instance before has gone: the [`Op::ImportTerminals`]
    /// that follows says so.
    ImportPipes { first: usize, count: usize },
    /// Take the masters of the terminals the import carried, in their order, as the instance
    /// before has gone; `None` gives them up, as it kept them. Either says the same of the
    /// native sessions the import named, which resume once it has gone (ADR 0165, part 4c):
    /// with none of its terminals, `Some(0)`.
    ImportTerminals { count: Option<usize> },
    /// Take over from the instance that exported this state.
    ImportState(Box<State>),
    /// Give the piece of an item of the latest export from `offset` (ADR 0090).
    ExportText {
        export: u64,
        item: usize,
        offset: usize,
    },
    /// Stage a piece of an item for the import that follows.
    ImportText(CarriedPiece),
}

/// The descriptors a request brought and those its reply takes, and who asked.
#[derive(Debug, Default)]
pub struct Passed {
    /// What came with the request: only [`Op::ImportTerminals`] and [`Op::ImportPipes`] take
    /// them, and the rest close when the request is dropped.
    pub brought: Vec<Fd>,
    /// What goes with the reply, which the UI thread puts.
    pub passing: Passing,
    /// Whether the asker is this instance's parent: `oso dev`'s supervisor, the harness that
    /// started it, or, over the pair, the instance that started it with `oso-restart`. Only it
    /// may ask for terminals.
    pub parent: bool,
}

/// What a thread of `oso-restart` asks of its instance's UI thread (ADR 0133).
#[derive(Debug)]
pub enum Asked {
    /// An [`Op`], asked as the parent does.
    Op {
        op: Op,
        passed: Passed,
        reply: std::sync::mpsc::Sender<super::Reply>,
    },
    /// In the instance going: exit if the generation is still `generation`, letting the
    /// terminals go, nothing hung up.
    Exit {
        generation: u64,
        reply: std::sync::mpsc::Sender<super::Reply>,
    },
    /// In the instance going: the restart is over and it stays. Its terminals read again, the
    /// agent channel comes back if it was on, and the reason is said.
    Stays(String),
    /// In the instance going: the new one was stopped, nothing exported, as it could not attach
    /// these hosts. Their sessions end here, and the restart starts again (ADR 0312, "The hosts
    /// looked at before a restart, as amended").
    CannotAttach(Vec<u32>),
    /// In the new instance: the one before stays after all. The terminals it carried are given
    /// up, and it closes if nothing changed since the import, whose generation this is.
    PreviousStays { generation: Option<u64> },
    /// In the new instance: the pair has ended with the masters and pipes held, and the
    /// instance before, `pid`, has not gone yet (ADR 0296). The carried terminals wait for it
    /// with no time limit; `long` once it has been [`NOTICE_AFTER`](super::coming::NOTICE_AFTER),
    /// for the person to be told.
    BeforeLingers { pid: u32, long: bool },
    /// In the new instance: the instance before has gone after a wait the person was told of,
    /// `took` after the pair ended, with its exit's record if it wrote one that reads.
    BeforeGone {
        took: std::time::Duration,
        record: Option<super::exit_record::Record>,
    },
    /// In the new instance: the pair has ended, and the restart is over here.
    Over,
}
