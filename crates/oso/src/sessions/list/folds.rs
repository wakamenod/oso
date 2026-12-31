//! What `*Spaces*` shows open and what it folds (ADR 0140, "A calm pane, as amended"): a space
//! opens by itself while it is in front, or a session in it waits for the person or failed, and
//! folds again after; what the person folds or opens by hand stays as they left it; `S-TAB` folds every space, opens
//! everything, then leaves all of it to the list again. While the pane has the person's keys,
//! nothing opens or folds by itself.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use super::{Group, Key};
use crate::sessions::spaces::SpaceId;

/// What `TAB` folds: a group, a session's nested sessions, a repository of a space, or a
/// worktree. A space's is apart, as it shows in three ways ([`Extent`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Fold {
    Group(Group),
    Nested(Key),
    Repository(SpaceId, PathBuf),
    Worktree(SpaceId, PathBuf),
    /// A folder of the sessions in no space.
    Folder(PathBuf),
}

/// A part of the tree that opens by itself: a space, or the sessions in no space.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Space(SpaceId),
    NoSpace,
}

impl Fold {
    /// Whether it is folded until something says otherwise.
    fn starts_folded(&self) -> bool {
        matches!(
            self,
            Self::Group(Group::Archived | Group::ArchivedSpaces | Group::Other | Group::Quiet(..))
        )
    }

    /// Whether it is one inside a space, which `S-TAB`'s "everything" opens.
    fn in_a_space(&self) -> bool {
        !matches!(self, Self::Group(group) if !matches!(group, Group::Quiet(..)))
    }
}

/// How much of a space shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Extent {
    /// Its row alone.
    #[default]
    Folded,
    /// Its sessions that wait for the person or failed, and what else it has.
    Asking,
    /// All it holds.
    Whole,
}

/// What the person chose for a space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Folded,
    Whole,
    /// As the list has it, whatever `S-TAB` last did.
    Automatic,
}

/// What `S-TAB` last did to every fold at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum All {
    #[default]
    Automatic,
    Folded,
    Open,
}

/// The folds of the list.
#[derive(Debug, Default)]
pub(super) struct Folds {
    /// What the person chose since `S-TAB`, which wins over the rest.
    spaces: HashMap<Part, Choice>,
    /// The other folds the person turned over since `S-TAB`: folded or open.
    by_hand: HashMap<Fold, bool>,
    all: All,
    /// What the session the tree's window shows is in: open while it is shown, unless the
    /// person folds it.
    revealed: (Option<Part>, Vec<Fold>),
    /// That session is shown no more, and no other is: what it opened folds again once the pane
    /// has not the person's keys.
    left: bool,
    /// The pane has the person's keys.
    held: bool,
    drawn: RefCell<Drawn>,
}

/// What the list showed when it was last drawn: what `TAB` turns over, and what stays as it is
/// while the pane has the person's keys.
#[derive(Debug, Default)]
struct Drawn {
    /// Each space as the list would have it by itself, and as it showed.
    spaces: HashMap<Part, (Extent, Extent)>,
    /// Whether the list would fold each repository and worktree by itself.
    folds: HashMap<Fold, bool>,
    /// The sessions shown in spaces that show those that ask.
    asking: HashSet<Key>,
}

impl Folds {
    /// Whether the pane has the person's keys. Called before each drawing.
    pub(super) fn hold(&mut self, held: bool) {
        self.held = held;
        if !held {
            self.drawn.get_mut().asking.clear();
            if std::mem::take(&mut self.left) {
                self.revealed = (None, Vec::new());
            }
        }
    }

    /// Another space is in front, which the person asked for: the list looks again at what to
    /// show, though the pane has their keys.
    pub(super) fn look_again(&mut self) {
        *self.drawn.get_mut() = Drawn::default();
    }

    /// How much of `id` shows, when the list by itself would show `auto`.
    pub(super) fn space(&self, id: &Part, auto: Extent) -> Extent {
        let mut drawn = self.drawn.borrow_mut();
        let auto = (drawn.spaces.get(id))
            .filter(|_| self.held)
            .map_or(auto, |(auto, _)| *auto);
        let shown = match (self.spaces.get(id), self.all) {
            (Some(Choice::Folded), _) | (None, All::Folded) => Extent::Folded,
            (Some(Choice::Whole), _) | (None, All::Open) => Extent::Whole,
            (Some(Choice::Automatic), _) | (None, All::Automatic) => auto,
        };
        match drawn.spaces.get_mut(id) {
            Some(kept) => *kept = (auto, shown),
            None => _ = drawn.spaces.insert(id.clone(), (auto, shown)),
        }
        shown
    }

    /// Whether the session the tree's window shows is in `id`.
    pub(super) fn reveals(&self, id: &Part) -> bool {
        self.revealed.0.as_ref() == Some(id)
    }

    /// Whether session `key`, which `asks` or not, shows in a space that shows those that do. One
    /// that has shown stays while the pane has the person's keys.
    pub(super) fn shows(&self, key: Key, asks: bool) -> bool {
        let mut drawn = self.drawn.borrow_mut();
        let shows = asks || (self.held && drawn.asking.contains(&key));
        if shows {
            drawn.asking.insert(key);
        }
        shows
    }

    /// Whether `fold` is folded.
    pub(super) fn folded(&self, fold: &Fold) -> bool {
        self.resolve(fold, fold.starts_folded())
    }

    /// Whether `fold`, a repository's or a worktree's, is folded when the list by itself would
    /// have it as `auto`.
    pub(super) fn folded_as(&self, fold: Fold, auto: bool) -> bool {
        let mut drawn = self.drawn.borrow_mut();
        let auto = (drawn.folds.get(&fold).copied())
            .filter(|_| self.held)
            .unwrap_or(auto);
        let folded = self.resolve(&fold, auto);
        drawn.folds.insert(fold, auto);
        folded
    }

    fn resolve(&self, fold: &Fold, auto: bool) -> bool {
        match self.by_hand.get(fold) {
            Some(folded) => *folded,
            None if self.all == All::Open && fold.in_a_space() => false,
            None => auto && !self.revealed.1.contains(fold),
        }
    }

    /// `TAB` on `fold`.
    pub(super) fn turn(&mut self, fold: Fold) {
        let auto = self.drawn.get_mut().folds.get(&fold).copied();
        let folded = self.resolve(&fold, auto.unwrap_or_else(|| fold.starts_folded()));
        self.by_hand.insert(fold, !folded);
    }

    /// `TAB` on the row of `id`: what it shows goes to everything, then folds, then goes
    /// back to what the list shows by itself, or to everything where that is nothing.
    pub(super) fn turn_space(&mut self, id: &Part) {
        let drawn = self.drawn.get_mut().spaces.entry(id.clone()).or_default();
        let (choice, shows) = match *drawn {
            (_, Extent::Whole) => (Choice::Folded, Extent::Folded),
            (Extent::Folded, Extent::Folded) | (_, Extent::Asking) => {
                (Choice::Whole, Extent::Whole)
            }
            (auto, Extent::Folded) => (Choice::Automatic, auto),
        };
        // Another `TAB` may come before the list is drawn again.
        drawn.1 = shows;
        self.spaces.insert(id.clone(), choice);
    }

    /// `S-TAB`: every space folded, then everything in them open, then as the list has it, in
    /// turn. What the person chose before goes.
    pub(super) fn turn_all(&mut self) {
        self.all = match self.all {
            All::Automatic => All::Folded,
            All::Folded => All::Open,
            All::Open => All::Automatic,
        };
        self.spaces.clear();
        self.by_hand.clear();
        self.look_again();
    }

    /// The session the tree's window shows changed, and is now in `space` and `folds`: they
    /// open, though folded by hand, as the person went there. What they had opened stays theirs.
    pub(super) fn reveal(&mut self, space: Option<Part>, folds: Vec<Fold>) {
        let drawn = self.drawn.get_mut();
        if let Some(id) = &space {
            drawn.spaces.remove(id);
            let chosen = (self.spaces.get(id), self.all);
            if matches!(chosen, (Some(Choice::Folded), _) | (None, All::Folded)) {
                self.spaces.insert(id.clone(), Choice::Automatic);
            }
        }
        for fold in &folds {
            drawn.folds.remove(fold);
            if self.by_hand.get(fold) == Some(&true) {
                self.by_hand.remove(fold);
            }
        }
        self.revealed = (space, folds);
        self.left = false;
    }

    /// The tree's window shows no session now, as when it shows a file.
    pub(super) fn reveal_none(&mut self) {
        self.left = true;
        self.hold(self.held);
    }
}
