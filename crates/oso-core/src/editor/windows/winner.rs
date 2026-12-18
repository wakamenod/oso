//! Layout undo, as Emacs's `winner-mode` (ADR 0280): the layouts a tree of tiled windows has
//! been in, kept with the tree, so that each space, a zoom and the review layout have their own,
//! and going back and forth through them.
//!
//! Must not depend on: `command`, `keymap` or the host's window. Which command came before is
//! the caller's to know only through [`Editor::begin_command`] and [`Editor::end_command`].
//!
//! A layout is the tree's shape and weights, which window is in each leaf, and the buffer each
//! shows; the window selected goes with it but is no change of its own. It is recorded as a
//! command begins and as it ends when it differs from the newest, and never under a prompt. A
//! window an entry names that leaves the tree is kept, without its wrap, until no entry names
//! it, so that a restore brings it back under its own id, with what it held.

use std::collections::VecDeque;
use std::fmt;

use super::super::Editor;
use crate::buffer::BufferId;
use crate::frame::{self, Splits};
use crate::window::{Window, WindowId};

/// The most layouts a tree keeps, as Emacs's `winner-ring-size`.
const DEPTH: usize = 200;

/// `winner-undo` or `winner-redo` did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoLayout {
    /// No layout before the one shown can be shown.
    NoFurther,
    /// `winner-redo` not straight after `winner-undo`.
    NotAfterUndo,
    /// A prompt is open: what it acts on keeps its window.
    Prompt,
}

impl fmt::Display for NoLayout {
    /// As Emacs's `winner-undo` and `winner-redo` say it, and the window commands in a prompt.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoFurther => "No further window configuration undo information",
            Self::NotAfterUndo => "Previous command was not a `winner-undo'",
            Self::Prompt => "Not in the minibuffer",
        })
    }
}

impl std::error::Error for NoLayout {}

/// One layout of the tree.
#[derive(Clone)]
struct Entry {
    splits: Splits,
    /// Each leaf's window and the buffer it showed, in the tree's order.
    leaves: Vec<(WindowId, BufferId)>,
    /// The tree's window selected while it was the layout.
    selected: WindowId,
}

/// The layouts of one tree, the oldest first, and the windows they name that left it.
#[derive(Default)]
pub(in crate::editor) struct Layouts {
    entries: VecDeque<Entry>,
    /// Windows an entry names that are out of the tree, without their wraps.
    kept: Vec<Window>,
    /// While undos run: the entry shown.
    run: Option<usize>,
    /// The layout as the command after an undo began, recorded once it is no undo.
    reached: Option<Entry>,
    /// An undo ran in the command.
    stepped: bool,
}

impl fmt::Debug for Layouts {
    /// How many, and nothing of what they show: a buffer may hold secrets (ADR 0063).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Layouts")
            .field("entries", &self.entries.len())
            .field("kept", &self.kept.len())
            .field("run", &self.run)
            .finish_non_exhaustive()
    }
}

impl Layouts {
    /// Whether an entry names the window `id`.
    fn names(&self, id: WindowId) -> bool {
        (self.entries.iter()).any(|entry| entry.leaves.iter().any(|(leaf, _)| *leaf == id))
    }

    /// Adds `entry` as the newest, dropping the oldest past [`DEPTH`] and the windows only it
    /// named.
    fn push(&mut self, entry: Entry) {
        self.entries.push_back(entry);
        if self.entries.len() > DEPTH {
            self.entries.pop_front();
            let kept = std::mem::take(&mut self.kept);
            self.kept = kept
                .into_iter()
                .filter(|window| self.names(window.id()))
                .collect();
        }
    }

    /// Keeps `window`, out of the tree now, without its wrap, if an entry names it.
    pub(in crate::editor) fn keep(&mut self, mut window: Window) {
        if self.names(window.id()) && !self.kept.iter().any(|kept| kept.id() == window.id()) {
            window.drop_wrap();
            self.kept.push(window);
        }
    }

    /// Ends a run of undos.
    fn end_run(&mut self) {
        self.run = None;
        self.reached = None;
        self.stepped = false;
    }
}

impl Editor {
    /// The tree's layout now.
    fn layout_now(&self) -> Entry {
        let leaves = (self.splits.iter())
            .filter_map(|id| self.window_by_id(id).map(|window| (id, window.buffer())))
            .collect();
        Entry {
            splits: self.splits.clone(),
            leaves,
            selected: self.tree_id(),
        }
    }

    /// Whether the tree shows `entry`'s layout, the selection aside. Allocates nothing.
    fn shows_layout(&self, entry: &Entry) -> bool {
        self.splits.same_tree(&entry.splits)
            && (entry.leaves.iter()).all(|&(id, buffer)| {
                self.window_by_id(id)
                    .is_some_and(|window| window.buffer() == buffer)
            })
    }

    /// Records the layout as the newest when it differs from it, or else the window selected
    /// in it.
    fn record_layout(&mut self) {
        match self.layouts.entries.back() {
            Some(newest) if self.shows_layout(newest) => {
                let selected = self.tree_id();
                if let Some(newest) = self.layouts.entries.back_mut() {
                    newest.selected = selected;
                }
            }
            _ => {
                let entry = self.layout_now();
                self.layouts.push(entry);
            }
        }
    }

    /// As a command begins (`end` false) or ends: records the layout, unless a prompt is open
    /// or undos run. The first command after a run that is no undo ends the run, and records
    /// the layout the run reached, then its own.
    pub(in crate::editor) fn note_layout(&mut self, end: bool) {
        if self.layouts.run.is_some() {
            if !end {
                if self.prompts.is_empty() {
                    self.layouts.reached = Some(self.layout_now());
                }
                return;
            }
            if std::mem::take(&mut self.layouts.stepped) {
                self.layouts.reached = None;
                return;
            }
            let reached = self.layouts.reached.take();
            self.layouts.end_run();
            if let Some(reached) = reached
                && (self.layouts.entries.back()).is_none_or(|newest| !same(newest, &reached))
            {
                self.layouts.push(reached);
            }
        }
        if self.prompts.is_empty() {
            self.record_layout();
        }
    }

    /// Ends a run of undos and records the layout, before the tree leaves the frame with its
    /// layouts.
    pub(in crate::editor) fn settle_layouts(&mut self) {
        self.layouts.end_run();
        if self.prompts.is_empty() {
            self.record_layout();
        }
    }

    /// `winner-undo` (ADR 0280): shows the tree's layout before the one a run of undos shows,
    /// or before the newest, skipping one that looks as the frame does or that would keep no
    /// window. Windows that left the tree come back under their names; a window whose buffer
    /// was killed stays out. Returns how many layouts back it is, and how many there are
    /// before the newest.
    ///
    /// # Errors
    ///
    /// [`NoLayout::NoFurther`] at the oldest, the run kept; [`NoLayout::Prompt`] while a
    /// prompt is open. Nothing changes.
    pub fn winner_undo(&mut self) -> Result<(usize, usize), NoLayout> {
        if !self.prompts.is_empty() {
            return Err(NoLayout::Prompt);
        }
        let start = match self.layouts.run {
            Some(at) => at,
            None => {
                self.settle_layouts();
                self.layouts.entries.len().saturating_sub(1)
            }
        };
        self.layouts.stepped = true;
        let newest = self.layouts.entries.len().saturating_sub(1);
        for at in (0..start).rev() {
            let Some(splits) = self.layout_splits(at) else {
                continue;
            };
            if !self.shows_splits(&splits, at) {
                self.restore_layout(at, splits);
                self.layouts.run = Some(at);
                return Ok((newest - at, newest));
            }
        }
        if self.layouts.run.is_none() {
            self.layouts.stepped = false;
        }
        Err(NoLayout::NoFurther)
    }

    /// `winner-redo` (ADR 0280): straight after `winner-undo`, shows the layout from before
    /// the run of undos again, and ends the run.
    ///
    /// # Errors
    ///
    /// [`NoLayout::NotAfterUndo`] after anything else; [`NoLayout::Prompt`] while a prompt is
    /// open. Nothing changes.
    pub fn winner_redo(&mut self) -> Result<(), NoLayout> {
        if !self.prompts.is_empty() {
            return Err(NoLayout::Prompt);
        }
        if self.layouts.run.is_none() {
            return Err(NoLayout::NotAfterUndo);
        }
        self.layouts.end_run();
        let newest = self.layouts.entries.len().saturating_sub(1);
        if let Some(splits) = self.layout_splits(newest)
            && !self.shows_splits(&splits, newest)
        {
            self.restore_layout(newest, splits);
        }
        Ok(())
    }

    /// Whether the tree is `splits`, the entry `at`'s tree as [`Editor::layout_splits`] gives
    /// it, each window showing the buffer the entry says.
    fn shows_splits(&self, splits: &Splits, at: usize) -> bool {
        let entry = &self.layouts.entries[at];
        self.splits.same_tree(splits)
            && (entry.leaves.iter())
                .filter(|(id, _)| splits.contains(*id))
                .all(|&(id, buffer)| {
                    self.window_by_id(id)
                        .is_some_and(|window| window.buffer() == buffer)
                })
    }

    /// Puts the entry `at`'s layout in the frame, as `splits`, its tree less the windows that
    /// cannot come back ([`Editor::layout_splits`]).
    fn restore_layout(&mut self, at: usize, splits: Splits) {
        let entry = self.layouts.entries[at].clone();
        self.isearch_exit();
        self.window_moves_on();
        self.note_secret_shown();
        // The side window, a docked window or the browser area's stays selected.
        let outside = self.side_selected() || self.dock_selected() || self.area_selected();
        let selected_outside = outside.then(|| self.tiled_id());
        let leaving: Vec<WindowId> = (self.splits.iter())
            .filter(|id| !splits.contains(*id))
            .collect();
        for pair in self.splits.pairs() {
            if !splits.pairs().contains(&pair) {
                self.forget_pair(pair[0]);
            }
        }
        self.splits = splits;
        for id in leaving {
            self.drop_window(id);
        }
        let mut back = Vec::new();
        let leaves: Vec<WindowId> = self.splits.iter().collect();
        for id in leaves {
            if self.window_index(id).is_none()
                && let Some(at) = self.layouts.kept.iter().position(|kept| kept.id() == id)
            {
                let window = self.layouts.kept.remove(at);
                back.push(self.insert_tree_window(window));
            }
        }
        for &index in &back {
            // No pane is made again here: the window selected may show a buffer that went.
            self.settle_buffer(index, &[]);
        }
        for &(id, buffer) in &entry.leaves {
            if let Some(index) = self.window_index(id)
                && self.windows[index].buffer() != buffer
                && self.buffer(buffer).is_some()
            {
                self.window_shows_unrecorded(index, buffer);
            }
        }
        for id in back
            .iter()
            .map(|&index| self.windows[index].id())
            .collect::<Vec<_>>()
        {
            if let Some(index) = self.window_index(id) {
                self.settle_view(index);
            }
        }
        match selected_outside {
            Some(id) => self.make_tiled(id),
            None if self.splits.contains(entry.selected) => self.make_tiled(entry.selected),
            None => {}
        }
        self.set_split_gutter();
        self.lay_out(self.frame.size());
        self.fit_gutter();
        self.note_secret_shown();
    }

    /// The tree of the entry `at`, less the windows that cannot come back: those whose
    /// buffer was killed, or that are neither in the tree nor kept. A pair the frame no
    /// longer holds comes back as two windows of their own. `None` when no window is left, or
    /// the only one left is a pair that went.
    fn layout_splits(&self, at: usize) -> Option<Splits> {
        let entry = &self.layouts.entries[at];
        let can = |id: WindowId, buffer: BufferId| {
            self.buffer(buffer).is_some()
                && (self.splits.contains(id) || self.layouts.kept.iter().any(|w| w.id() == id))
        };
        let gone: Vec<WindowId> = (entry.leaves.iter())
            .filter(|&&(id, buffer)| !can(id, buffer))
            .map(|&(id, _)| id)
            .collect();
        let mut splits = entry.splits.clone();
        // In the cells the frame shows now, beside its side window and browser area and as
        // cards while they are on, for the weights the changes below set, so a window goes as
        // `C-x 0` takes it out (ADR 0280). They read each window's outer cells and divider,
        // which neither its gutter nor its status row moves (ADR 0300).
        let mut laid = self.frame.clone();
        let tree = (&splits, self.side_columns(), self.area.columns());
        frame::layout_into(&mut laid, self.frame.size(), tree, entry.selected, |_| 0);
        for pair in splits.pairs() {
            if self.pair_of(pair[0]) != Some(pair[1]) {
                splits.break_pair(pair[0], &laid);
            }
        }
        for &id in &gone {
            if !splits.remove(id, &laid) {
                return None;
            }
        }
        // A pair that is the whole frame stays, as the only window does.
        let whole = splits.iter().all(|id| !gone.contains(&id));
        whole.then_some(splits)
    }

    /// Adds `window`, which the tree holds again, after the other tiled windows, selected
    /// the least recently, and wraps it. Returns its index.
    fn insert_tree_window(&mut self, window: Window) -> usize {
        let id = window.id();
        let count = self.tiled_count();
        self.windows.insert(count, window);
        if self.selected >= count {
            self.selected += 1;
        }
        self.recent.push(id);
        count
    }
}

/// Whether two layouts are the same, the selection aside.
fn same(one: &Entry, other: &Entry) -> bool {
    one.splits.same_tree(&other.splits) && one.leaves == other.leaves
}

#[cfg(test)]
#[path = "winner_tests.rs"]
mod tests;
