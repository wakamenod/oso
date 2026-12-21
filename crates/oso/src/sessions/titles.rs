//! The names Claude Code gave the sessions oso hosts, for the rows of the float `claude` opens
//! (ADR 0333): read from their transcripts by [`transcripts::titles`] on a short
//! `oso-session-titles` thread, one ask at a time, and shown as `session-adopt` shows a name.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; the caller gives an [`Order`] and
//! takes what was [`Found`] through the function it gives.

use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::PathBuf;
use std::thread;

use oso_core::editor::row_text;

use super::adopt::ANNOTATION_DOTS;
use super::identity::SessionId;
use super::transcripts::{self, Cache};
use super::worker::SessionKey;

/// The longest name a row shows, in bytes.
const MAX_SHOWN: usize = 96;

/// What the thread is asked: the sessions, each by its key, its conversation's id and its
/// directory.
#[derive(Debug)]
pub struct Order {
    /// What earlier asks read of the transcripts.
    pub cache: Cache,
    pub wanted: Vec<(SessionKey, SessionId, PathBuf)>,
}

/// What the thread found: each session's name, made safe to show, and the cache for the next
/// ask.
#[derive(Debug, Default)]
pub struct Found {
    pub titles: Vec<(SessionKey, Option<String>)>,
    pub cache: Cache,
}

/// Reads on a thread of its own and calls `send` with what it found: nothing, with an empty
/// cache, if the read panicked.
///
/// # Errors
///
/// If no thread starts: the order, with its cache, is dropped.
pub fn spawn(order: Order, send: impl FnOnce(Found) + Send + 'static) -> io::Result<()> {
    thread::Builder::new()
        .name("oso-session-titles".into())
        .spawn(move || {
            let found =
                panic::catch_unwind(AssertUnwindSafe(|| find(order))).unwrap_or_else(|_| {
                    log::warn!("reading the sessions' names panicked; reading none");
                    Found::default()
                });
            send(found);
        })
        .map(drop)
}

/// The names of the sessions `order` asks for, under the transcripts' directory.
fn find(order: Order) -> Found {
    let Order { mut cache, wanted } = order;
    let Some(projects) = transcripts::directory() else {
        return Found {
            titles: Vec::new(),
            cache,
        };
    };
    let keys: Vec<SessionKey> = wanted.iter().map(|(key, ..)| *key).collect();
    let asked = (wanted.into_iter())
        .map(|(_, id, directory)| (id, directory))
        .collect();
    let read = transcripts::titles(&projects, asked, &mut cache);
    let titles = (keys.into_iter().zip(read))
        .map(|(key, (_, title))| (key, title.as_deref().map(shown).filter(|t| !t.is_empty())))
        .collect();
    Found { titles, cache }
}

/// `title` as a row shows it: escaped, without the dots annotations are split by, and cut.
pub fn shown(title: &str) -> String {
    let mut shown = row_text(title.trim()).replace(ANNOTATION_DOTS, "");
    if shown.len() > MAX_SHOWN {
        shown.truncate(shown.floor_char_boundary(MAX_SHOWN));
        shown.push('…');
    }
    shown
}
