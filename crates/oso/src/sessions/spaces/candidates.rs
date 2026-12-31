//! The spaces as a prompt offers them: `space-switch`'s candidates, and one space as a
//! candidate of any prompt over spaces (ADR 0136, ADR 0159).
//!
//! Must not depend on: `app`, `dispatch` or `config`; it reads the spaces only.

use std::sync::Arc;

use oso_core::complete::Candidate;

use super::{Member, Space, Spaces};

impl Spaces {
    /// The candidates of `space-switch`: each open space as the person sees it called, the one
    /// in front last, with its slug where that differs, and its description, else its
    /// repositories' names, as the annotation.
    pub fn candidates(&self) -> Arc<[Candidate]> {
        self.candidates_after(Vec::new())
    }

    /// As [`Self::candidates`], with the choices `first` before the spaces.
    pub fn candidates_after(&self, first: Vec<Candidate>) -> Arc<[Candidate]> {
        let front = self
            .current
            .and_then(|at| self.spaces.get(at))
            .map(Space::id);
        let mut order: Vec<&Space> = self.spaces.iter().filter(|s| s.is_open()).collect();
        order.sort_by(|a, b| {
            let last = |space: &Space| Some(space.id()) == front;
            (last(a), a.label()).cmp(&(last(b), b.label()))
        });
        (first.into_iter())
            .chain(order.into_iter().map(candidate))
            .collect()
    }
}

/// `space` as a candidate of a prompt over spaces: as the person sees it called, with its slug
/// where that differs, and its description, else its repositories' names.
pub fn candidate(space: &Space) -> Candidate {
    let stored = &space.stored;
    // Directory names are any text: cleaned as the list's untrusted fields are.
    let about = if stored.description.is_empty() {
        let names: Vec<String> = stored.members.iter().map(Member::name).collect();
        crate::sessions::recap::clean(&names.join(", "))
    } else {
        crate::sessions::recap::clean(&stored.description)
    };
    let about = if stored.display.is_empty() {
        about
    } else {
        format!("{} · {about}", stored.name)
    };
    Candidate::new(space.label(), "", about)
}
