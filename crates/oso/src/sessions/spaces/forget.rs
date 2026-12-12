//! A closed space deleted (ADR 0275, section 7, step 8a): taken out of the spaces, its id kept
//! known so that the next write drops its line, and kept among the deleted so that its slug is
//! not given again and another instance's write does not bring it back.
//!
//! Must not depend on: threads, the UI or `app`; the host moves the space's directory first.

use super::deleted::{self, Deleted};
use super::{SpaceId, Spaces, Stored};

impl Spaces {
    /// Takes the deleted spaces the file held, before its spaces, which then leave them out.
    pub fn recall_deleted(&mut self, deleted: Vec<Deleted>) {
        self.deleted = deleted::merged(&self.deleted, &deleted);
    }

    /// Whether space `id` was deleted.
    pub fn is_deleted(&self, id: &SpaceId) -> bool {
        self.deleted.iter().any(|gone| gone.id == *id)
    }

    /// Whether a deleted space had slug `slug`, which no new space is given.
    pub fn deleted_slug(&self, slug: &str) -> bool {
        self.deleted.iter().any(|gone| gone.slug == slug)
    }

    /// Every id this instance has had, deleted ones too, for a write to keep only another's.
    pub fn known_ids(&self) -> &std::collections::HashSet<SpaceId> {
        &self.known
    }

    /// Deletes space `at`, closed and not in front, as of `now`: its record, which is given
    /// back. One open or in front is not deleted.
    pub fn delete(&mut self, at: usize, now: u64) -> Option<Stored> {
        let space = self.spaces.get(at)?;
        if space.is_open() || self.current == Some(at) {
            return None;
        }
        let space = self.spaces.remove(at);
        if let Some(current) = self.current.as_mut()
            && *current > at
        {
            *current -= 1;
        }
        let gone = Deleted {
            id: space.stored.id.clone(),
            slug: space.stored.name.clone(),
            on: now,
        };
        self.deleted = deleted::merged(&[gone], &self.deleted);
        self.unsaved = true;
        Some(space.stored)
    }
}

#[cfg(test)]
mod tests;
