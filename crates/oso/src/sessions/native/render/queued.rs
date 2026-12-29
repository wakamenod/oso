//! The rows of a native session's queue (ADR 0165, step 2): a heading that says how many wait and
//! names the keys that work where the person is, and why none goes, if so; then each message's
//! first line, cut to the window, the one edited marked.
//!
//! Must not depend on: the app; it reads the queue's state, the keys as bound and where point is,
//! and writes text.

use std::fmt::Write as _;

use oso_core::minibuffer::{cells_of, cut_to};

use super::one_line;
use crate::sessions::native::queue::{Pause, Queue};
use crate::sessions::send::output::{outputs_of, parted};

/// Between the heading's parts.
const APART: &str = " · ";

/// What follows a message edited in its place; never cut.
const EDITING: &str = " (editing)";

/// The keys the queue's heading names, as bound now: `None` for one that is not, which it then
/// leaves out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueueKeys {
    /// To the queue's first row, from the composer or the transcript.
    pub go: Option<String>,
    /// The composer's send, which an empty composer's sends the next of a paused queue.
    pub send: Option<String>,
    /// On a queued row: takes the message back into the composer.
    pub take_back: Option<String>,
    /// On a queued row: edits it in its place.
    pub edit: Option<String>,
    /// On a queued row: drops it.
    pub drop: Option<String>,
    /// On a queued row: moves it up.
    pub up: Option<String>,
    /// On a queued row: moves it down.
    pub down: Option<String>,
}

impl QueueKeys {
    /// The keys of the bindings oso ships, as tests have them.
    #[cfg(test)]
    pub fn shipped() -> Self {
        let key = |key: &str| Some(key.to_owned());
        Self {
            go: key("C-c C-q"),
            send: key("C-c C-c"),
            take_back: key("RET"),
            edit: key("e"),
            drop: key("d"),
            up: key("M-<up>"),
            down: key("M-<down>"),
        }
    }

    /// The two moves as one: `M-<up>/<down>` when they differ only in the arrow.
    fn moves(&self) -> Option<String> {
        let (up, down) = (self.up.as_deref()?, self.down.as_deref()?);
        let same = (up.strip_suffix("<up>"))
            .zip(down.strip_suffix("<down>"))
            .filter(|(up, down)| up == down);
        Some(match same {
            Some(_) => format!("{up}/<down> moves"),
            None => format!("{up}/{down} moves"),
        })
    }
}

/// The queue's rows, for rows `width` cells wide (none cut at 0), with point `on_rows`, on the
/// heading or a message's row of the selected window, or elsewhere; nothing while none waits.
/// What of the heading does not fit is left out whole from its end; a message is cut, its
/// `(editing)` kept.
pub fn queue_rows(queue: &Queue, keys: &QueueKeys, on_rows: bool, width: usize) -> String {
    let mut text = String::new();
    let count = queue.waiting().len();
    if count == 0 {
        return text;
    }
    let mut parts = vec![format!("Queued ({count})")];
    if on_rows {
        let said =
            |key: &Option<String>, does: &str| key.as_ref().map(|key| format!("{key} {does}"));
        parts.extend(said(&keys.take_back, "takes back"));
        parts.extend(said(&keys.edit, "edits"));
        parts.extend(said(&keys.drop, "drops"));
        parts.extend(keys.moves().filter(|_| count > 1));
    } else {
        parts.extend(match queue.paused() {
            None => None,
            Some(Pause::Held) => Some(match &keys.send {
                Some(send) => format!("paused, an empty {send} sends the next"),
                None => "paused".to_owned(),
            }),
            Some(Pause::Ended) => Some("the session stopped".to_owned()),
        });
        parts.extend(keys.go.as_ref().map(|go| format!("{go} goes there")));
    }
    while parts.len() > 1 && width > 0 && cells_of(&parts.join(APART)) > width {
        parts.pop();
    }
    let _ = writeln!(text, "{}", parts.join(APART));
    for (at, queued) in queue.waiting().enumerate() {
        // Of a command's output sent alone, what it is of (ADR 0374).
        let alone = (parted(&queued.message.text)).filter(|(wrote, _)| wrote.is_empty());
        let of = alone.map(|(_, outputs)| outputs_of(outputs));
        let first = queued.message.text.lines().next().unwrap_or("");
        let mut shown = one_line(of.as_deref().unwrap_or(first));
        if of.is_none()
            && first.len() < queued.message.text.trim_end().len()
            && !shown.ends_with('…')
        {
            shown.push('…');
        }
        let editing = if queue.editing() == Some(queued.id) {
            EDITING
        } else {
            ""
        };
        let number = format!("  {}. ", at + 1);
        let room = match width {
            0 => usize::MAX,
            width => width.saturating_sub(cells_of(&number) + cells_of(editing)),
        };
        let (kept, cut) = cut_to(&shown, room);
        // A line cut already ends in its own `…`.
        let cut = if kept.ends_with('…') { "" } else { cut };
        let _ = writeln!(text, "{number}{kept}{cut}{editing}");
    }
    text
}
