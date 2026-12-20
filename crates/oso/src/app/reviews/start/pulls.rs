//! The rows of `review-start`'s `p` while the space's pull requests are read (ADR 0322, as
//! amended): as its prompt opens, the reads that are due are asked for, and the prompt says so
//! until they come; each answer's rows go into the open list, what is typed and selected
//! staying; a read that gave nothing says why. Nothing here waits on `gh`: the reads are the
//! tree's (`sessions::watch::pane::pulls`), on the worktree jobs' threads.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::path::PathBuf;
use std::sync::Arc;

use oso_core::complete::Candidate;
use oso_core::minibuffer::{Kind, PromptId};

use super::super::super::App;
use super::rows::{PullRow, pull_rows};
use crate::app::sessions::PullsRead;
use crate::commands::review::{REVIEW_SPACE_PULLS_HISTORY, REVIEW_SPACE_PULLS_LIST};

/// What the prompt says while a read is on its way.
const READING: &str = "Reading from GitHub\u{2026}";

/// What a start's `p` shows of the record's reads.
#[derive(Debug, Default)]
pub(super) struct Reads {
    /// The prompt whose opening asked for the reads that were due.
    asked: Option<PromptId>,
    /// The record, or what its reads are at, moved since the rows were made.
    moved: bool,
    /// What the prompt was last told of the reads.
    said: Option<String>,
}

/// What to do with the prompt's message.
#[derive(Debug, PartialEq, Eq)]
enum Say {
    Nothing,
    /// Show the reads' line.
    Line,
    /// Take the reads' line away.
    Clear,
}

/// What to do once the reads' line is `line`, when it was `before` and the prompt shows `shown`.
/// That a read is on its way shows again once a key took it away; why one gave nothing shows
/// until the next key, as any message. Nothing is put over what a key said.
fn say(line: Option<&str>, before: Option<&str>, shown: Option<&str>) -> Say {
    let free = shown.is_none() || shown == before;
    match line {
        Some(line) if free && shown != Some(line) && (line == READING || before != Some(line)) => {
            Say::Line
        }
        None if shown.is_some() && shown == before => Say::Clear,
        _ => Say::Nothing,
    }
}

/// The list's rows for `pulls`: `NAME #N`, each with its state, branch and title.
pub(super) fn candidates(pulls: &[PullRow]) -> Arc<[Candidate]> {
    (pulls.iter())
        .map(|row| Candidate::new(row.text.as_str(), "", row.annotation.as_str()))
        .collect()
}

/// The line of the reads of `members`, each by its name with what its read is at: that one is on
/// its way, else why the first that gave nothing did, named when there are several.
fn line_of(members: &[(&str, Option<PullsRead>)]) -> Option<String> {
    if (members.iter()).any(|(_, read)| matches!(read, Some(PullsRead::Reading))) {
        return Some(READING.to_owned());
    }
    members.iter().find_map(|(name, read)| match read {
        Some(PullsRead::Failed(why)) if members.len() > 1 => {
            Some(format!("{name} not read: {why}"))
        }
        Some(PullsRead::Failed(why)) => Some(format!("Not read: {why}")),
        _ => None,
    })
}

impl App {
    /// The record of the spaces' pull requests, or what its reads are at, moved: an open start
    /// makes its rows again at the next sync.
    pub(in crate::app) fn start_pulls_moved(&mut self) {
        self.reviews.starting.reads.moved = true;
    }

    /// While `p`'s prompt is the innermost: asks for the reads that are due once, as it opens;
    /// gives it the rows that moved; and says what the reads are at.
    pub(super) fn sync_start_pulls(&mut self) {
        if !self.reviews.starting.begun || !self.start_on() {
            return;
        }
        let ours = |prompt: &&oso_core::minibuffer::Prompt| {
            let history = REVIEW_SPACE_PULLS_HISTORY;
            prompt.kind() == Kind::Complete { history }
        };
        let Some(prompt) = self.editor.prompt().filter(ours).map(|prompt| prompt.id()) else {
            return;
        };
        // An agent's doing starts no read: the person's next event asks.
        if self.reviews.starting.reads.asked != Some(prompt) && !self.gits.by_agent {
            self.reviews.starting.reads.asked = Some(prompt);
            let roots: Vec<PathBuf> = (self.reviews.starting.members.iter())
                .map(|(_, member)| member.root.clone())
                .collect();
            self.read_due_pulls(&roots);
        }
        if std::mem::take(&mut self.reviews.starting.reads.moved) {
            self.give_start_pulls(prompt);
        }
        self.say_start_reads(prompt);
    }

    /// Gives `prompt` the rows of the record as it is now, if they are others.
    fn give_start_pulls(&mut self, prompt: PromptId) {
        let Some(space) = self.reviews.starting.space.clone() else {
            return;
        };
        let named: Vec<(String, PathBuf)> = (self.reviews.starting.members.iter())
            .map(|(name, member)| (name.clone(), member.root.clone()))
            .collect();
        let rows = pull_rows(self.watch.pulls().of_space(&space), &named);
        if rows == self.reviews.starting.pulls {
            return;
        }
        let items = candidates(&rows);
        self.reviews.starting.pulls = rows;
        self.editor
            .set_listed(REVIEW_SPACE_PULLS_LIST, Arc::clone(&items));
        self.editor.give_rows(prompt, items, false);
        self.request_redraw();
    }

    /// Says in `prompt` what the reads of the start's repositories are at.
    fn say_start_reads(&mut self, prompt: PromptId) {
        let members: Vec<(&str, Option<PullsRead>)> = (self.reviews.starting.members.iter())
            .map(|(name, member)| (name.as_str(), self.pulls_read_of(&member.root)))
            .collect();
        let line = line_of(&members);
        let shown = self.editor.prompt().and_then(|prompt| prompt.message());
        let before = self.reviews.starting.reads.said.as_deref();
        match say(line.as_deref(), before, shown) {
            Say::Nothing => {}
            Say::Line => {
                self.editor.prompt_says(line.clone().unwrap_or_default());
                self.request_redraw();
            }
            Say::Clear => {
                // The same rows again: what it said of them goes.
                let items = candidates(&self.reviews.starting.pulls);
                self.editor.give_rows(prompt, items, false);
                self.request_redraw();
            }
        }
        self.reviews.starting.reads.said = line;
    }
}

#[cfg(test)]
mod tests {
    use super::{READING, Say, line_of, say};
    use crate::app::sessions::PullsRead;

    const FAILED: &str = "Not read: gh took more than 10 s";

    #[test]
    fn reading_shows_through_typing_and_goes_with_the_answer() {
        let reading = Some(READING);
        assert_eq!(say(reading, None, None), Say::Line);
        assert_eq!(say(reading, reading, reading), Say::Nothing);
        // A key took it away.
        assert_eq!(say(reading, reading, None), Say::Line);
        // What a key said stays until the next one.
        assert_eq!(say(reading, reading, Some("No match")), Say::Nothing);
        assert_eq!(say(None, reading, reading), Say::Clear);
        assert_eq!(say(None, reading, None), Say::Nothing);
        assert_eq!(say(None, reading, Some("No match")), Say::Nothing);
    }

    #[test]
    fn why_a_read_gave_nothing_takes_reading_s_place_until_the_next_key() {
        assert_eq!(say(Some(FAILED), Some(READING), Some(READING)), Say::Line);
        assert_eq!(say(Some(FAILED), Some(READING), None), Say::Line);
        assert_eq!(say(Some(FAILED), Some(FAILED), None), Say::Nothing);
        assert_eq!(say(Some(FAILED), None, None), Say::Line);
    }

    #[test]
    fn the_line_names_the_repository_only_among_several() {
        let failed = || Some(PullsRead::Failed("gh took more than 10 s".into()));
        assert_eq!(line_of(&[("front", None)]), None);
        assert_eq!(line_of(&[("front", failed())]).as_deref(), Some(FAILED));
        assert_eq!(
            line_of(&[("front", None), ("back", failed())]).as_deref(),
            Some("back not read: gh took more than 10 s")
        );
        assert_eq!(
            line_of(&[("front", failed()), ("back", Some(PullsRead::Reading))]).as_deref(),
            Some(READING)
        );
    }
}
