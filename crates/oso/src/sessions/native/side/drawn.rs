//! A native session's side questions as `*btw: NAME*` shows them (ADR 0239, "Where it shows"):
//! each exchange oldest first, the question as `/btw QUESTION`, the model's answer drawn as a
//! reply is in the transcript, the CLI's own text and oso's notes dim, and the question being
//! answered last, with how long it has waited.
//!
//! Must not depend on: the editor, the theme or the clock; the caller gives the instant.
//!
//! - The model's text goes through the transcript's reply drawing (`render`), so it is held to
//!   the same rules as a reply's: its marks hidden, and no line that passes for oso's own.
//! - Only oso's words are in the heading's face: a question is the person's, after `/btw `.

use std::ops::Range;
use std::path::Path;
use std::time::Instant;

use oso_core::syntax::Highlight;

use super::{ANSWER_WAIT, Exchange, Failure, Outcome, Side, Waiting};
use crate::sessions::native::render::render;
use crate::sessions::native::rows::{Kind, Row};

/// What stands before each question.
const ASKED: &str = "/btw ";
/// What stands before a note under a question, as before a reply's lines.
const INDENT: &str = "  ";
/// What the float says with nothing asked.
const NONE: &str = "No side questions yet: a asks one.";

/// The float's text and the looks over it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    pub text: String,
    pub looks: Vec<(Range<usize>, Highlight)>,
}

impl Drawn {
    /// Adds `text` in `look`, if any.
    fn put(&mut self, text: &str, look: Option<Highlight>) {
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(look) = look
            && !text.is_empty()
        {
            self.looks.push((start..self.text.len(), look));
        }
    }

    /// Adds `text` as a line of its own in `look`.
    fn line(&mut self, text: &str, look: Option<Highlight>) {
        self.put(text, look);
        self.put("\n", None);
    }

    /// Adds `text` as a note under a question, indented as a reply is, in `look`.
    fn note(&mut self, text: &str, look: Highlight) {
        self.put(INDENT, None);
        self.line(text, Some(look));
    }
}

/// Draws `side` at `now`, its replies `width` cells wide at most.
pub fn draw(side: &Side, now: Instant, width: usize) -> Drawn {
    let mut drawn = Drawn::default();
    if side.exchanges().len() == 0 && side.waiting().is_none() {
        drawn.line(NONE, Some(Highlight::SessionQuiet));
        return drawn;
    }
    for (at, exchange) in side.exchanges().enumerate() {
        if at > 0 {
            drawn.put("\n", None);
        }
        exchange_drawn(&mut drawn, exchange, width);
    }
    if let Some(waiting) = side.waiting() {
        if side.exchanges().len() > 0 {
            drawn.put("\n", None);
        }
        question(&mut drawn, &waiting.question);
        drawn.note(&waited(waiting, now), Highlight::SessionWorking);
    }
    drawn
}

/// The question, after `/btw ` in the heading's face.
fn question(drawn: &mut Drawn, text: &str) {
    drawn.put(ASKED, Some(Highlight::SessionHeading));
    drawn.line(text, None);
}

fn exchange_drawn(drawn: &mut Drawn, exchange: &Exchange, width: usize) {
    question(drawn, &exchange.question);
    match &exchange.outcome {
        Outcome::Answered {
            text,
            cut,
            fallback,
        } => {
            if let Some(fallback) = fallback {
                let said = format!(
                    "Answered by {} in place of {}",
                    fallback.fallback_model, fallback.original_model
                );
                drawn.note(&said, Highlight::SessionQuiet);
            }
            reply(drawn, text, *cut, width);
        }
        Outcome::Synthetic(text) => drawn.note(text.trim(), Highlight::SessionQuiet),
        Outcome::Failed(failure) => {
            let look = match failure {
                Failure::Cancelled => Highlight::SessionQuiet,
                _ => Highlight::SessionFailed,
            };
            drawn.note(&failed(failure), look);
        }
    }
}

/// The model's `text`, drawn as a reply is in the transcript.
fn reply(drawn: &mut Drawn, text: &str, cut: bool, width: usize) {
    let row = Row {
        kind: Kind::Reply {
            text: text.to_owned(),
            streaming: false,
            cut,
        },
        depth: 0,
        folded: false,
        gap: false,
        hidden: false,
        worked: None,
        unread: None,
    };
    let rendered = render(&row, Path::new(""), width);
    let start = drawn.text.len();
    drawn.text.push_str(&rendered.text);
    if !drawn.text.ends_with('\n') {
        drawn.text.push('\n');
    }
    let faces = rendered.faces.into_iter();
    drawn.looks.extend(
        faces.map(|(range, face)| (start + range.start..start + range.end, face.highlight())),
    );
}

/// What oso says of `failure`.
fn failed(failure: &Failure) -> String {
    match failure {
        Failure::Refused(why) => format!("Failed: {why}"),
        Failure::Unsupported => "This CLI does not answer side questions".to_owned(),
        Failure::NoAnswer => "No answer.".to_owned(),
        Failure::Cancelled => "Cancelled.".to_owned(),
        Failure::TimedOut => format!("Gave up after {} s.", ANSWER_WAIT.as_secs()),
        Failure::Ended => "The session's process ended before it answered.".to_owned(),
    }
}

/// How long `waiting` has waited at `now`, and what the API's retries say.
fn waited(waiting: &Waiting, now: Instant) -> String {
    let seconds = now.saturating_duration_since(waiting.since).as_secs();
    let count = |n: Option<u64>| n.map_or_else(|| "?".to_owned(), |n| n.to_string());
    match waiting.retry {
        Some((attempt, max)) => {
            format!("Retrying ({}/{}) · {seconds} s", count(attempt), count(max))
        }
        None => format!("waiting · {seconds} s"),
    }
}

#[cfg(test)]
mod tests;
