//! How a turn of an opencode session ends (ADR 0341): as its prompt's answer says, or as the plugin does where no
//! answer comes, or not in time.
//!
//! Must not depend on: threads, clocks or the UI; methods of [`Reader`] over its own state.

use super::Reader;
use crate::sessions::driver::acp::connection::{Outcome, Refusal, Turn};
use crate::sessions::driver::acp::prompt::{Ended, Stop};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::turn::{Fault, How, TurnEnded};
use crate::sessions::driver::opencode::plugin::lines as plugin;
use crate::sessions::driver::opencode::turns::named;

/// JSON-RPC's code, as ACP has it, for a request that was cancelled.
const CANCELLED: i64 = -32800;
impl Reader {
    /// The turn that opencode started itself is over, and `how`: what that gives, `cut` if oso
    /// interrupted it.
    pub fn over(&mut self, how: plugin::How, cut: bool) -> Vec<Event> {
        let refused = self.connection.over();
        let mut events = self.steering.left(false, false);
        events.extend(self.ends(ended_so(how, cut), refused, None));
        events
    }

    /// The lines that cancel the turn of a prompt that opencode does not answer, though its turn is
    /// over: it ended as `how` says, whatever the answer to the cancel is.
    pub fn free(&mut self, how: plugin::How) -> Vec<String> {
        if !self.prompted() {
            return Vec::new();
        }
        self.told = Some(ended_so(how, self.connection.turn().cancelled));
        self.cancel()
    }

    /// The end of the turn that oso's prompt started, and that oso did `turn` to.
    pub(super) fn turn_ended(&mut self, outcome: &Outcome<Ended>, turn: Turn) -> Vec<Event> {
        let failed = |kind| How::Failed { kind, why: None };
        let how = match outcome {
            Ok(ended) => match &ended.why {
                Stop::Done => How::Done,
                Stop::Cancelled if turn.cancelled => How::Interrupted,
                // For a permission refused.
                Stop::Cancelled => How::Done,
                Stop::MaxTokens => failed(Fault::TokenLimit),
                Stop::MaxRequests => failed(Fault::TurnLimit),
                Stop::Refused => failed(Fault::Refused),
                Stop::Other(why) => failed(Fault::Other(why.clone())),
            },
            Err(Refusal::Failed(failure)) if turn.cancelled && failure.code == Some(CANCELLED) => {
                How::Interrupted
            }
            Err(Refusal::Failed(failure)) => How::Failed {
                kind: (failure.code).map_or(Fault::Error, |code| Fault::Other(code.to_string())),
                why: Some(failure.message.text.clone()).filter(|why| !why.is_empty()),
            },
            Err(Refusal::Unread) => failed(Fault::Error),
        };
        let told = self.told.take();
        // One that the plugin says is over had its turn, whatever its answer is.
        let mut events = self.answered(outcome.is_err() && told.is_none());
        // A host's log has the answer, so that the next oso knows this end again.
        let name = turn.prompt.map(named);
        events.extend(self.ends(told.unwrap_or(how), turn.refused, name));
        events
    }

    /// What a turn's end gives, that ended as `how` says and had `denials` of its calls denied, by the
    /// `name` it has in its process.
    fn ends(&mut self, how: How, denials: usize, name: Option<String>) -> Vec<Event> {
        let conversation = self.session.clone().unwrap_or_default();
        let mut events = self.lanes.end(&conversation);
        let model = Some(&self.model).filter(|model| !model.is_empty());
        events.push(Event::TurnEnded {
            turn: TurnEnded {
                how,
                cost_usd: self.cost,
                denials,
                conversation,
                uuid: name,
                windows: model.cloned().zip(self.window).into_iter().collect(),
                ..TurnEnded::default()
            },
            local: None,
        });
        events
    }
}

/// How a turn ended that the plugin says ended as `how`: interrupted only if oso `cut` it.
fn ended_so(how: plugin::How, cut: bool) -> How {
    match how {
        plugin::How::Failed => How::Failed {
            kind: Fault::Error,
            why: None,
        },
        plugin::How::Interrupted | plugin::How::Unsaid if cut => How::Interrupted,
        // For a permission refused, as an answer's `cancelled` is.
        plugin::How::Interrupted | plugin::How::Unsaid | plugin::How::Succeeded => How::Done,
    }
}
