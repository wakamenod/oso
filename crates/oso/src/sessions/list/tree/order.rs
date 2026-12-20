//! A space's sessions in the order its section of `*Spaces*`' tree lists them, whatever is
//! folded (ADR 0254): its orchestrator, the earlier ones, then each repository's worktrees, the
//! main checkout first and then the newest made, each family's top session before those nested
//! under it. `space-switch` and `RET` on a space's row show the first that can be shown when the
//! space has no orchestrator.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, keys out, as the list.

use super::super::{Entry, Key};
use super::space::worktree_order;
use super::worktree::families;
use super::{Place, Tree, by_depth, place};
use crate::sessions::spaces::SpaceId;

impl Tree {
    /// The keys of `entries` that space `id`'s section lists, in its rows' order, as if nothing
    /// were folded. None for a space the tree does not show open.
    pub fn space_order(&self, id: &SpaceId, entries: &[Entry]) -> Vec<Key> {
        let Some(s) = self.spaces.iter().position(|space| space.id == *id) else {
            return Vec::new();
        };
        let space = &self.spaces[s];
        let worktrees = by_depth(&self.spaces);
        let mut orchestrators: Vec<&Entry> = Vec::new();
        let mut placed: Vec<Vec<Vec<&Entry>>> = (space.projects.iter())
            .map(|project| vec![Vec::new(); project.worktrees.len()])
            .collect();
        for entry in entries {
            match place(&worktrees, self, entry) {
                Place::Orchestrator(at) if at == s => orchestrators.push(entry),
                Place::Worktree(at, p, w) if at == s => placed[p][w].push(entry),
                _ => {}
            }
        }
        // Its orchestrator first, then the earlier ones, as its section draws them.
        let (current, earlier): (Vec<&Entry>, Vec<&Entry>) =
            (orchestrators.into_iter()).partition(|entry| Some(entry.key) == space.orchestrator);
        let mut keys: Vec<Key> = current.iter().chain(&earlier).map(|e| e.key).collect();
        // A quiet worktree holds no session, so where its row goes changes nothing here.
        for (project, placed) in space.projects.iter().zip(&placed) {
            for w in worktree_order(project) {
                for (top, nested) in families(&placed[w]) {
                    keys.push(top.key);
                    keys.extend(nested.iter().map(|entry| entry.key));
                }
            }
        }
        keys
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant, SystemTime};

    use super::super::super::tests::entry;
    use super::super::{Project, SpaceRows, Tree, Worktree};
    use super::Key;
    use crate::sessions::spaces::SpaceId;
    use crate::sessions::state::State;

    fn space_of(n: u8) -> SpaceId {
        SpaceId::from_random([n; 16])
    }

    fn worktree(path: &str, primary: bool, made: u64) -> Worktree {
        Worktree {
            path: PathBuf::from(path),
            branch: None,
            commit: None,
            primary,
            made: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(made)),
            active: None,
            pull: None,
        }
    }

    /// Space `s` of one repository at `/r` with its main checkout and two worktrees, the one
    /// at `/r/new` made last, and its own directory `/s`; and space `t` beside it.
    fn tree(orchestrator: Option<Key>) -> (Tree, SpaceId) {
        let id = space_of(1);
        let space = SpaceRows {
            id: id.clone(),
            name: "s".into(),
            projects: vec![Project {
                root: PathBuf::from("/r"),
                name: "r".into(),
                worktrees: vec![
                    worktree("/w/old", false, 1),
                    worktree("/r", true, 0),
                    worktree("/w/new", false, 2),
                ],
            }],
            directory: Some(PathBuf::from("/s")),
            orchestrator,
            made_by: None,
            permanent: false,
            noted: crate::sessions::list::tree::space::Noted::default(),
            wake_waits: false,
        };
        let other = SpaceRows {
            id: space_of(2),
            name: "t".into(),
            projects: vec![Project {
                root: PathBuf::from("/q"),
                name: "q".into(),
                worktrees: vec![worktree("/q", true, 0)],
            }],
            directory: Some(PathBuf::from("/t")),
            orchestrator: None,
            made_by: None,
            permanent: false,
            noted: crate::sessions::list::tree::space::Noted::default(),
            wake_waits: false,
        };
        let tree = Tree {
            spaces: vec![space, other],
            ..Tree::default()
        };
        (tree, id)
    }

    fn at(key: u64, dir: &str, space: u8, state: State) -> super::Entry {
        let mut entry = entry(key, &format!("s{key}"), state, Instant::now());
        entry.dir = Some(PathBuf::from(dir));
        entry.space_id = Some(space_of(space));
        entry
    }

    #[test]
    fn the_orchestrator_comes_first_then_the_earlier_ones_then_the_worktrees() {
        let (tree, id) = tree(Some(Key::Hosted(2)));
        let entries = [
            at(5, "/w/old", 1, State::Idle),
            at(1, "/s", 1, State::Idle),
            at(4, "/w/new", 1, State::Idle),
            at(3, "/r", 1, State::Idle),
            at(2, "/s", 1, State::Idle),
            at(6, "/q", 2, State::Idle),
        ];
        let order = tree.space_order(&id, &entries);
        assert_eq!(order, [2, 1, 3, 4, 5].map(Key::Hosted));
    }

    #[test]
    fn a_worktrees_sessions_go_as_its_rows_do_nested_ones_after_their_parent() {
        let (tree, id) = tree(None);
        let mut nested = at(1, "/r", 1, super::super::super::tests::ASK);
        nested.parent = Some(Key::Hosted(3));
        let entries = [
            nested,
            at(2, "/r", 1, State::Working),
            at(3, "/r", 1, State::Idle),
        ];
        // The most urgent top session first, its family's nested ones after the parent.
        let order = tree.space_order(&id, &entries);
        assert_eq!(order, [2, 3, 1].map(Key::Hosted));
    }

    #[test]
    fn archived_sessions_and_other_spaces_are_left_out_and_folds_change_nothing() {
        let (mut tree, id) = tree(None);
        // Another space in front folds this one; the order is the same.
        tree.front_space = Some(space_of(2));
        let mut archived = at(1, "/r", 1, State::Idle);
        archived.archived = true;
        let entries = [
            archived,
            at(2, "/q", 2, State::Idle),
            at(3, "/r", 1, State::Idle),
        ];
        assert_eq!(tree.space_order(&id, &entries), [Key::Hosted(3)]);
        assert!(tree.space_order(&space_of(9), &entries).is_empty());
    }
}
