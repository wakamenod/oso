//! A call caught in `oso-restart`'s gap (ADR 0281, section 5): what the bridge tells the agent,
//! and when it holds a call that could not reach oso until the instance that took over can.
//!
//! Must not depend on: the bridge's JSON-RPC or its connections; it judges failures and waits.
//!
//! - A call that was sent and got no response may have run: it is never sent again, and the
//!   agent is told the outcome is unknown ([`UNKNOWN`]).
//! - A call that could not reach oso, or that oso answered with [`RESTARTING`], did not run. It
//!   is held, and sent again every [`RETRY_EVERY`] for up to [`HOLD_FOR`], only if the line's
//!   connection broke within [`BROKE_WITHIN`] and a restart is likely (the author's (a),
//!   2026-12-12): the instance `--pid` named still runs, or a follows record names one that took
//!   over from it. If it still cannot reach oso, the agent is told it did not run
//!   ([`NOT_EXECUTED`]), and the next call fails at once, as before this module.
//! - A bridge that never connected, or whose connection broke long ago, fails at once.
//! - A call whose connection oso turned away, as too many came, did not run either: it is sent
//!   again every [`CROWDED_EVERY`] for as long, and then told oso's words (ADR 0121).

use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Bridge, Failed, Which};
pub(super) use crate::channel::wire::RESTARTING;
use crate::channel::wire::{TOO_MANY, TOO_MANY_WAIT};

/// What the agent is told of a call sent to oso that got no response.
pub(super) const UNKNOWN: &str = "outcome unknown: the connection to oso broke while this call ran (oso may have restarted), so it may or may not have run. Look at the state before calling it again.";

/// What the agent is told of a call held through a restart that could not reach oso.
pub(super) const NOT_EXECUTED: &str = "not executed: oso is restarting; call again shortly.";

/// How long a call is held, at most.
#[cfg(not(test))]
pub(super) const HOLD_FOR: Duration = Duration::from_secs(20);
/// How long a call is held in a test, which waits all of it when oso never comes back.
#[cfg(test)]
pub(super) const HOLD_FOR: Duration = Duration::from_millis(300);

/// How often a held call tries again.
#[cfg(not(test))]
pub(super) const RETRY_EVERY: Duration = Duration::from_millis(250);
/// How often a held call tries again in a test.
#[cfg(test)]
pub(super) const RETRY_EVERY: Duration = Duration::from_millis(20);

/// How often a call turned away for the crowd tries again: each try may itself count toward
/// oso's connections a minute.
#[cfg(not(test))]
pub(super) const CROWDED_EVERY: Duration = Duration::from_secs(1);
/// How often a call turned away for the crowd tries again in a test.
#[cfg(test)]
pub(super) const CROWDED_EVERY: Duration = Duration::from_millis(20);

/// How recently the line's connection must have broken for a call to be held.
pub(super) const BROKE_WITHIN: Duration = Duration::from_secs(60);

/// Whether `why`, oso's refusal, says that too many connections came: it read nothing of this one.
pub(super) fn crowded(why: &str) -> bool {
    why == TOO_MANY || why == TOO_MANY_WAIT
}

/// Whether `result` says the call never reached oso, or oso refused it as restarting or for the
/// crowd: it did not run.
pub(super) fn not_run(result: &Result<Value, Failed>) -> bool {
    match result {
        Err(Failed::Unreached(_)) => true,
        Err(Failed::Refused(why)) => why == RESTARTING || crowded(why),
        _ => false,
    }
}

/// Whether `result` came from a connection that broke under the call: sent with no response,
/// or refused as restarting, or unreachable through a connection the line held.
pub(super) fn broke(result: &Result<Value, Failed>, had_link: bool) -> bool {
    matches!(result, Err(Failed::Unknown(_))) || (had_link && not_run(result))
}

/// When a line's connection last broke under a call, while that still holds a call.
#[derive(Debug, Default)]
pub(super) struct Broke(Option<Instant>);

impl Broke {
    /// It broke at `now`.
    pub(super) fn at(&mut self, now: Instant) {
        self.0 = Some(now);
    }

    /// A hold ran out: the next call fails at once.
    pub(super) fn forget(&mut self) {
        self.0 = None;
    }

    /// Whether it broke within [`BROKE_WITHIN`] of `now`.
    pub(super) fn recently(&self, now: Instant) -> bool {
        self.0
            .is_some_and(|at| now.saturating_duration_since(at) < BROKE_WITHIN)
    }
}

/// Whether a restart is likely to have taken the instance away: one the bridge can ask, which
/// a test gives.
pub(super) type Likely = Box<dyn FnMut() -> bool>;

/// A bridge that knows of no instance never takes a restart to be likely.
pub(super) fn never() -> Likely {
    Box::new(|| false)
}

impl Bridge {
    /// The bridge asks `likely` whether a restart took oso away, before it holds a call.
    pub(super) fn holding_with(mut self, likely: Likely) -> Self {
        self.likely = likely;
        self
    }

    /// Calls as [`Bridge::call_waiting`] does, holding a call that did not run while
    /// this module says to, and telling the agent what came of one caught in the gap.
    pub(super) fn call_through_gap(
        &mut self,
        which: Which,
        method: &str,
        params: &Value,
    ) -> Result<Value, Failed> {
        let mut until = None;
        loop {
            let had_link = self.line(which).is_some_and(|line| line.link.is_some());
            let result = self.call_waiting(which, method, params.clone());
            let now = Instant::now();
            let broke = broke(&result, had_link);
            if let Some(line) = self.line(which) {
                if broke {
                    line.broke.at(now);
                }
                if not_run(&result) {
                    line.link = None;
                }
            }
            if matches!(result, Err(Failed::Unknown(_))) {
                return Err(Failed::Unknown(UNKNOWN.into()));
            }
            if !not_run(&result) {
                return result;
            }
            let turned_away = matches!(&result, Err(Failed::Refused(why)) if crowded(why));
            let until = match until {
                Some(until) => until,
                None if turned_away => *until.insert(now + HOLD_FOR),
                None => {
                    let recently = self.line(which).is_some_and(|l| l.broke.recently(now));
                    if !recently || !(self.likely)() {
                        return result;
                    }
                    *until.insert(now + HOLD_FOR)
                }
            };
            if now >= until && turned_away {
                return result;
            }
            if now >= until {
                if let Some(line) = self.line(which) {
                    line.broke.forget();
                }
                return Err(Failed::Unreached(NOT_EXECUTED.into()));
            }
            let every = if turned_away {
                CROWDED_EVERY
            } else {
                RETRY_EVERY
            };
            std::thread::sleep(every.min(until - now));
            let calls = self.interrupt.lock();
            if calls.gone || calls.cut {
                return result;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::{BROKE_WITHIN, Broke, RESTARTING, TOO_MANY, TOO_MANY_WAIT, broke, not_run};
    use crate::channel::mcp::Failed;

    #[test]
    fn only_a_call_that_never_reached_oso_or_was_refused_as_restarting_did_not_run() {
        assert!(not_run(&Err(Failed::Unreached("no socket".into()))));
        assert!(not_run(&Err(Failed::Refused(RESTARTING.into()))));
        assert!(not_run(&Err(Failed::Refused(TOO_MANY.into()))));
        assert!(not_run(&Err(Failed::Refused(TOO_MANY_WAIT.into()))));
        assert!(!not_run(&Err(Failed::Refused("no such command".into()))));
        assert!(!not_run(&Err(Failed::Unknown("eof".into()))));
        assert!(!not_run(&Err(Failed::Broken("protocol".into()))));
        assert!(!not_run(&Ok(json!({}))));
    }

    #[test]
    fn a_connection_broke_only_under_a_call_it_carried() {
        assert!(broke(&Err(Failed::Unknown("eof".into())), true));
        assert!(broke(&Err(Failed::Unreached("write".into())), true));
        assert!(
            !broke(&Err(Failed::Unreached("connect".into())), false),
            "never connected"
        );
        assert!(!broke(&Err(Failed::Refused("no".into())), true));
    }

    #[test]
    fn a_break_holds_calls_for_a_minute_until_a_hold_runs_out() {
        let now = Instant::now();
        let mut broken = Broke::default();
        assert!(!broken.recently(now));
        broken.at(now);
        assert!(broken.recently(now + Duration::from_secs(59)));
        assert!(!broken.recently(now + BROKE_WITHIN));
        broken.forget();
        assert!(!broken.recently(now));
    }
}
