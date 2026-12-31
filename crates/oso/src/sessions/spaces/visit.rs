//! A visit (ADR 0292, step 2): a space away put in the frame for what its session's agent asks,
//! within one event of the host's, so that no frame is drawn with it, and the front put back
//! after. The space keeps its tree as the agent's command left it.
//!
//! Must not depend on: `app`, `dispatch` or `config`; it acts on the editor through oso-core's
//! window trees alone.
//!
//! - **Only the tree moves:** the space in front, the order of entries, the browser areas and
//!   the trees kept behind each tree stay as they are.
//! - **A space never entered** gets the tree a first entry would show, else one window like the
//!   front's selected one, and keeps it: it counts as entered.
//! - **The windows of spaces off** are visited so too, for a session in no space (ADR 0194), and
//!   the trees kept behind them wait with the visit.
//! - **The tree's window is selected** for the visit if the side window or the browser area's
//!   was, so that what runs acts on the space's windows.
//! - **The front comes back as it was:** its selected window and the order of the buffers.
//!   Prompts opened during the visit are closed first, as a tree swaps only with none open.

use oso_core::buffer::BufferId;
use oso_core::editor::{Editor, WindowTree};
use oso_core::window::WindowId;

use super::kept::Kept;
use super::plain::Away;
use super::{Own, Refused, Spaces};

/// The front's part while a space away is in the frame, to give back to [`Spaces::end_visit`].
#[must_use = "a visit must end, or the frame keeps the space's tree"]
#[derive(Debug)]
pub struct Visit {
    own: Own,
    /// The trees kept behind the plain side's, while it is the one visited.
    kept: Vec<Kept>,
    front: WindowTree,
    selected: WindowId,
    order: Vec<BufferId>,
}

impl Spaces {
    /// Puts `own`'s tree in the frame for a visit, if it is away: an open space's, spaces on or
    /// off, or the plain side's, which [`Self::ready_plain`] made if it was never in front.
    ///
    /// # Errors
    ///
    /// [`Refused`] if it is not away, or a prompt is open: nothing changed.
    pub fn visit(&mut self, editor: &mut Editor, own: impl Into<Own>) -> Result<Visit, Refused> {
        let own = own.into();
        if self.away_side(own).is_none() || editor.prompt().is_some() {
            return Err(Refused);
        }
        let (tree, kept) = match own {
            Own::Plain => {
                let Away { tree, kept } = self.switch.plain.take().ok_or(Refused)?;
                (tree, kept)
            }
            Own::Space(at) => (self.tree_to_visit(editor, at)?, Vec::new()),
        };
        let selected = editor.tiled().0.id();
        let order = editor.buffers_by_recency();
        let front = match editor.swap_window_tree(tree) {
            Ok(front) => front,
            Err(tree) => {
                match own {
                    Own::Plain => self.switch.plain = Some(Away { tree, kept }),
                    Own::Space(at) if self.spaces[at].entered => self.spaces[at].tree = Some(tree),
                    Own::Space(_) => {}
                }
                return Err(Refused);
            }
        };
        if let Own::Space(at) = own {
            self.spaces[at].entered = true;
        }
        let tree_window = editor.tree_window();
        if editor.tiled().0.id() != tree_window {
            editor.select_window(tree_window);
        }
        Ok(Visit {
            own,
            kept,
            front,
            selected,
            order,
        })
    }

    /// Space `at`'s tree, taken for a visit: its own, else a first entry's.
    fn tree_to_visit(&mut self, editor: &mut Editor, at: usize) -> Result<WindowTree, Refused> {
        let space = &mut self.spaces[at];
        match space.tree.take() {
            Some(tree) => Ok(tree),
            None if space.entered => Err(Refused),
            None => Ok(match self.first_tree(editor, at) {
                Some(tree) => tree,
                None => editor.lone_window_tree(),
            }),
        }
    }

    /// Ends `visit`: closes the prompts it opened, keeps the space's tree as it is now, and
    /// puts the front's back, with its selected window and the order of the buffers.
    pub fn end_visit(&mut self, editor: &mut Editor, visit: Visit) {
        for _ in 0..editor.prompts().len() {
            editor.quit();
        }
        let Visit {
            own,
            kept,
            front,
            selected,
            order,
        } = visit;
        // With no prompt open the swap is taken.
        if let Ok(tree) = editor.swap_window_tree(front) {
            match own {
                Own::Plain => self.switch.plain = Some(Away { tree, kept }),
                Own::Space(at) => {
                    if let Some(space) = self.spaces.get_mut(at) {
                        space.tree = Some(tree);
                    }
                }
            }
        }
        editor.select_window(selected);
        editor.restore_buffer_order(&order);
    }
}

#[cfg(test)]
#[path = "visit_tests.rs"]
mod tests;
