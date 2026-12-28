//! What a window keeps of how a display came to show a buffer in it, for `q` (ADR 0245), as
//! Emacs's `quit-restore` and `quit-restore-prev` window parameters: whether the window was
//! made for it or reused, the buffer it showed before, and the window selected then.
//!
//! Must not depend on: `editor` or `frame`; the window only keeps the records, and the editor
//! acts on them.
//!
//! - A display leaves a record waiting for its buffer. The window's first show of another
//!   buffer names it; a record that waits as the next command begins is settled then.
//! - Any other show of another buffer forgets every record, as does a split's new window,
//!   which starts with none.

use super::{Window, WindowId};
use crate::buffer::BufferId;

/// How a window came to show what a display showed in it (ADR 0245).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Came {
    /// Split off for it: `q` deletes the window.
    Made,
    /// There already, showing `before`: `q` shows that buffer again.
    Reused { before: BufferId },
}

/// One display's record, once it names the buffer shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct QuitRestore {
    pub(crate) came: Came,
    /// The window selected when the display picked this one.
    pub(crate) selected: WindowId,
    /// The buffer the display showed.
    pub(crate) shown: BufferId,
}

/// A display's record before the window shows its buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Waiting {
    came: Came,
    selected: WindowId,
}

/// A window's records: the first display's, and a later one's that reused the window while
/// the first held, as Emacs's `quit-restore-prev`; and one waiting for its buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct QuitRestores {
    first: Option<QuitRestore>,
    prev: Option<QuitRestore>,
    waiting: Option<Waiting>,
}

impl QuitRestores {
    /// The records once the window shows `buffer`, another than it showed: a waiting record
    /// names it, else every record is forgotten.
    fn shown(self, buffer: BufferId) -> Self {
        let Some(waiting) = self.waiting else {
            return Self::default();
        };
        let named = QuitRestore {
            came: waiting.came,
            selected: waiting.selected,
            shown: buffer,
        };
        match waiting.came {
            Came::Made => Self {
                first: Some(named),
                ..Self::default()
            },
            Came::Reused { .. } if self.first.is_some() => Self {
                first: self.first,
                prev: Some(named),
                waiting: None,
            },
            Came::Reused { .. } => Self {
                first: Some(named),
                ..Self::default()
            },
        }
    }
}

impl Window {
    /// The first display's record, and that of a later one that reused the window while the
    /// first held (ADR 0245).
    pub(crate) fn quit_restore(&self) -> (Option<QuitRestore>, Option<QuitRestore>) {
        (self.quit_restores.first, self.quit_restores.prev)
    }

    /// Notes that a display picked this window, `made` for it or reused, while `selected` was
    /// selected. The record waits for the buffer the window shows next.
    pub(crate) fn note_display(&mut self, made: bool, selected: WindowId) {
        let came = if made {
            Came::Made
        } else {
            Came::Reused {
                before: self.buffer,
            }
        };
        self.quit_restores.waiting = Some(Waiting { came, selected });
    }

    /// Settles a record still waiting as the next command begins: a made window's names the
    /// buffer the window shows; a reused one's updates the selected window of a record that
    /// names that buffer, as Emacs's `same`, and is dropped. Returns whether one waited.
    pub(crate) fn settle_display(&mut self) -> bool {
        let Some(waiting) = self.quit_restores.waiting.take() else {
            return false;
        };
        let records = &mut self.quit_restores;
        match waiting.came {
            Came::Made => {
                *records = QuitRestores {
                    first: Some(QuitRestore {
                        came: Came::Made,
                        selected: waiting.selected,
                        shown: self.buffer,
                    }),
                    ..QuitRestores::default()
                };
            }
            Came::Reused { .. } => {
                let names = [&mut records.prev, &mut records.first]
                    .into_iter()
                    .flatten()
                    .find(|record| record.shown == self.buffer);
                if let Some(record) = names
                    && waiting.selected != self.id
                {
                    record.selected = waiting.selected;
                }
            }
        }
        true
    }

    /// Keeps `first` as its only record, as `q` keeps the first display's after the show of
    /// the later one's buffer before forgot both.
    pub(crate) fn keep_quit_restore(&mut self, first: Option<QuitRestore>) {
        self.quit_restores = QuitRestores {
            first,
            ..QuitRestores::default()
        };
    }

    /// The records of a window whose `from` gives its place to `to`, which stands for it: what
    /// named one names the other.
    pub(crate) fn quit_restores_for(&self, from: BufferId, to: BufferId) -> QuitRestores {
        let named = |record: Option<QuitRestore>| {
            record.map(|record| QuitRestore {
                shown: if record.shown == from {
                    to
                } else {
                    record.shown
                },
                ..record
            })
        };
        QuitRestores {
            first: named(self.quit_restores.first),
            prev: named(self.quit_restores.prev),
            waiting: None,
        }
    }

    pub(crate) fn set_quit_restores(&mut self, records: QuitRestores) {
        self.quit_restores = records;
    }

    /// The records once the window shows `buffer`, which it did not show (see the module).
    pub(super) fn quit_restores_after_show(&mut self, buffer: BufferId) -> QuitRestores {
        std::mem::take(&mut self.quit_restores).shown(buffer)
    }
}

#[cfg(test)]
#[path = "quit_restore_tests.rs"]
mod tests;
