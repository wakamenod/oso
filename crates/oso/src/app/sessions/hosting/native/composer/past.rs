//! A native session's composer and the history of what the person sent (ADR 0165, step 2,
//! "History"): what goes into it, and `M-p` and `M-n` over it. Its rules are
//! `sessions::prompt_history`'s, and `native/prompt_history.rs` holds it.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - A walk keeps the draft it started from, which `M-n` past the newest gives back. It ends
//!   there, and as the composer's text changes another way: the next step then starts a walk
//!   from that text, so that nothing written or put in meanwhile is lost.
//! - A walk that starts from a draft that begins with `!` goes through shell commands only (ADR 0374).
//! - A composer a yank turned secret takes no part: no draft of it is kept.

use std::sync::Arc;

use oso_core::buffer::{Buffer, BufferId, Replacement};

use super::composed::{refuses, too_much};
use crate::app::App;
use crate::sessions::native::queue::MAX_MESSAGE;
use crate::sessions::prompt_history::Step;
use crate::sessions::send::shell::command;
use crate::sessions::worker::SessionKey;

/// Where `M-p` is: when the message shown was sent, the composer and its revision as it was put
/// in, and the draft the walk started from.
pub(super) struct Walk {
    shown: u64,
    buffer: BufferId,
    revision: u64,
    draft: String,
    /// It goes through shell commands only.
    commands: bool,
}

impl std::fmt::Debug for Walk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Walk").finish_non_exhaustive()
    }
}

impl App {
    /// The person sent `text` from native session `key`'s composer, now or queued: the
    /// composer is empty, `text` goes first in the history, and a walk there ends.
    pub(in super::super) fn sent_from_composer(&mut self, key: SessionKey, text: &str) {
        self.set_composer_text(key, "");
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.walk = None;
        }
        self.note_prompt(text);
    }

    /// Native session `key`'s composer, if it may take the person's past words.
    fn composer_for_past(&mut self, key: SessionKey) -> Result<BufferId, String> {
        let id = (self.composer(key)).ok_or_else(|| "The session has no composer".to_owned())?;
        let buffer = (self.editor.buffer(id)).ok_or_else(|| "The composer is gone".to_owned())?;
        refuses(buffer).map(|()| id)
    }

    /// `M-p` and `M-n`: the message sent `count` before the one shown, after if negative, in
    /// any native session; past the newest, the draft the walk started from. `M-n` in an empty
    /// composer that walks nowhere puts the suggestion in (part 3f).
    pub(super) fn composer_history(&mut self, key: SessionKey, count: isize) {
        let from = self.walks(key);
        if count < 0 && from.is_none() && self.take_suggestion(key) {
            return;
        }
        if let Err(why) = self.walk(key, from, count) {
            self.editor.message(why);
        }
    }

    /// When the message native session `key`'s walk shows was sent, if it walks and the composer
    /// holds it as it was put in; a walk whose composer changed since ends.
    fn walks(&mut self, key: SessionKey) -> Option<u64> {
        let walk = &mut self.hosting.natives.map.get_mut(&key)?.composing.walk;
        let at = walk.as_ref()?;
        let now = self.editor.buffer(at.buffer).map(Buffer::revision);
        if now != Some(at.revision) {
            *walk = None;
        }
        walk.as_ref().map(|walk| walk.shown)
    }

    /// A step of the walk of native session `key`, which is at `from`; or why none.
    fn walk(&mut self, key: SessionKey, from: Option<u64>, count: isize) -> Result<(), String> {
        let id = self.composer_for_past(key)?;
        if self.hosting.natives.prompts.is_empty() && from.is_none() {
            return Err("Nothing sent yet".to_owned());
        }
        let walk = (self.hosting.natives.map.get(&key)).and_then(|n| n.composing.walk.as_ref());
        let commands = match walk {
            Some(walk) => walk.commands,
            None => (self.editor.buffer(id)).is_some_and(|draft| {
                (draft.text().chunks().next()).is_some_and(|text| command(text).is_some())
            }),
        };
        let only = |text: &str| !commands || command(text).is_some();
        let to = match self.hosting.natives.prompts.step(from, count, only) {
            Step::Entry(entry) => Some((entry.sent, Arc::clone(&entry.text))),
            Step::Start if commands && from.is_none() && count > 0 => {
                return Err("No shell command sent yet".to_owned());
            }
            Step::Start => None,
        };
        let walk = (self.hosting.natives.map.get_mut(&key)).and_then(|n| n.composing.walk.take());
        let Some((shown, text)) = to else {
            if let Some(Walk { draft, .. }) = walk {
                self.set_composer_text(key, &draft);
            }
            return Ok(());
        };
        let draft = match walk {
            Some(walk) => walk.draft,
            None => {
                let draft = self.editor.buffer(id).map(Buffer::text);
                // Measured before it is copied.
                if draft.is_some_and(|draft| draft.len() > MAX_MESSAGE) {
                    return Err("The message is over 64 KiB: it would not be kept".to_owned());
                }
                draft.map(ToString::to_string).unwrap_or_default()
            }
        };
        self.set_composer_text(key, &text);
        let revision = self.editor.buffer(id).map_or(0, Buffer::revision);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.walk = Some(Walk {
                shown,
                buffer: id,
                revision,
                draft,
                commands,
            });
        }
        Ok(())
    }

    /// `C-c C-r`: the past prompt chosen goes into native session `key`'s composer at point,
    /// as it was sent, not sent: it is the person's own words, as a yank's are.
    pub(super) fn put_past_prompt(&mut self, key: SessionKey) {
        let put = match self.editor.take_past_prompt() {
            Some(text) => self.put_past(key, &text),
            None => Err("Nothing was put in".to_owned()),
        };
        if let Err(why) = put {
            self.editor.message(why);
        }
    }

    /// Puts `text` in native session `key`'s composer at point, or says why not.
    fn put_past(&mut self, key: SessionKey, text: &str) -> Result<(), String> {
        let id = self.composer_for_past(key)?;
        if self.editor.current().0.buffer() != id {
            return Err("Nothing was put in".to_owned());
        }
        let len = (self.editor.buffer(id)).map_or(0, |buffer| buffer.text().len());
        if len.saturating_add(text.len()) > MAX_MESSAGE {
            return Err(too_much());
        }
        let at = self.editor.current().0.selections.primary().cursor;
        let edit = Replacement {
            range: at..at,
            text,
        };
        (self.editor.apply_edits(id, &[edit])).map_err(|_| "Nothing was put in".to_owned())?;
        let selections = &mut self.editor.current_mut().0.selections;
        selections.keep_primary();
        selections.move_primary(at + text.len());
        self.editor.refill_wraps();
        self.editor.follow_cursor();
        Ok(())
    }
}
