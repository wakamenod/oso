//! One run of a server's process, as its session thread keeps it (ADR 0138, step 3): the
//! writer, the requests in flight and their waits, the progress reported, the flood count, and
//! where a stop the person asked for is.
//!
//! Must not depend on: the outbox or the process itself; the session thread reports and
//! signals.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::limits::{
    FLOOD_BYTES_MAX, FLOOD_MESSAGES_MAX, FLOOD_WINDOW, PROGRESS_TOKENS_MAX, WRITER_QUEUE_BYTES_MAX,
};
use crate::protocol::{self, Progress, Token};

use super::super::pipes::{Credit, Stderr, Writer};
use super::super::policy::Flood;
use super::super::{State, Waits};
use super::{After, Asked, Phase};

/// One run's state.
pub(super) struct Run {
    pub(super) id: u64,
    /// The session's waits, for this run's stop.
    pub(super) waits: Waits,
    pub(super) writer: Option<Writer>,
    pub(super) credit: Arc<Credit>,
    pub(super) stderr: Arc<Stderr>,
    pub(super) next_id: i64,
    pub(super) pending: HashMap<i64, (Asked, Instant)>,
    pub(super) started: Instant,
    pub(super) ready: bool,
    pub(super) tokens: HashMap<Token, Option<u8>>,
    pub(super) percent: Option<u8>,
    pub(super) flood: Flood,
    pub(super) stopping: Option<(Phase, Instant, After)>,
    pub(super) output_ended: bool,
    pub(super) diagnostics_dropped: usize,
    /// When `*LSP*` last said how many were dropped: at most once a second.
    pub(super) diagnostics_said: Instant,
    pub(super) look_at: Instant,
    /// The encoding positions are in, once `initialize` said.
    pub(super) encoding: crate::position::Encoding,
    /// How the server wants documents synced, once `initialize` said.
    pub(super) sync: protocol::Sync,
    /// The files changed on disk while it initializes, told once it is ready (ADR 0346).
    pub(super) changed: Vec<super::super::FileChange>,
    /// It resolves completions, as `initialize` said (step 9b).
    pub(super) resolves: bool,
    /// The items of the last completions it gave, as it gave them, for their resolve (9b).
    pub(super) last_items: Option<LastItems>,
    /// The last resolve asked for, by its request, and the text it was asked in.
    pub(super) resolving: Option<(i64, oso_core::rope::Rope)>,
    /// What its code actions keep (step 13).
    pub(super) actions: Actions,
    /// Whether it renames, and checks a place first, as `initialize` said (step 14).
    pub(super) renaming: protocol::Renaming,
    /// Its pulls of diagnostics (ADR 0192, step 4).
    pub(super) pulls: super::pulls::Pulls,
    /// Whether it formats a document, as `initialize` said (ADR 0192, step 5).
    pub(super) formatting: protocol::Formatting,
    /// Whether it gives inlay hints, as `initialize` said (ADR 0369).
    pub(super) hinting: protocol::Hinting,
    /// Whether it finds implementations, as `initialize` said (ADR 0316).
    pub(super) implementing: protocol::Implementing,
    /// The UI was told that a build file changed, since the last command oso ran (ADR 0356).
    pub(super) build_changed: bool,
    /// The import that oso asked for (ADR 0359).
    pub(super) importing: super::importing::Importing,
    /// The requests for a class's text that wait, by their id: the place in it that a definition
    /// gave (ADR 0356).
    pub(super) classes: HashMap<i64, protocol::Located>,
    /// The classes open to the server while asks about them wait: the asks' document, and the
    /// class's URI (ADR 0359).
    pub(super) classes_open: Vec<(u64, String)>,
}

/// What a run keeps of its code actions (step 13): what `initialize` said of them, the last
/// answer's actions as the server gave them, the texts each edit's request was asked against,
/// the commands waiting, and the `workspace/applyEdit` the UI is to answer.
#[derive(Default)]
pub(super) struct Actions {
    /// Whether it offers and resolves code actions, as `initialize` said (step 13).
    pub(super) acting: protocol::Acting,
    /// The last code actions it gave, as it gave them, for their resolve (step 13).
    pub(super) last_actions: Option<LastItems>,
    /// The revisions of the texts it had as each request for code actions or a resolve went
    /// out, by the request's id, against which their edits are placed (step 13, Q8).
    pub(super) edit_bases: std::collections::HashMap<i64, std::collections::HashMap<u64, u64>>,
    /// The requests of commands waiting for their answer, while which a `workspace/applyEdit`
    /// is the UI's to answer, each with its action's title, which names that edit if the server
    /// gives it no label (step 13b).
    pub(super) executing: std::collections::HashMap<i64, String>,
    /// The `workspace/applyEdit` the UI is to answer, by its token, and its id, if one waits.
    pub(super) applying: Option<(u64, protocol::RequestId)>,
}

/// How documents are synced until `initialize` says: not at all.
pub(super) const NO_SYNC: protocol::Sync = protocol::Sync {
    open_close: false,
    change: protocol::SyncKind::None,
    save: false,
};

/// The items of a document's last completions or code actions, as the server gave them: the
/// document's id, their ask's serial, and the items in the answer's order.
pub(super) struct LastItems {
    pub(super) document: u64,
    pub(super) serial: u64,
    pub(super) items: Vec<Value>,
}

impl Run {
    /// Sends request `method`, which must be answered within `wait`.
    pub(super) fn request(
        &mut self,
        asked: Asked,
        method: &str,
        params: Value,
        wait: Duration,
    ) -> Result<(), String> {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.insert(id, (asked, Instant::now() + wait));
        self.send(&protocol::request(id, method, params))
    }

    /// How many bytes wait for the writer, none once it is gone.
    pub(super) fn queued(&self) -> usize {
        self.writer.as_ref().map_or(0, Writer::queued)
    }

    pub(super) fn send(&self, body: &[u8]) -> Result<(), String> {
        match &self.writer {
            Some(writer) => writer.send(body).map_err(|_| queue_full()),
            None => Ok(()),
        }
    }

    /// A request whose wait has ended, the earliest.
    pub(super) fn overdue(&self, now: Instant) -> Option<(Asked, Instant)> {
        self.pending
            .values()
            .filter(|(_, deadline)| *deadline <= now)
            .min_by_key(|(_, deadline)| *deadline)
            .copied()
    }

    /// The asks whose wait has ended, taken out of what is in flight.
    pub(super) fn overdue_asks(&mut self, now: Instant) -> Vec<(i64, super::super::Ask)> {
        let ids: Vec<i64> = self
            .pending
            .iter()
            .filter(|(_, (asked, deadline))| matches!(asked, Asked::Ask(_)) && *deadline <= now)
            .map(|(id, _)| *id)
            .collect();
        ids.into_iter()
            .filter_map(|id| match self.pending.remove(&id) {
                Some((Asked::Ask(ask), _)) => Some((id, ask)),
                _ => None,
            })
            .collect()
    }

    /// The pulls whose wait has ended, taken out of what is in flight.
    pub(super) fn overdue_pulls(&mut self, now: Instant) -> Vec<(i64, super::pulls::Pull)> {
        let ids: Vec<i64> = self
            .pending
            .iter()
            .filter(|(_, (asked, deadline))| matches!(asked, Asked::Pull(_)) && *deadline <= now)
            .map(|(id, _)| *id)
            .collect();
        ids.into_iter()
            .filter_map(|id| match self.pending.remove(&id) {
                Some((Asked::Pull(pull), _)) => Some((id, pull)),
                _ => None,
            })
            .collect()
    }

    /// The first moment something is due.
    pub(super) fn next_deadline(&self) -> Instant {
        let requests = self.pending.values().map(|(_, deadline)| *deadline);
        let stop = self.stopping.iter().map(|(_, deadline, _)| *deadline);
        let pull = (self.pulls.next_due()).filter(|_| self.ready && self.stopping.is_none());
        requests
            .chain(stop)
            .chain(pull)
            .fold(self.look_at, Instant::min)
    }

    /// Begins a stop the person asked for, then `after`: `shutdown` if the server was
    /// initialized, `exit` at once otherwise. A second ask only changes what follows.
    pub(super) fn stop(&mut self, after: After, now: Instant) {
        if let Some(stopping) = &mut self.stopping {
            stopping.2 = after;
            return;
        }
        self.pulls.stop();
        if self.ready && self.writer.is_some() {
            let wait = self.waits.shutdown;
            self.stopping = Some((Phase::Shutdown, now + wait, after));
            let _ = self.request(Asked::Shutdown, "shutdown", Value::Null, wait);
        } else {
            self.stopping = Some((Phase::Shutdown, now, after));
            self.exit(now);
        }
    }

    /// Sends `exit` and closes the server's input, then waits for it to end.
    pub(super) fn exit(&mut self, now: Instant) {
        let Some((phase, deadline, _)) = &mut self.stopping else {
            return;
        };
        if *phase != Phase::Shutdown {
            return;
        }
        *phase = Phase::Exit;
        *deadline = now + self.waits.exit;
        self.pending
            .retain(|_, (asked, _)| *asked != Asked::Shutdown);
        let _ = self.send(&protocol::notification("exit", Value::Null));
        drop(self.writer.take());
        self.look_at = now;
    }

    /// Counts a message of `bytes`; `Err` when it floods.
    pub(super) fn flooded(&mut self, now: Instant, bytes: u64) -> Result<(), String> {
        if self.flood.count(now, bytes) {
            return Err(format!(
                "sent more than {FLOOD_MESSAGES_MAX} messages or {} MiB within {} s",
                FLOOD_BYTES_MAX >> 20,
                FLOOD_WINDOW.as_secs()
            ));
        }
        Ok(())
    }

    pub(super) fn progress(&mut self, token: Token, progress: Progress) {
        match progress {
            Progress::Working(percent) => {
                if self.tokens.contains_key(&token) || self.tokens.len() < PROGRESS_TOKENS_MAX {
                    self.tokens.insert(token, percent);
                    self.percent = percent.or(self.percent);
                }
            }
            Progress::Ended => {
                self.tokens.remove(&token);
                if self.tokens.is_empty() {
                    self.percent = None;
                }
            }
        }
    }

    pub(super) fn state(&self) -> State {
        if !self.ready {
            State::Starting
        } else if self.tokens.is_empty() {
            State::Ready
        } else {
            State::Working(self.percent)
        }
    }
}

fn queue_full() -> String {
    format!(
        "did not read what oso sent: more than {} MiB waited",
        WRITER_QUEUE_BYTES_MAX >> 20
    )
}
