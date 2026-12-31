//! What a server or a run says of a line that a list shows (ADR 0368, step 7), or the condition of a
//! breakpoint there (ADR 0371), and where a list
//! puts it: on rows of their own right under the line.
//!
//! Must not depend on: the editor's state, or the host's threads or I/O.
//!
//! - A message is another program's text: a control character shows as U+FFFD, a long one is cut,
//!   and a line shows a few and counts the rest.
//! - Where messages go is said in [`under`] alone. No message is in a field, so none takes typing.

use std::collections::HashSet;
use std::sync::Arc;

use super::Writer;
use super::title::printable;
use crate::diagnostic::Severity;
use crate::project::MAX_ROW_BYTES;
use crate::syntax::Highlight;

/// The most messages a line shows.
const MESSAGES_SHOWN: usize = 5;

/// What is said of a line. A list holds one for each of its places at most, so at most
/// [`MAX_ROWS`](crate::project::MAX_ROWS). `Debug` says nothing of its text.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ListedMessage {
    severity: Severity,
    text: Box<str>,
}

impl std::fmt::Debug for ListedMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListedMessage")
            .field("severity", &self.severity)
            .finish_non_exhaustive()
    }
}

impl ListedMessage {
    /// The first line of `text`, cut past [`MAX_ROW_BYTES`]; `None` if it says nothing.
    pub fn new(severity: Severity, text: &str) -> Option<Self> {
        let line = text.trim().lines().next().unwrap_or_default().trim_end();
        let mut end = line.len().min(MAX_ROW_BYTES);
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        let mut text = printable(&line[..end]);
        if end < line.len() {
            text.push('…');
        }
        (!text.is_empty()).then(|| Self {
            severity,
            text: text.into(),
        })
    }

    fn face(&self) -> Highlight {
        match self.severity {
            Severity::Error => Highlight::ListedError,
            Severity::Warning => Highlight::ListedWarning,
            Severity::Information | Severity::Hint => Highlight::ListedInformation,
        }
    }
}

/// `messages`, each once, as a line keeps them. Linear in them: one line may have thousands.
pub(super) fn kept(messages: Vec<ListedMessage>) -> Arc<[ListedMessage]> {
    let mut seen = HashSet::with_capacity(messages.len());
    let first: Vec<bool> = messages
        .iter()
        .map(|message| seen.insert(message))
        .collect();
    drop(seen);
    (messages.into_iter().zip(first))
        .filter_map(|(message, first)| first.then_some(message))
        .collect()
}

/// Puts `messages` under the line that `out` is at the end of, from the column `from`: how many
/// rows they took.
pub(super) fn under(out: &mut Writer, messages: &[ListedMessage], from: usize) -> usize {
    let before = out.line;
    for message in messages.iter().take(MESSAGES_SHOWN) {
        out.push(&format!("\n{:from$}", ""), None);
        out.push(&message.text, Some(message.face()));
    }
    let more = messages.len().saturating_sub(MESSAGES_SHOWN);
    if more > 0 {
        out.push(
            &format!("\n{:from$}and {more} more", ""),
            Some(Highlight::GitDetail),
        );
    }
    out.line - before
}

#[cfg(test)]
mod tests;
