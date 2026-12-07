//! The text a worktree's removal would lose from its sessions' input boxes (ADR 0248): every
//! settled terminal session in the worktree, of the caller's space or another, whose input box
//! holds text, read from its screen as `sessions::send::box_draft` reads it. The person's
//! question shows it, and the removal goes on only while each box holds what the question
//! showed, or nothing.
//!
//! Must not depend on: key presses or how a frame is drawn. No word of a draft goes to an agent
//! or a log: only the question, whose label agents cannot read, and `?`, withheld, show it.

use std::path::Path;

use super::super::super::super::App;
use super::super::super::worktrees::{hosted_state, settled};
use super::super::space::in_place;
use crate::sessions::identity::SessionId;
use crate::sessions::send::box_draft;
use crate::sessions::tools::close::SCROLLED_BACK;
use crate::sessions::tools::remove::{DRAFT_CHANGED, Drafted, other_refuses};

/// The drafts a question showed, by session.
pub(in crate::app) type Shown = Vec<(SessionId, Vec<String>)>;

impl App {
    /// The settled terminal sessions in the worktree at `path`, of any space, whose input box
    /// holds text, with it. One that works or asks is not here: it keeps the worktree on its
    /// own (check 4, and `others_at`). A native session's composer is oso's, kept when it
    /// stops, so it is not here either.
    ///
    /// # Errors
    ///
    /// A settled session whose terminal is scrolled back: its input box cannot be read, so
    /// the removal is refused, naming it ([`SCROLLED_BACK`]).
    pub(in crate::app::sessions::tools) fn drafts_at(
        &self,
        path: &Path,
    ) -> Result<Vec<(SessionId, Drafted)>, String> {
        let spaces = self.watch.spaces();
        let mut drafts = Vec::new();
        for session in self.hosting.table.all() {
            if !session.runs() || !in_place(&session.directory, path) {
                continue;
            }
            if !settled(hosted_state(session, &self.watch)) {
                continue;
            }
            let space = (self.space_of_session(session))
                .and_then(|at| spaces.get(at))
                .map(|space| space.label().to_owned());
            if session
                .buffer
                .is_some_and(|buffer| self.scrolled_back(buffer))
            {
                let name = &session.name;
                return Err(other_refuses(name, space.as_deref(), SCROLLED_BACK));
            }
            let Some((rows, inks)) = session.buffer.and_then(|buffer| self.drawn_of(buffer)) else {
                continue;
            };
            let Some(rows) = box_draft(&rows, &inks) else {
                continue;
            };
            let drafted = Drafted {
                name: session.name.clone(),
                space,
                rows,
            };
            drafts.push((session.id.clone(), drafted));
        }
        Ok(drafts)
    }
}

/// What a question shows of `drafts`, to hold them to.
pub(super) fn shown(drafts: &[(SessionId, Drafted)]) -> Shown {
    (drafts.iter())
        .map(|(id, drafted)| (id.clone(), drafted.rows.clone()))
        .collect()
}

/// Whether each input box in a worktree `now` holds what the person's question `showed` of
/// it: a draft the question did not show, or showed otherwise, would be lost unasked. A box
/// emptied since loses nothing.
///
/// # Errors
///
/// [`DRAFT_CHANGED`], which says no word of a draft.
pub(super) fn still_drafted(
    showed: &[(SessionId, Vec<String>)],
    now: &[(SessionId, Drafted)],
) -> Result<(), String> {
    let asked = |(id, drafted): &(SessionId, Drafted)| {
        (showed.iter()).any(|(was, rows)| was == id && *rows == drafted.rows)
    };
    if now.iter().all(asked) {
        Ok(())
    } else {
        Err(DRAFT_CHANGED.into())
    }
}

#[cfg(test)]
mod tests {
    use super::still_drafted;
    use crate::sessions::identity::SessionId;
    use crate::sessions::tools::remove::{DRAFT_CHANGED, Drafted};

    #[test]
    fn a_draft_the_question_did_not_show_as_it_is_calls_the_removal_off() {
        let (one, two) = (
            SessionId::from_random([1; 16]),
            SessionId::from_random([2; 16]),
        );
        let now = |id: &SessionId, rows: &[&str]| {
            let drafted = Drafted {
                name: "w".into(),
                space: None,
                rows: rows.iter().map(|row| (*row).to_owned()).collect(),
            };
            (id.clone(), drafted)
        };
        let showed = [(one.clone(), vec!["fix it".to_owned()])];
        assert_eq!(still_drafted(&showed, &[now(&one, &["fix it"])]), Ok(()));
        // Emptied since: nothing is lost.
        assert_eq!(still_drafted(&showed, &[]), Ok(()));
        // Typed on since, or another session's box holds text now.
        let changed = still_drafted(&showed, &[now(&one, &["fix it now"])]);
        assert_eq!(changed, Err(DRAFT_CHANGED.to_owned()));
        assert!(still_drafted(&showed, &[now(&two, &["fix it"])]).is_err());
        // A removal no question showed a draft for, with one now.
        assert!(still_drafted(&[], &[now(&one, &["x"])]).is_err());
        assert!(!DRAFT_CHANGED.contains("fix"), "no word of a draft");
    }
}
