//! Which of the tree's projects git is asked to list, and when again: once as a project first
//! shows, and after a failure only for a reason, so that a repository git cannot list is not
//! asked about without end.
//!
//! Must not depend on: the editor, the jobs, or how a frame is drawn.
//!
//! A reason is the person's `g`, a change the sessions worker sees in the project's `.git`, a
//! session that starts, a change of what is trusted, or the project coming into the tree anew.

use std::path::{Path, PathBuf};

use super::Pane;
use crate::app::sessions::watch::Watch;
use crate::sessions::list::Worktree;

impl Pane {
    /// Whether `root`'s listing is missing and is to be asked for with the next drawing.
    pub(super) fn lacks(&self, root: &Path) -> bool {
        !self.listed.contains_key(root) && !self.asked.contains(root) && !self.failed.contains(root)
    }

    /// The tree shows the projects at `roots` now: one that left it is asked about anew when it
    /// comes back.
    pub(super) fn show_projects(&mut self, roots: &[PathBuf]) {
        self.failed.retain(|root| roots.contains(root));
    }

    /// Takes in what git answered about `root`; why it listed nothing, if it failed.
    pub(super) fn take_listing(
        &mut self,
        root: &Path,
        result: Result<Vec<Worktree>, String>,
    ) -> Result<(), String> {
        self.asked.remove(root);
        let aside = self.asked_aside.remove(root);
        match result {
            Ok(worktrees) => {
                self.failed.remove(root);
                if aside {
                    self.aside.insert(root.to_owned(), worktrees);
                } else {
                    self.aside.remove(root);
                    self.listed.insert(root.to_owned(), worktrees);
                }
                Ok(())
            }
            Err(why) => {
                // One listed before keeps its rows, and is not asked about for want of them.
                if !aside && !self.listed.contains_key(root) {
                    self.failed.insert(root.to_owned());
                }
                Err(why)
            }
        }
    }

    /// The projects the person's `g` lists again: those listed, and those that failed.
    pub(super) fn to_relist(&self) -> Vec<PathBuf> {
        self.listed.keys().chain(&self.failed).cloned().collect()
    }

    /// What the worker watches for `roots`, by the project: the `worktrees` directory of one
    /// listed; of one that failed its `.git` too, which changes as the repository is made good.
    pub(super) fn to_watch(&self, roots: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
        let mut watched = Vec::new();
        for root in roots {
            let git = root.join(".git");
            let failed = self.failed.contains(root);
            if failed || self.listed.contains_key(root) {
                watched.push((root.clone(), git.join("worktrees")));
            }
            if failed {
                watched.push((root.clone(), git));
            }
        }
        watched
    }
}

impl Watch {
    /// A session started, or what is trusted changed: what git could not list may be listed now,
    /// with the next drawing.
    pub(in crate::app) fn try_failed_listings_again(&mut self) {
        if !self.view.pane.failed.is_empty() {
            self.view.pane.failed.clear();
            self.stale = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from("/p")
    }

    /// A drawing of the tree with the project in it: whether it asks for the listing.
    fn drawn(pane: &mut Pane) -> bool {
        pane.show_projects(&[root()]);
        let asks = pane.lacks(&root());
        if asks {
            pane.asked.insert(root());
        }
        asks
    }

    fn fails(pane: &mut Pane) {
        let said = pane.take_listing(&root(), Err("not a repository".into()));
        assert_eq!(said, Err("not a repository".to_owned()));
    }

    #[test]
    fn a_listing_that_fails_is_asked_for_once_until_there_is_a_reason() {
        let mut watch = Watch::default();
        let pane = &mut watch.view.pane;
        assert!(drawn(pane));
        assert!(!drawn(pane), "on its way");
        fails(pane);
        assert!((0..100).all(|_| !drawn(pane)), "asked again at once");

        // `g` and the worker's change ask by the root; a failure again leaves it as it was.
        assert_eq!(pane.to_relist(), [root()]);
        pane.asked.insert(root());
        fails(pane);
        assert!(!drawn(pane));

        // A session starts, or trust changes.
        watch.stale = false;
        watch.try_failed_listings_again();
        assert!(watch.stale);
        let pane = &mut watch.view.pane;
        assert!(drawn(pane));
        fails(pane);
        assert!(!drawn(pane));

        // It leaves the tree and comes back.
        pane.show_projects(&[]);
        assert!(drawn(pane));
    }

    #[test]
    fn a_project_that_becomes_good_is_listed_and_watched_as_any_other() {
        let mut pane = Pane::default();
        assert_eq!(pane.to_watch(&[root()]), []);
        assert!(drawn(&mut pane));
        fails(&mut pane);
        let git = root().join(".git");
        let worktrees = (root(), git.join("worktrees"));
        assert_eq!(pane.to_watch(&[root()]), [worktrees.clone(), (root(), git)]);
        pane.asked.insert(root());
        assert_eq!(pane.take_listing(&root(), Ok(Vec::new())), Ok(()));
        assert!(pane.listed.contains_key(&root()) && pane.failed.is_empty());
        assert_eq!(pane.to_watch(&[root()]), [worktrees]);
        assert!(!drawn(&mut pane));

        // A later failure keeps the rows, and asks no more than the first did.
        pane.asked.insert(root());
        fails(&mut pane);
        assert!(pane.listed.contains_key(&root()) && !drawn(&mut pane));
        assert_eq!(pane.to_relist(), [root()]);
    }

    #[test]
    fn a_read_for_the_pull_requests_list_alone_does_not_stop_the_trees_own() {
        let mut pane = Pane::default();
        pane.asked.insert(root());
        pane.asked_aside.insert(root());
        fails(&mut pane);
        assert!(drawn(&mut pane));
    }
}
