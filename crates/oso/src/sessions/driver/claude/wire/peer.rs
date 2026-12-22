//! A message from another session (ADR 0200, "A message from another session, as amended"):
//! what the CLI marks as one, by the `origin` it gives the line, `{"kind": "peer", "name": …,
//! "body": …}` (measured, CLI 2.1.332), never by what the message's text says.
//!
//! Must not depend on: `rows`, threads or the UI; plain functions over a parsed `origin`.
//!
//! - Only a line's own `origin` makes it one: the same words in a tool's result, a file or the
//!   person's message are theirs, and never start a turn.
//! - What it says is the `body` the CLI gives, without the wrapper and the warning it adds for
//!   the model. With no `body`, the wrapper is taken off the text only where the text has
//!   exactly its form; otherwise the text is shown whole.
//! - Its `name` is the one the sending session chose for itself: a label, cut to
//!   [`MAX_NAME`](super::MAX_NAME), and shown escaped.

use serde_json::{Map, Value};

use super::{capped, string};
use crate::sessions::driver::event::MAX_TEXT;

/// What the CLI puts before a message from another session that starts a turn.
const SENT: &str = "Another Claude session sent a message:\n";
/// How the wrapper of the message's words starts, and how it ends.
const OPEN: &str = "<cross-session-message";
const CLOSE: &str = "\n</cross-session-message>";

/// A message from another session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peer {
    /// The name the sending session gave itself, if it gave one.
    pub from: Option<String>,
    /// What it says, cut to [`MAX_TEXT`].
    pub body: String,
}

/// The message from another session that `origin`, a line's `origin`, says the line is, `text`
/// the line's text if it has any: none unless its `kind` is `peer`.
pub(crate) fn of(origin: Option<&Value>, text: Option<&str>) -> Option<Peer> {
    let origin = origin?.as_object()?;
    if origin.get("kind").and_then(Value::as_str) != Some("peer") {
        return None;
    }
    Some(read(Some(origin), text))
}

/// What a message from another session says by its text alone, as one whose line has no
/// `origin` to say it: `text`, the wrapper taken off where it has exactly its form.
pub(crate) fn from_text(text: &str) -> Peer {
    read(None, Some(text))
}

/// What `origin`, of a message from another session, says, `text` its line's text if any.
fn read(origin: Option<&Map<String, Value>>, text: Option<&str>) -> Peer {
    let from = origin
        .map(|origin| string(origin, "name"))
        .filter(|name| !name.trim().is_empty());
    let body = match origin.and_then(|origin| origin.get("body")?.as_str()) {
        Some(body) => body,
        None => text.map_or("", |text| unwrapped(text).unwrap_or(text)),
    };
    Peer {
        from,
        body: capped(body, MAX_TEXT).0.to_owned(),
    }
}

/// The words of `text`, a message from another session as the CLI hands it to the model, if it
/// has exactly that form: `SENT`, or nothing, then the wrapper's first line, the words, its
/// last, and nothing or a blank line and what follows it, the CLI's warning. Only a line the
/// CLI marks as from another session is read so.
fn unwrapped(text: &str) -> Option<&str> {
    let wrapped = text.strip_prefix(SENT).unwrap_or(text);
    let rest = wrapped.strip_prefix(OPEN)?;
    let (attributes, words) = rest.split_once('\n')?;
    if !attributes.ends_with('>') || attributes.contains('<') {
        return None;
    }
    let end = words.rfind(CLOSE)?;
    let after = &words[end + CLOSE.len()..];
    (after.is_empty() || after.starts_with("\n\n")).then(|| &words[..end])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const WRAPPED: &str = "Another Claude session sent a message:\n<cross-session-message \
        from=\"uds:/tmp/cc-socks/1.sock\" from-name=\"probe\" from-mode=\"prompting\">\nLine \
        one.\nLine two.\n</cross-session-message>\n\nThis came from another Claude session.";

    #[test]
    fn only_a_peer_origin_is_one() {
        for origin in [
            None,
            Some(json!(null)),
            Some(json!("peer")),
            Some(json!({"kind": "human"})),
            Some(json!({"kind": "PEER", "body": "x"})),
        ] {
            assert_eq!(of(origin.as_ref(), Some(WRAPPED)), None, "{origin:?}");
        }
    }

    #[test]
    fn its_body_and_name_are_the_origins() {
        let origin = json!({"kind": "peer", "name": "cef-probe", "body": "Hi.\nMore."});
        assert_eq!(
            of(Some(&origin), Some(WRAPPED)),
            Some(Peer {
                from: Some("cef-probe".into()),
                body: "Hi.\nMore.".into(),
            })
        );
    }

    #[test]
    fn with_no_body_the_wrapper_is_taken_off_only_in_its_form() {
        let peer = |text| of(Some(&json!({"kind": "peer"})), Some(text)).unwrap().body;
        assert_eq!(peer(WRAPPED), "Line one.\nLine two.");
        // As one comes while a turn runs: the wrapper alone.
        let bare = "<cross-session-message from=\"a\">\nMid.\n</cross-session-message>";
        assert_eq!(peer(bare), "Mid.");
        for other in [
            "plain words",
            "<cross-session-message from=\"a\">\nno end",
            "<cross-session-message from=\"a\">\nwords\n</cross-session-message>tail",
            "<cross-session-message <b>\nwords\n</cross-session-message>",
            "",
        ] {
            assert_eq!(peer(other), other);
        }
        assert_eq!(of(Some(&json!({"kind": "peer"})), None).unwrap().body, "");
    }

    #[test]
    fn a_blank_name_is_none_and_a_long_one_is_cut() {
        let peer = |name: &str| {
            of(
                Some(&json!({"kind": "peer", "name": name, "body": ""})),
                None,
            )
            .unwrap()
            .from
        };
        assert_eq!(peer("  "), None);
        assert!(peer(&"n".repeat(10_000)).unwrap().len() <= super::super::MAX_NAME + 4);
    }
}
