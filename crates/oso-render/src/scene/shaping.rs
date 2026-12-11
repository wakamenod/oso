//! The panes' shaped rows (ADR 0040, ADR 0104): each pane's own, the peeks' (ADR 0263), the
//! store of rows they let go of (ADR 0274), and what the last build shaped, reused and took from
//! the store, for the dev timings.
//!
//! Must not depend on: `capture`, `paint` or a font backend; drawing a pane is the caller's.

use crate::pane::{Pane, PaneId};
use crate::rows::{Rows, Store};

/// Each pane's shaped rows, the peeks', and the store behind them.
#[derive(Default)]
pub(super) struct Shaping {
    /// By pane. A frame's list is short, so a search costs less than a map.
    pub(super) rows: Vec<(PaneId, Rows)>,
    /// The peeks' rows (ADR 0263), by pane, swapped in for a peek's build so the window's
    /// stay as they were. Kept, as the window's are, for the panes of the last peek.
    pub(super) peek_rows: Vec<(PaneId, Rows)>,
    /// Rows the panes let go of, by their input, behind every pane's (ADR 0274).
    store: Store,
    /// The rows the last build shaped, reused and restored.
    work: RowWork,
}

/// The rows one build shaped, those it drew as they were shaped before, and those it took from
/// the store (ADR 0274), over every pane it drew: the frame's counts for the dev timings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RowWork {
    pub(crate) shaped: u64,
    pub(crate) reused: u64,
    pub(crate) restored: u64,
}

impl RowWork {
    /// What `rows` have shaped, reused and restored so far.
    fn of(rows: &Rows) -> Self {
        Self {
            shaped: rows.shaped_count(),
            reused: rows.reused_count(),
            restored: rows.restored_count(),
        }
    }
}

impl Shaping {
    /// Forgets every pane's shaping, and the store's, for when the font changes.
    pub(super) fn invalidate(&mut self) {
        for (_, rows) in self.rows.iter_mut().chain(&mut self.peek_rows) {
            rows.invalidate();
        }
        self.store.clear();
    }

    /// Swaps the window's shaped rows for the peeks', or back (ADR 0263).
    pub(super) fn swap(&mut self) {
        std::mem::swap(&mut self.rows, &mut self.peek_rows);
    }

    /// Rows shaped so far by the panes still here, for tests.
    #[cfg(test)]
    pub(super) fn shaped_count(&self) -> u64 {
        self.rows.iter().map(|(_, rows)| rows.shaped_count()).sum()
    }

    /// The rows the last build shaped, reused and restored.
    pub(super) fn work(&self) -> RowWork {
        self.work
    }

    /// Starts a build of `panes`: the rows of a pane not among them go, a buffer's to the store,
    /// and the counts start again.
    pub(super) fn begin(&mut self, panes: &[Pane<'_>]) {
        self.work = RowWork::default();
        let store = &mut self.store;
        self.rows.retain_mut(|(id, rows)| {
            let stays = panes.iter().any(|pane| pane.id == *id);
            if !stays {
                rows.spill(store);
            }
            stays
        });
    }

    /// Runs `draw` with the rows of pane `id`, new ones if it has none, and the store, and counts
    /// what it shaped, reused and restored.
    pub(super) fn draw<R>(
        &mut self,
        id: PaneId,
        draw: impl FnOnce(&mut Rows, &mut Store) -> R,
    ) -> R {
        let index = match self.rows.iter().position(|(pane, _)| *pane == id) {
            Some(index) => index,
            None => {
                self.rows.push((id, Rows::default()));
                self.rows.len() - 1
            }
        };
        let rows = &mut self.rows[index].1;
        let before = RowWork::of(rows);
        let drawn = draw(rows, &mut self.store);
        let after = RowWork::of(rows);
        self.work.shaped += after.shaped - before.shaped;
        self.work.reused += after.reused - before.reused;
        self.work.restored += after.restored - before.restored;
        drawn
    }
}
