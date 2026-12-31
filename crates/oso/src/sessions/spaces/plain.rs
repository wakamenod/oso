//! Spaces on and off (ADR 0194): the plain side's window tree, kept beside the spaces', and the
//! switch between the two sides. While spaces are off, no space is in front: the frame holds the
//! plain side's tree, and the trees kept behind the frame's (a zoom, the review layout) are the
//! frame's own, as before any space existed. The spaces side waits as it was left: the space in
//! front keeps the frame's tree as its own, as a space switch leaves it.
//!
//! Must not depend on: `app`, `dispatch` or `config`; it acts on the editor through oso-core's
//! window trees alone.

use oso_core::buffer::BufferId;
use oso_core::editor::{Editor, WindowTree};

use super::AreaSide;
use super::kept::Kept;
use super::{Refused, SpaceId, Spaces};

/// Which side of the switch is in the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Side {
    /// Spaces are on, as by default.
    #[default]
    Spaces,
    /// Spaces are off: plain Emacs, with no space in front.
    Plain,
}

/// A side's tree out of the frame, with the trees kept behind it.
#[derive(Debug)]
pub(super) struct Away {
    pub(super) tree: WindowTree,
    pub(super) kept: Vec<Kept>,
}

/// What the switch keeps of the side out of the frame.
#[derive(Debug, Default)]
pub(super) struct Switch {
    side: Side,
    /// While spaces are on: the plain side's tree, once it has been in the frame.
    pub(super) plain: Option<Away>,
    /// While spaces are off: the space that was in front as they went off, which keeps the
    /// frame's tree from then as its own.
    pub(super) back: Option<SpaceId>,
    /// While spaces are off: the frame's tree and kept trees from then, if no space was in
    /// front. Neither, after a start with spaces off: the spaces side gets a tree when it
    /// comes on.
    unspaced: Option<Away>,
    /// The person went to the plain side's windows with spaces on: no space is in front on
    /// purpose (`none`). Kept while spaces are off, for when they come on.
    pub(super) none: bool,
}

impl Spaces {
    /// Whether spaces are off.
    pub fn is_off(&self) -> bool {
        self.switch.side == Side::Plain
    }

    /// Spaces are off from the start (`[spaces] enabled = false`, or a restart's state that says
    /// so): the frame's tree, as it is,
    /// becomes the plain side's, with the trees kept behind it. A space adopted before, as the
    /// record was read, is entered as for the first time when spaces come on.
    pub fn start_off(&mut self) {
        if self.is_off() {
            return;
        }
        if !self.switch.none {
            self.leave_frame_to_plain();
        }
        self.switch.side = Side::Plain;
    }

    /// The frame's tree, as it is, is the plain side's; the space it was given to is entered as
    /// for the first time.
    pub(super) fn leave_frame_to_plain(&mut self) {
        if let Some(at) = self.current.take()
            && let Some(space) = self.spaces.get_mut(at)
        {
            space.entered = false;
            if self.kept.is_empty() {
                self.kept = std::mem::take(&mut space.kept);
            }
            self.switch.back = Some(space.stored.id.clone());
        }
    }

    /// Spaces on after all at the start: a restart's state says they were on, where the
    /// configuration started them off. The frame's tree, as it is, is the spaces side's, with no
    /// space in front until one is adopted, as at any start; the plain side starts again from
    /// `*scratch*`. Only a new instance takes a state, so nothing else is kept.
    pub fn start_on(&mut self) {
        if self.is_off() {
            self.switch = Switch::default();
        }
    }

    /// Turns spaces off: the frame's tree stays with the spaces side, as the space in front's
    /// own, or as the frame's while none is, and the plain side's tree comes in, the trees kept
    /// behind it with it. The first time, it is one window that shows `scratch`.
    ///
    /// # Errors
    ///
    /// [`Refused`] while a prompt is open: nothing changed.
    pub fn turn_off(&mut self, editor: &mut Editor, scratch: BufferId) -> Result<(), Refused> {
        if self.is_off() {
            return Ok(());
        }
        // No space in front on purpose: its windows are the plain side's, and stay.
        if !self.switch.none {
            self.plain_comes_in(editor, scratch)?;
        }
        self.switch.side = Side::Plain;
        Ok(())
    }

    /// The plain side's tree comes in the frame, the first time one window that shows `scratch`,
    /// and what was in front keeps the frame's.
    pub(super) fn plain_comes_in(
        &mut self,
        editor: &mut Editor,
        scratch: BufferId,
    ) -> Result<(), Refused> {
        if editor.prompt().is_some() {
            return Err(Refused);
        }
        let (tree, kept) = match self.switch.plain.take() {
            Some(Away { tree, kept }) => (tree, kept),
            None => (editor.window_tree_showing(&[scratch]), Vec::new()),
        };
        let old = match editor.swap_window_tree(tree) {
            Ok(old) => old,
            Err(tree) => {
                self.switch.plain = Some(Away { tree, kept });
                return Err(Refused);
            }
        };
        let left = self.area_side();
        let front = self.current.take();
        match front.and_then(|at| self.spaces.get_mut(at)) {
            Some(space) => {
                space.tree = Some(old);
                self.switch.back = Some(space.stored.id.clone());
            }
            None => {
                let kept = std::mem::take(&mut self.kept);
                self.switch.unspaced = Some(Away { tree: old, kept });
            }
        }
        self.kept = kept;
        // Each side keeps its own browser area (ADR 0253).
        self.swap_areas(editor, left, AreaSide::Plain);
        Ok(())
    }

    /// Turns spaces on: the plain side keeps the frame's tree and the trees kept behind it, and
    /// the spaces side's tree comes back: the space it left, if still open; else the frame's
    /// from when no space was in front. A space never entered, or a start with spaces off,
    /// gets the tree a first entry gets, else one window that shows `scratch`.
    ///
    /// # Errors
    ///
    /// [`Refused`] while a prompt is open: nothing changed.
    pub fn turn_on(&mut self, editor: &mut Editor, scratch: BufferId) -> Result<(), Refused> {
        if !self.is_off() {
            return Ok(());
        }
        if self.switch.none {
            self.switch.side = Side::Spaces;
            return Ok(());
        }
        self.plain_goes(editor, |editor| editor.window_tree_showing(&[scratch]))
    }

    /// The plain side keeps the frame's tree, and the tree of the space it was left from, or of
    /// none, comes in; one that has none gets `fresh`'s.
    pub(super) fn plain_goes(
        &mut self,
        editor: &mut Editor,
        fresh: impl FnOnce(&mut Editor) -> WindowTree,
    ) -> Result<(), Refused> {
        if editor.prompt().is_some() {
            return Err(Refused);
        }
        let back = (self.switch.back.as_ref())
            .and_then(|id| self.find(id))
            .filter(|&at| self.spaces[at].is_open());
        let (tree, kept) = match back {
            Some(at) => {
                let tree = match self.spaces[at].tree.take() {
                    Some(tree) => Some(tree),
                    None => self.first_tree(editor, at),
                };
                (tree, None)
            }
            None => match self.switch.unspaced.take() {
                Some(Away { tree, kept }) => (Some(tree), Some(kept)),
                None => (None, None),
            },
        };
        let tree = tree.unwrap_or_else(|| fresh(editor));
        let plain = match editor.swap_window_tree(tree) {
            Ok(plain) => plain,
            Err(tree) => {
                // Put back where it came from; a tree made for it is dropped.
                match (back, kept) {
                    (Some(at), _) if self.spaces[at].entered => self.spaces[at].tree = Some(tree),
                    (None, Some(kept)) => self.switch.unspaced = Some(Away { tree, kept }),
                    _ => {}
                }
                return Err(Refused);
            }
        };
        let plain_kept = std::mem::replace(&mut self.kept, kept.unwrap_or_default());
        self.switch.plain = Some(Away {
            tree: plain,
            kept: plain_kept,
        });
        self.switch.back = None;
        self.switch.none = false;
        self.switch.side = Side::Spaces;
        if let Some(at) = back {
            self.entries += 1;
            let space = &mut self.spaces[at];
            space.entered = true;
            space.stamp = self.entries;
            self.current = Some(at);
        }
        self.swap_areas(editor, AreaSide::Plain, self.area_side());
        Ok(())
    }

    /// The tree space `at` shows when entered for the first time: its last file buffer and its
    /// last session side by side, the session's window selected (ADR 0136, "A first entry, as
    /// amended"), or the one of them it has; none with neither.
    pub(super) fn first_tree(&self, editor: &mut Editor, at: usize) -> Option<WindowTree> {
        let space = self.spaces.get(at)?;
        let shown: Vec<BufferId> = [space.last_file, space.last_session]
            .into_iter()
            .flatten()
            .filter(|&id| editor.buffer(id).is_some())
            .collect();
        (!shown.is_empty()).then(|| {
            let mut tree = editor.window_tree_showing(&shown);
            if let Some(session) = space.last_session {
                tree.select_showing(session);
            }
            tree
        })
    }
}

#[cfg(test)]
#[path = "plain_tests.rs"]
mod tests;
