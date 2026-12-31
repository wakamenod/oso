//! What a space must have for a session to move into it (ADR 0275, "`M` and sessions in no
//! space, as amended"): `*Spaces*` shows a session under the repository or worktree it runs in,
//! so a space without it could not show it.
//!
//! Must not depend on: `app`, `dispatch` or threads. Nothing here touches the disk.

use std::path::{Path, PathBuf};

use super::Spaces;

/// What stands between a session and a space it is to move into.
#[derive(Debug, PartialEq, Eq)]
pub enum MoveIn {
    /// The space has its place.
    Ready,
    /// The space lacks this repository or folder.
    Needs(PathBuf),
    /// Another space, this one, holds the worktree it runs in.
    HeldBy(usize),
}

impl Spaces {
    /// What a session at `place` needs to move into space `to`. `repo` is the repository `place`
    /// is a linked worktree of, where git listed it.
    pub fn move_in(&self, to: usize, place: &Path, repo: Option<&Path>) -> MoveIn {
        let holds = |at: usize| self.spaces[at].stored.holds_worktree(place);
        if let Some(held) = self.open().find(|&at| holds(at)) {
            return if held == to {
                MoveIn::Ready
            } else {
                MoveIn::HeldBy(held)
            };
        }
        let needed = repo
            .map(Path::to_path_buf)
            .or_else(|| self.member_above(place))
            .unwrap_or_else(|| place.to_path_buf());
        let Some(space) = self.spaces.get(to) else {
            return MoveIn::Needs(needed);
        };
        let has = |root: &Path| space.stored.has_member(root);
        // Its own repository, or one of that space's above it, though another's is deeper.
        let above = |root: &Path| place.starts_with(root) && !self.home.is_held_by(root);
        if has(&needed)
            || (repo.is_none() && (space.stored.members.iter()).any(|member| above(&member.root)))
        {
            MoveIn::Ready
        } else {
            MoveIn::Needs(needed)
        }
    }

    /// The open space a session at `place` that names none would join ([`Self::join`]), if one is
    /// there already.
    pub fn would_join(&self, place: &Path, repo: Option<&Path>) -> Option<usize> {
        self.holding(place).or_else(|| match repo {
            Some(repo) => self.with_member(repo),
            None => self.with_member(self.above(place)?),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::super::Spaces;
    use super::super::home::Home;
    use super::super::tests::add;
    use super::MoveIn;

    const TREE: &str = "/src/one/.claude/worktrees/fix";

    fn spaces() -> Spaces {
        let mut spaces = Spaces::default();
        spaces.set_home(Home::at([PathBuf::from("/u/ann")]));
        for root in ["/src/one", "/src/two", "/u/ann"] {
            add(&mut spaces, root);
        }
        spaces
    }

    fn into(spaces: &Spaces, to: usize, place: &str, repo: Option<&str>) -> MoveIn {
        spaces.move_in(to, Path::new(place), repo.map(Path::new))
    }

    #[test]
    fn a_session_moves_into_a_space_that_has_its_repository() {
        let spaces = spaces();
        assert_eq!(into(&spaces, 0, "/src/one", None), MoveIn::Ready);
        assert_eq!(into(&spaces, 0, "/src/one/docs", None), MoveIn::Ready);
        assert_eq!(into(&spaces, 0, TREE, Some("/src/one")), MoveIn::Ready);
        let one = || MoveIn::Needs("/src/one".into());
        assert_eq!(into(&spaces, 1, "/src/one/docs", None), one());
        assert_eq!(into(&spaces, 1, TREE, Some("/src/one")), one());
    }

    #[test]
    fn a_folder_needs_itself_and_never_the_home_directory() {
        let spaces = spaces();
        let notes = || MoveIn::Needs("/u/ann/notes".into());
        assert_eq!(into(&spaces, 0, "/u/ann/notes", None), notes());
        assert_eq!(into(&spaces, 2, "/u/ann/notes", None), notes());
        assert_eq!(into(&spaces, 2, "/u/ann", None), MoveIn::Ready);
        assert_eq!(spaces.would_join(Path::new("/u/ann/notes"), None), None);
    }

    #[test]
    fn a_worktree_another_space_holds_keeps_its_sessions_there() {
        let mut spaces = spaces();
        add(&mut spaces, "/src/three");
        spaces.hold_worktree(1, Path::new(TREE), 1);
        assert_eq!(into(&spaces, 0, TREE, Some("/src/one")), MoveIn::HeldBy(1));
        assert_eq!(into(&spaces, 1, TREE, Some("/src/one")), MoveIn::Ready);
        assert_eq!(spaces.would_join(Path::new(TREE), None), Some(1));
    }

    #[test]
    fn the_space_offered_is_the_one_the_rule_would_pick() {
        let spaces = spaces();
        let picks = |place: &str, repo: Option<&str>| {
            spaces.would_join(Path::new(place), repo.map(Path::new))
        };
        assert_eq!(picks("/src/two/docs", None), Some(1));
        assert_eq!(picks(TREE, Some("/src/one")), Some(0));
        assert_eq!(picks("/src/none", None), None);
    }
}
