//! What a batch of a native session's stream comes to (ADR 0165), apart from the app: what is
//! read of its events before the session's rows take them, and the events folded into the session,
//! in the stream's order.
//!
//! Must not depend on: the app, a window or a process; the caller carries out what these say.

use super::attached::Again;
use super::permissions::{Asking, split};
use super::pictures::File;
use super::wakes::Heard;
use super::{
    Native, composer, control, mode, opencode, pictures, pull_create, sent_files, slash, status,
    suggesting,
};
use crate::sessions::driver::event::Event;
use crate::sessions::identity::SessionId;
use crate::sessions::native::rows::{Changes, Rows};
use crate::sessions::native::status::Clock;
use crate::sessions::native::turns;
use crate::sessions::report::record::Record;
use crate::sessions::state::Target;
use crate::sessions::worker::SessionKey;

/// What a batch says before the rows take its events.
#[derive(Debug)]
pub(super) struct Said {
    /// The bytes of its pictures, taken from the events.
    pub(super) files: Vec<File>,
    /// The ids of its results that are not errors, whose calls may have sent files.
    pub(super) sent: Vec<String>,
    /// Whether it last listed background work, if it listed any.
    pub(super) background: Option<bool>,
    /// A `gh pr create` has its result.
    pub(super) created: bool,
    /// The CLI's requests oso answers unasked, and its cancels.
    pub(super) requests: Vec<Asking>,
    /// The events but those.
    pub(super) events: Vec<Event>,
}

/// Reads what `events` say of a session whose rows, if it is there, are `rows`.
pub(super) fn said(rows: Option<&Rows>, mut events: Vec<Event>) -> Said {
    let files = pictures::of_events(&mut events);
    let sent = sent_files::of_events(&events);
    let background = status::background(&events);
    let created = rows.is_some_and(|rows| pull_create::created(rows, &events));
    let (events, requests) = split(events);
    Said {
        files,
        sent,
        background,
        created,
        requests,
        events,
    }
}

/// What folding a batch came to, for the app to carry out.
#[derive(Debug, Default)]
pub(super) struct Folded {
    pub(super) changes: Changes,
    /// What it says of the session's state, in order.
    pub(super) targets: Vec<Target>,
    /// Its to-do list changed.
    pub(super) todo: bool,
    /// Its status line or its mode changed.
    pub(super) noted: bool,
    /// The id of a `get_usage` to write.
    pub(super) usage_id: Option<u64>,
    /// Its suggestion changed.
    pub(super) suggested: bool,
    /// The row that says its mode is another than the person chose, or why its turn ended.
    pub(super) stray: Option<String>,
    pub(super) follows: Vec<control::Follow>,
    /// Who wrote the message of another agent's that was lost with its turn (ADR 0370).
    pub(super) lost: Option<SessionId>,
}

/// Folds `events` into session `key`, `native`: its rows and all that is kept beside them.
/// `retold` is the end its replay tells again, if one is to come; `seen` whether the person is in
/// front of it, at `clock`; `resumable` if no resume of it is held now.
pub(super) fn fold(
    (key, native): (SessionKey, &mut Native),
    mut retold: Option<&mut Again>,
    events: Vec<Event>,
    (seen, clock): (bool, Option<Clock>),
    resumable: bool,
) -> Folded {
    let mut folded = Folded::default();
    for mut event in events {
        native.ran.hear(&event);
        let heard = native.letter_heard(&event);
        let refused = heard == Heard::Refused;
        if let Heard::Lost(from) = heard {
            folded.lost = Some(from);
        }
        let at = (seen, clock);
        let new = super::told::watch(native, retold.as_deref_mut(), &event, refused, at);
        folded.suggested |= suggesting::suggestion_event(native, &event);
        folded.noted |= control::control_event(native, &mut event, &mut folded.follows, resumable);
        folded.noted |= mode::mode_event(native, &event);
        folded.stray = (native.mode.take_stray_row())
            .or_else(|| opencode::declined_row(native, &event))
            .or(folded.stray);
        let (changed, ask) = status::status_event(native, &event);
        folded.noted |= changed;
        folded.usage_id = folded.usage_id.or(ask);
        for change in slash::commands_event(native, &mut event) {
            folded.changes.add(change);
        }
        let target = turns::target(&event).filter(|_| new);
        folded.todo |= native.todo.list.apply(&event);
        let waited = native.rows.steer_waits();
        for change in native.rows.apply(event) {
            folded.changes.add(change);
        }
        // Its note says that a message sent into the turn waits.
        let waits = native.rows.steer_waits();
        folded.noted |= waited != waits;
        // opencode answered after the turn's end: no turn comes with it.
        if native.opencode.is_some() && waited && !waits {
            native.composing.steering.no_turn_comes();
        }
        // Read after the rows, which know whether a message sent into the turn was read.
        let Some(target) = target else {
            continue;
        };
        if let Some(changes) = super::opencode::reads_on(native, &target, resumable) {
            changes.into_iter().for_each(|it| folded.changes.add(it));
        } else if !composer::next_turn_comes(native, &target) {
            native.composing.stream_turn(key, &target);
            folded.targets.push(target);
        } else {
            native.turn.sent_on();
        }
    }
    folded
}

impl super::NativeSessions {
    /// The record of what native session `key` ran (ADR 0352).
    pub(in crate::app::sessions::hosting) fn record(&self, key: SessionKey) -> Option<&Record> {
        self.map.get(&key).map(|native| &native.ran)
    }
}
