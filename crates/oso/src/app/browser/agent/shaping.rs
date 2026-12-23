//! What an agent's read of a page becomes (ADR 0206, B6a; ADR 0276): the text script's and the
//! tree's answers shaped on a thread of their own into the page's text, its tree and views, or
//! what `find` or `section` gives (`finding`); and the fenced part of it a reply carries.
//!
//! Must not depend on: the app's state; this shapes what a reading hands it.
//!
//! - Every part is a site's text, fenced with a word of oso's, at most the bytes the call
//!   asked: the text by bytes, rows whole.
//! - What `find` and `section` give is shaped for one call and kept for none; their tree's refs
//!   are kept for the document as every tree's are.

use std::sync::mpsc::Sender;
use std::time::Instant;

use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use super::super::super::{UserEvent, Waker};
use super::super::Told;
use super::super::text::{Read as TextRead, agent_text, frame_text};
use super::framed::Gave;
use super::views::{self, Refs};
use super::{fence, finding, tree};
use crate::channel::protocol::browser::{Ask, View, What};
use crate::channel::{Connection, Reply};

/// What a read reads of a page: its text, its tree, or both, as `find` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Kind {
    Text,
    Tree,
    Both,
}

impl Kind {
    /// What is read for `what`: the text for its view, the tree for every other view and a
    /// section, and both for `find`, which looks in the text and the elements.
    pub(super) fn of(what: &What) -> Self {
        match what {
            What::View(View::Text) => Self::Text,
            What::View(_) | What::Section(_) => Self::Tree,
            What::Find(_) => Self::Both,
        }
    }
}

/// A page's text, its tree, or what `find` or `section` gave, with the refs its tree gave.
#[derive(Debug)]
pub(super) enum Body {
    Text(String),
    Tree(tree::Tree),
    Found(String, Refs),
}

impl Body {
    /// The refs its tree gave, taken, if it read one.
    pub(super) fn take_refs(&mut self) -> Option<Refs> {
        match self {
            Self::Text(_) => None,
            Self::Tree(tree) => Some(std::mem::take(&mut tree.refs)),
            Self::Found(_, refs) => Some(std::mem::take(refs)),
        }
    }
}

/// What a reading hands its thread: whose reply it is, and what the page's answers are read as.
pub(super) struct Shaping {
    pub(super) buffer: BufferId,
    pub(super) ask: Ask,
    pub(super) offset: usize,
    pub(super) inside: Option<(Value, Instant)>,
    pub(super) document: u64,
    pub(super) refs: Refs,
    pub(super) word: String,
    pub(super) address: String,
    pub(super) title: String,
    pub(super) reply: Sender<Reply>,
    pub(super) lent: bool,
    /// The agent that reads the page, if it holds it, and what was read of its frames.
    pub(super) held: Option<Connection>,
    pub(super) frames: Gave,
}

/// What a reading thread made of a page's answers, with the reading's reply.
pub struct Done {
    pub(super) buffer: BufferId,
    pub(super) ask: Ask,
    pub(super) offset: usize,
    pub(super) inside: Option<(Value, Instant)>,
    pub(super) document: u64,
    pub(super) address: String,
    pub(super) title: String,
    pub(super) reply: Sender<Reply>,
    pub(super) held: Option<Connection>,
    pub(super) body: Result<Body, &'static str>,
}

impl std::fmt::Debug for Done {
    /// What it read only: the rest is a site's, and the agent's words.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Done")
            .field("read", &name_of(&self.ask))
            .finish_non_exhaustive()
    }
}

/// Shapes `text`, the text script's answer, and `tree`, the tree's, as `shaping` asks, on a
/// thread of its own, which tells the UI thread.
pub(super) fn shape_off_thread(
    waker: &Waker,
    shaping: Shaping,
    text: Option<Vec<u8>>,
    tree: Option<Vec<u8>>,
) {
    let sender = waker.clone();
    let spawned = std::thread::Builder::new()
        .name("oso-agent-read".into())
        .spawn(move || {
            let body = body_of(&shaping, text.as_deref(), tree.as_deref());
            let Shaping {
                buffer,
                ask,
                offset,
                inside,
                document,
                address,
                title,
                reply,
                held,
                ..
            } = shaping;
            let done = Done {
                buffer,
                ask,
                offset,
                inside,
                document,
                address,
                title,
                reply,
                held,
                body,
            };
            sender.send(UserEvent::Browser(Told::AgentRead(Box::new(done))));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to read an agent's page: {error}");
    }
}

/// The body the answers `text` and `tree` give, as `shaping` asks.
fn body_of(
    shaping: &Shaping,
    text: Option<&[u8]>,
    tree: Option<&[u8]>,
) -> Result<Body, &'static str> {
    let unread = "the page could not be read";
    let text = match text {
        Some(bytes) => {
            let read = TextRead {
                nonce: &shaping.word,
                title: &shaping.title,
                address: &shaping.address,
            };
            let mut text = agent_text(bytes, &read)?;
            for held in &shaping.frames.read {
                let host = &held.frame.host;
                let inside = (held.text.as_ref())
                    .and_then(|bytes| frame_text(bytes, &shaping.word, host).ok());
                text.push('\n');
                text.push_str(&inside.unwrap_or_else(|| frame_unread(host, false)));
            }
            for (host, unlent) in &shaping.frames.left {
                text.push('\n');
                text.push_str(&frame_unread(host, *unlent));
            }
            Some(text)
        }
        None => None,
    };
    let tree = match tree {
        Some(bytes) => {
            let given = (shaping.lent, shaping.refs.clone());
            Some(tree::read_all(bytes, &shaping.frames, given)?)
        }
        None => None,
    };
    match (&shaping.ask.what, text, tree) {
        (What::Find(words), Some(text), Some(tree)) => {
            let found = finding::find(words, &text, &views::named_elements(&tree.entries));
            Ok(Body::Found(found, tree.refs))
        }
        (What::Section(heading), _, Some(tree)) => {
            let found = finding::section(heading, &tree.entries, &tree.outline);
            Ok(Body::Found(found, tree.refs))
        }
        (What::View(_), Some(text), None) => Ok(Body::Text(text)),
        (What::View(_), None, Some(mut tree)) => {
            // Kept for later parts, it needs its rows, not what they were made of.
            tree.entries = Vec::new();
            Ok(Body::Tree(tree))
        }
        _ => Err(unread),
    }
}

/// What a page's text says of a frame at `host` that was not read, as it is `unlent` or did not
/// answer.
fn frame_unread(host: &str, unlent: bool) -> String {
    if unlent {
        format!("[Frame at {host}: not lent to you, so not read]\n")
    } else {
        format!("[Frame at {host}: not read; read the page again]\n")
    }
}

/// The fenced part of `body` that `ask` asks for from `offset`, the rows of its view if it has
/// rows, and the offset of the next part, if there is one.
pub(super) fn part(
    body: &Body,
    ask: &Ask,
    offset: usize,
) -> (String, Option<usize>, Option<usize>) {
    let word = fence::word();
    match (body, &ask.what) {
        (Body::Text(text), _) => {
            let (part, next) = fence::part(text, offset, ask.limit);
            (fence::fenced("page text", &word, part), None, next)
        }
        (Body::Found(found, _), what) => {
            let said = match what {
                What::Section(_) => "page section",
                _ => "page find",
            };
            let (part, next) = fence::part(found, offset, ask.limit);
            (fence::fenced(said, &word, part), None, next)
        }
        (Body::Tree(tree), what) => {
            let (said, rows) = match what {
                What::View(View::Elements) => ("page elements", &tree.elements),
                What::View(View::Outline) => ("page outline", &tree.outline),
                _ => ("page tree", &tree.rows),
            };
            let (part, next) = rows_from(rows, offset, ask.limit);
            (fence::fenced(said, &word, &part), Some(rows.len()), next)
        }
    }
}

/// The name of what `ask` reads, as a reply's `view` says it and its field is named.
pub(super) fn name_of(ask: &Ask) -> &'static str {
    match &ask.what {
        What::View(view) => view.name(),
        What::Find(_) => "find",
        What::Section(_) => "section",
    }
}

/// Tells `reply` why a read could not be made: as the read's error, or, inside a call's reply,
/// beside the call's own fields as `unread`.
pub(super) fn unread(reply: Sender<Reply>, inside: Option<(Value, Instant)>, why: &str) {
    let answer = match inside {
        Some((mut fields, _)) => {
            fields["unread"] = json!(why);
            Ok(fields)
        }
        None => Err(why.into()),
    };
    let _ = reply.send(answer);
}

/// The rows of `rows` from `offset`, one a line, of at most `limit` bytes in all but never none
/// while some are left, and the offset of the next, if there are more.
fn rows_from(rows: &[String], offset: usize, limit: usize) -> (String, Option<usize>) {
    let mut out = String::new();
    for (at, row) in rows.iter().enumerate().skip(offset) {
        if !out.is_empty() && out.len() + row.len() + 1 > limit {
            return (out, Some(at));
        }
        out.push_str(row);
        out.push('\n');
    }
    (out, None)
}

#[cfg(test)]
mod tests {
    use super::rows_from;

    #[test]
    fn rows_come_in_parts_of_whole_rows() {
        let rows: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert_eq!(rows_from(&rows, 0, 8), ("a\nb\nc\n".into(), None));
        assert_eq!(rows_from(&rows, 0, 4), ("a\nb\n".into(), Some(2)));
        assert_eq!(rows_from(&rows, 2, 8), ("c\n".into(), None));
        assert_eq!(rows_from(&rows, 9, 8), (String::new(), None));
        let long = vec!["x".repeat(100); 2];
        let (first, next) = rows_from(&long, 0, 50);
        assert_eq!((first.len(), next), (101, Some(1)));
    }
}
