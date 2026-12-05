//! What a state says of agents' restarts (ADR 0230): whether `agent-restarts-ask` holds, and
//! the session whose restart this is. Neither refuses a state: a state from before says nothing,
//! and anything else is dropped.
//!
//! Must not depend on: `app`; this only reads the state.

use serde_json::{Map, Value};

/// The longest session name a state names the restart's asker by.
const MAX_RESTARTED_BY: usize = 255;

/// What the state says of agents' restarts (ADR 0230): whether they ask, and the session whose
/// restart this is, by a name of at most [`MAX_RESTARTED_BY`] bytes; nothing else, as it never
/// refuses a restart.
pub(super) fn parse(state: &Map<String, Value>) -> (bool, Option<String>) {
    let Some(agent) = state.get("agent_restarts").and_then(Value::as_object) else {
        return (false, None);
    };
    let ask = agent.get("ask").and_then(Value::as_bool) == Some(true);
    let by = (agent.get("by").and_then(Value::as_str))
        .filter(|by| !by.is_empty() && by.len() <= MAX_RESTARTED_BY)
        .map(str::to_owned);
    (ask, by)
}
