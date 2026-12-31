//! Which starts are in no space (ADR 0194, "Sessions started while spaces are off, as amended"):
//! said as the start is asked for, not once it is ready, so that a switch of spaces in between
//! changes nothing; and kept until the session is in the table. And no space in front, where such
//! a session shows.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk.

use std::path::Path;

use crate::app::App;
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::spaces::belongs::Belongs;
use crate::sessions::spaces::{Refused, SpaceId};
use crate::sessions::worker::SessionKey;

/// Where a new session belongs. `own` is the space whose own directory it runs in, `plain` whether
/// the plain side's windows are in front, as spaces are off or the person went there, `source`
/// where the session belongs that started it, for an agent's start, or whose conversation it
/// copies.
///
/// - In a space's own directory it is that space's: with none, it would reach what no session
///   there may (ADR 0136, step 4).
/// - What an agent starts, and a copy, is in no space if its source is.
/// - Else what the person starts there is in no space.
fn belongs(
    own: Option<SpaceId>,
    by_person: bool,
    plain: bool,
    source: Option<&Belongs>,
) -> Belongs {
    if let Some(own) = own {
        return Belongs::In(own);
    }
    if source.is_some_and(Belongs::is_none) || (by_person && plain) {
        return Belongs::NoSpace;
    }
    Belongs::NotPlaced
}

impl App {
    /// Where a session about to start in `directory` belongs, as the person or agent asks now.
    pub(in crate::app) fn start_belongs(
        &self,
        origin: Origin,
        source: Option<&SessionId>,
        directory: &Path,
    ) -> Belongs {
        let spaces = self.watch.spaces();
        let own = (self.space_at_directory(directory))
            .and_then(|at| spaces.stored(at))
            .map(|stored| stored.id.clone());
        let source = source
            .and_then(|id| self.hosting.table.iter().find(|session| session.id == *id))
            .map(|session| &session.space);
        belongs(
            own,
            origin == Origin::Person,
            spaces.plain_in_front(),
            source,
        )
    }

    /// Puts no space in front, with the windows of spaces off (ADR 0194), as a session in none
    /// shows there. Nothing while spaces are off, or when it is so already.
    pub(in crate::app) fn enter_no_space(&mut self) {
        if self.watch.spaces().plain_in_front() {
            return;
        }
        self.keep_review_layout_state();
        self.note_space_left();
        let scratch = super::scratch(&mut self.editor);
        if self
            .watch
            .spaces_mut()
            .enter_none(&mut self.editor, scratch)
            == Err(Refused)
        {
            self.editor.message("Close the prompt first");
        }
        self.sessions_touched();
    }

    /// Session `key`, just started, belongs where its start said.
    pub(super) fn takes_its_place(&mut self, key: SessionKey) {
        let Some(belongs) = self.hosting.spaces.belongs.remove(&key) else {
            return;
        };
        if let Some(session) = self.hosting.table.get_mut(key)
            && belongs.is_placed()
        {
            session.space = belongs;
            self.hosting.unsaved = true;
            self.sessions_touched();
        }
    }

    /// Makes the windows of spaces off where they were never in front, for the agent of a session
    /// in no space (ADR 0292).
    pub(in crate::app) fn ready_plain_windows(&mut self) {
        let scratch = super::scratch(&mut self.editor);
        (self.watch.spaces_mut()).ready_plain(&mut self.editor, scratch);
    }
}

#[cfg(test)]
mod tests {
    use super::belongs;
    use crate::sessions::spaces::SpaceId;
    use crate::sessions::spaces::belongs::Belongs;

    #[test]
    fn what_the_person_starts_while_spaces_are_off_is_in_no_space() {
        let space = Belongs::In(SpaceId::from_random([1; 16]));
        assert_eq!(belongs(None, true, true, None), Belongs::NoSpace);
        // By the person from a session of a space, as a worktree or a copy.
        assert_eq!(belongs(None, true, true, Some(&space)), Belongs::NoSpace);
        assert_eq!(belongs(None, true, false, None), Belongs::NotPlaced);
        assert_eq!(belongs(None, true, false, Some(&space)), Belongs::NotPlaced);
    }

    #[test]
    fn what_an_agent_starts_is_in_no_space_only_if_its_own_session_is() {
        let space = Belongs::In(SpaceId::from_random([1; 16]));
        for off in [false, true] {
            let started = |source| belongs(None, false, off, Some(source));
            assert_eq!(started(&Belongs::NoSpace), Belongs::NoSpace);
            assert_eq!(started(&space), Belongs::NotPlaced);
            assert_eq!(started(&Belongs::NotPlaced), Belongs::NotPlaced);
        }
    }

    #[test]
    fn a_session_in_a_spaces_own_directory_is_always_that_spaces() {
        let own = SpaceId::from_random([1; 16]);
        for (by_person, off) in [(true, true), (true, false), (false, true), (false, false)] {
            let placed = belongs(Some(own.clone()), by_person, off, Some(&Belongs::NoSpace));
            assert_eq!(placed, Belongs::In(own.clone()));
        }
    }
}
