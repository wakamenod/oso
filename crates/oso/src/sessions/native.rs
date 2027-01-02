//! Native sessions (ADR 0165): the person's own `claude -p` with stream-json in and out, shown
//! as oso rows instead of a terminal. This is step 1's pure part: what a line of the stream
//! says, the rows a session's buffer shows, and the state the stream gives. Nothing here
//! starts a process, reads a file or touches the UI.
//!
//! Must not depend on: `app`, `dispatch`, threads or the clock; plain functions and values
//! over the lines a caller gives.
//!
//! - `rows`: the events folded into a session's rows, and what changed with each event.
//! - `render`: a row as text and faces, folded or unfolded, as ADR 0130 has them, and
//!   `placed`: where each row is in the buffer.
//! - `point`: what the buffer's keys find at point: a row's call, the row a move goes to, a
//!   reply's Markdown and a call's whole result.
//! - `turns`: what an event says of the session's state; `compacting`: a compaction under way,
//!   since when, and its line.
//! - `doing`: what the session does now, in the words of the row above its composer (ADR 0327)
//!   and in the one its row of `*Spaces*` says (ADR 0306).
//! - `plan`: a plan's text drawn whole, and what of it was read (ADR 0353).
//! - `request`: a request's block, the line of its keys and what of it was read (ADR 0182); a
//!   change in it is compared until the time the caller gives.
//! - `asks`: the permission requests of the sessions' bridges, from their coming to their
//!   answer (step 2), at the times the caller gives.
//! - `stand_in`: whether a space's orchestrator may allow a worker's request, and how much of it
//!   it is shown (ADR 0186).
//! - `queue`: the messages the person sent while a turn ran, held until the session is idle
//!   (step 2).
//! - `letters`: the one message of another agent's that waits for a worker on opencode (ADR 0370).
//! - `slash`: the slash commands a session's CLI offers, which run, and which are refused
//!   (step 2d).
//! - `control`: whether a session's CLI speaks the control layer, for which requests, and
//!   which request an answer is to; `interrupt`: an interrupt from its request to its
//!   fallback, a signal and a resume (step 2c).
//! - `shown`: a reply's Markdown as it is drawn, its marks hidden, a line at a time; `links`:
//!   the address or the path written at a column of a reply's line, which `RET` opens (ADR
//!   0198).
//! - `markdown`: which replies are highlighted as Markdown, and their runs on their row
//!   (step 2, part 2g).
//! - `status`: the status line, model, mode, context, cost and rate limit (part 3a); `usage`:
//!   its `get_usage` request, once a process on tier 2.
//! - `suggest`: which prompt suggestion is kept; `recap`: the recap of a turn
//!   that ended out of sight (part 3f).
//! - `mode`: the permission mode the CLI says, and the person's switch of it, from its request
//!   to its fallback, a resume in the new mode (part 3b).
//! - `todo`: the session's to-do list from its to-do tools' results, and the strip that
//!   shows it (step 3, part 3e).
//! - `choice`: the model and effort level the person chose with `/model` and `/effort`, once
//!   the CLI says it took them (part 3c).
//! - `switch`: `session-switch-mode`'s rules, and where each switch between native and the
//!   TUI is, from the end of one mode's process to the other's start (part 4d).
//! - `remote`: where Remote Control is in a session's process, and which messages came another
//!   way than oso's standard input (ADR 0181).
//! - `past`: which lines of a session's transcript its earlier turns show, and what is left
//!   out (step 5).
//! - `side`: the side questions asked beside the conversation, from `/btw` to their answer, and
//!   the exchanges sent back with the next (ADR 0239).
//! - `ending`: what a turn's end says for a worker's wake: how it ended, its time and own cost,
//!   and to whom it sent a `SendMessage` (ADR 0302).
//! - `notice`: the block of what the session told the person (ADR 0393).

pub mod asks;
pub mod attaches;
pub mod choice;
pub mod compacting;
pub mod control;
pub mod described;
pub mod doing;
pub mod ending;
pub mod footer;
pub mod interrupt;
pub mod letters;
pub mod links;
pub mod markdown;
pub mod marks;
pub mod mode;
pub mod notice;
pub mod options;
pub mod past;
pub mod placed;
pub mod plan;
pub mod point;
pub mod queue;
pub mod recap;
pub mod remote;
pub mod render;
pub mod request;
pub mod rows;
pub mod sends;
pub mod shown;
pub mod side;
pub mod slash;
pub mod stand_in;
pub mod status;
pub mod steering;
pub mod suggest;
pub mod switch;
pub mod tail;
pub mod todo;
pub mod turns;
pub mod usage;
pub mod when;

#[cfg(test)]
pub(crate) mod fuzz_tests;
#[cfg(test)]
mod tests;

/// Cuts `text` to at most `max` bytes, at a character's start.
pub(crate) fn capped(text: &str, max: usize) -> (&str, bool) {
    if text.len() <= max {
        return (text, false);
    }
    (&text[..text.floor_char_boundary(max)], true)
}
