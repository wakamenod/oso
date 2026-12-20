//! The orchestrators a restart leaves out of the record, as each was given no message and has no
//! conversation to resume (ADR 0165, "A session given no message"; ADR 0176, Q-O8): the one
//! before has the place again in what is written, while the instance going keeps its own, for a
//! restart that stays.
//!
//! Must not depend on: the UI or `app`, which says which sessions are left out.

use super::Spaces;
use crate::sessions::identity::SessionId;

impl Spaces {
    /// Has the next [`Self::take_unsaved`] give the spaces, changed or not: who is left out of
    /// what is written changed.
    pub fn write_again(&mut self) {
        self.unsaved = true;
    }

    /// Takes each of `ids` out as its space's orchestrator, the one before it taking its place,
    /// as the file has it already: nothing is written for it.
    pub fn drop_orchestrators(&mut self, ids: &[SessionId]) {
        for space in &mut self.spaces {
            for id in ids {
                space.stored.forget_orchestrator(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::{Member, SpaceId, Spaces, Stored};
    use crate::sessions::identity::SessionId;

    /// The one before is the space's again, and the space counts as changed no later, so that a
    /// restart that stays writes its own over it. Only a session that ended here is a change of
    /// now.
    #[test]
    fn an_orchestrator_left_out_gives_its_place_back_and_changes_nothing_else() {
        let mut spaces = Spaces::default();
        let member = Member::at(Path::new("/src/api"));
        let stored = Stored::of_repository(SpaceId::from_random([9; 16]), "api".into(), member, 1);
        spaces.recall(vec![stored], Vec::new(), false);
        let id = |n: u8| SessionId::from_random([n; 16]);
        spaces.set_orchestrator(0, id(1), 2);
        spaces.set_orchestrator(0, id(2), 3);
        spaces.take_unsaved().unwrap();

        spaces.drop_orchestrators(&[id(1), id(3)]);
        assert_eq!(spaces.stored(0).unwrap().orchestrator, Some(id(2)));
        spaces.drop_orchestrators(&[id(2)]);
        let stored = spaces.stored(0).unwrap();
        assert_eq!(stored.orchestrator, Some(id(1)));
        assert!(stored.earlier.is_empty());
        assert_eq!(stored.changed, 3);
        assert!(spaces.take_unsaved().is_none(), "nothing to write");
        spaces.write_again();
        assert!(spaces.take_unsaved().is_some());

        spaces.forget_orchestrator(0, &id(1), 4);
        let stored = spaces.stored(0).unwrap();
        assert_eq!((stored.orchestrator.clone(), stored.changed), (None, 4));
        assert!(spaces.take_unsaved().is_some());
    }
}
