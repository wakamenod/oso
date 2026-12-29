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
//! - **The tree's window is selected** for the visit if the side window or the browser area's
//!   was, so that what runs acts on the space's windows.
//! - **The front comes back as it was:** its selected window and the order of the buffers.
//!   Prompts opened during the visit are closed first, as a tree swaps only with none open.

use oso_core::buffer::BufferId;
use oso_core::editor::{Editor, WindowTree};
use oso_core::window::WindowId;

use super::{Refused, Spaces};

/// The front's part while a space away is in the frame, to give back to [`Spaces::end_visit`].
#[must_use = "a visit must end, or the frame keeps the space's tree"]
#[derive(Debug)]
pub struct Visit {
    at: usize,
    front: WindowTree,
    selected: WindowId,
    order: Vec<BufferId>,
}

impl Spaces {
    /// Puts space `at`'s tree in the frame for a visit, if it is open and away, spaces on or off.
    ///
    /// # Errors
    ///
    /// [`Refused`] if it is not away, or a prompt is open: nothing changed.
    pub fn visit(&mut self, editor: &mut Editor, at: usize) -> Result<Visit, Refused> {
        if self.away_side(at).is_none() || editor.prompt().is_some() {
            return Err(Refused);
        }
        let space = &mut self.spaces[at];
        let tree = match space.tree.take() {
            Some(tree) => tree,
            None if space.entered => return Err(Refused),
            None => match self.first_tree(editor, at) {
                Some(tree) => tree,
                None => editor.lone_window_tree(),
            },
        };
        let selected = editor.tiled().0.id();
        let order = editor.buffers_by_recency();
        let front = match editor.swap_window_tree(tree) {
            Ok(front) => front,
            Err(tree) => {
                let space = &mut self.spaces[at];
                if space.entered {
                    space.tree = Some(tree);
                }
                return Err(Refused);
            }
        };
        self.spaces[at].entered = true;
        let tree_window = editor.tree_window();
        if editor.tiled().0.id() != tree_window {
            editor.select_window(tree_window);
        }
        Ok(Visit {
            at,
            front,
            selected,
            order,
        })
    }

    /// Ends `visit`: closes the prompts it opened, keeps the space's tree as it is now, and
    /// puts the front's back, with its selected window and the order of the buffers.
    pub fn end_visit(&mut self, editor: &mut Editor, visit: Visit) {
        for _ in 0..editor.prompts().len() {
            editor.quit();
        }
        let Visit {
            at,
            front,
            selected,
            order,
        } = visit;
        // With no prompt open the swap is taken.
        if let Ok(tree) = editor.swap_window_tree(front)
            && let Some(space) = self.spaces.get_mut(at)
        {
            space.tree = Some(tree);
        }
        editor.select_window(selected);
        editor.restore_buffer_order(&order);
    }
}

#[cfg(test)]
#[path = "visit_tests.rs"]
mod tests;
