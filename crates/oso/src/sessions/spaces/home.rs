//! The home directory, as the spaces compare it with their repositories (ADR 0136, "A home
//! directory's space, as amended"): a repository that is the home directory, or holds it, takes
//! what is at its root alone, as nearly every other directory of the person's is below it. A
//! worker looks it up on the disk; the rest compares paths alone.
//!
//! Must not depend on: `app`, threads or the UI.

use std::path::{Path, PathBuf};

use super::{Spaces, Stored};

/// The home directory, as the environment spells it and by its real place, or nothing where it is
/// not known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Home(Vec<PathBuf>);

impl Home {
    /// The person's. Looks at the disk for its real place, so it runs on a worker.
    pub fn look() -> Self {
        let spelled = oso_platform::privacy::home();
        let real = crate::walk::real_home(spelled.as_deref());
        Self::at(spelled.into_iter().chain(real))
    }

    /// One at `places`, each a way it is spelled.
    pub fn at(places: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut home = Vec::new();
        for place in places {
            if !home.contains(&place) {
                home.push(place);
            }
        }
        Self(home)
    }

    /// Whether `root` is the home directory or one above it.
    pub fn is_held_by(&self, root: &Path) -> bool {
        self.0.iter().any(|home| home.starts_with(root))
    }
}

impl Spaces {
    /// Takes the home directory, as the worker found it with the spaces it recalled.
    pub fn set_home(&mut self, home: Home) {
        self.home = home;
    }

    pub fn home(&self) -> &Home {
        &self.home
    }

    /// The deepest repository of the spaces above `root`, which a project there is offered as.
    pub fn member_above(&self, root: &Path) -> Option<PathBuf> {
        (self.members().into_iter())
            .filter(|member| root.starts_with(member) && *member != root)
            .filter(|member| !self.home.is_held_by(member))
            .max_by_key(|member| member.components().count())
    }

    /// The directories whose conversations are those of the space of `stored`, all below them
    /// too: never the home directory, as nearly every conversation is below it. Its space's own
    /// sessions are named by their ids.
    pub fn search_roots(&self, stored: &Stored) -> Vec<PathBuf> {
        let members = (stored.members.iter().map(|member| &member.root))
            .filter(|root| !self.home.is_held_by(root));
        members
            .chain(&stored.directory)
            .chain(&stored.worktrees)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
#[path = "home_tests.rs"]
mod tests;
