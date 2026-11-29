//! What enghi's thread does for the task list (ADR 0191, E3): the calls that bring its seven
//! lists, and the changes its one-key actions make.
//!
//! Must not depend on: the editor; this runs on `oso-enghi`, through a transport.
//!
//! - The lists are eight calls, as enghi.el's task list makes them: the six task lists (at most
//!   [`api::MAX_ITEMS`] each), the active projects and the stalled ones among them. A call that
//!   fails stops them, and says why.
//! - A change of a task's state or a project's status carries the version it was read at, so
//!   one changed meanwhile is left alone and said so. A completion has no version in enghi's
//!   API.
//! - What a change says quotes the title the list showed, which `api` wrote out.

use std::time::Duration;

use serde_json::{Map, json};

use super::api::{self, Call, Id, Problem};
use super::changes::{self, Change};
use super::list::{Lists, TABS, Tab};
use crate::loopback::{Port, Transport};

/// A change one key of the task list makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// A task to Someday.
    Someday { id: Id, version: u64, title: String },
    /// A task completed: one that repeats gets its next time.
    Done { id: Id, title: String },
    /// This time of a task that repeats skipped.
    Skip { id: Id, title: String },
    /// A project completed.
    ProjectDone { id: Id, version: u64, title: String },
    /// What an action that asks makes once every answer is in (E4).
    Asked(Change),
}

/// The lists, from enghi on `port` through `transport`, each call within `timeout`.
///
/// # Errors
///
/// The first call's problem that brought nothing to use.
pub fn fetch(
    transport: &mut dyn Transport,
    port: Port,
    timeout: Duration,
) -> Result<Lists, Problem> {
    let mut lists = Lists::default();
    for (at, tab) in TABS.iter().enumerate() {
        let Tab::Tasks(list) = tab else {
            continue;
        };
        let value = super::call(transport, port, timeout, &Call::Tasks(*list))?;
        lists.tasks[at] = api::tasks(&value)?;
    }
    let value = super::call(transport, port, timeout, &Call::Projects)?;
    lists.projects = api::projects(&value)?;
    let value = super::call(transport, port, timeout, &Call::Stalled)?;
    lists.stalled = api::stalled(&value)?.into_iter().collect();
    lists.sort_inbox();
    Ok(lists)
}

/// Makes the change `act` to enghi on `port`; what it came to, as the list's result line says
/// it.
pub fn act(transport: &mut dyn Transport, port: Port, timeout: Duration, act: &Act) -> String {
    let (call, title) = match (act, one_call(act)) {
        (_, Some(one)) => one,
        (Act::Asked(change), None) => {
            let mut open = |route: &super::route::Route| super::open(port, route);
            return changes::make((transport, port, timeout), &mut open, change);
        }
        (_, None) => return String::new(),
    };
    let answer = match super::call(transport, port, timeout, &call) {
        Ok(answer) => answer,
        Err(problem) => return problem.said(port),
    };
    match act {
        Act::Someday { .. } => format!("→ Someday: {title}"),
        Act::Done { .. } | Act::Skip { .. } => {
            let verb = if matches!(act, Act::Skip { .. }) {
                "Skipped"
            } else {
                "Done"
            };
            let next = (api::completed(&answer).ok())
                .and_then(|done| done.next)
                .map(|next| next.scheduled_on)
                .filter(|date| !date.is_empty());
            match next {
                Some(date) => format!("{verb}: {title} (next: {date})"),
                None => format!("{verb}: {title}"),
            }
        }
        Act::ProjectDone { .. } | Act::Asked(_) => format!("Done: {title}"),
    }
}

/// The one call of E3's `act` and the title it names; none for an action that asked, which
/// may make a few.
fn one_call(act: &Act) -> Option<(Call, &str)> {
    let fields = |key: &str, value: &str| {
        let mut fields = Map::new();
        fields.insert(key.to_owned(), json!(value));
        fields
    };
    Some(match act {
        Act::Someday { id, version, title } => (
            Call::PatchTask {
                id: *id,
                version: *version,
                fields: fields("state", "someday"),
            },
            title,
        ),
        Act::Done { id, title } => (
            Call::Complete {
                id: *id,
                skip: false,
            },
            title,
        ),
        Act::Skip { id, title } => (
            Call::Complete {
                id: *id,
                skip: true,
            },
            title,
        ),
        Act::ProjectDone { id, version, title } => (
            Call::PatchProject {
                id: *id,
                version: *version,
                fields: fields("status", "done"),
            },
            title,
        ),
        Act::Asked(_) => return None,
    })
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
