//! The session switches' lists (ADR 0121, ADR 0136, as amended): `session-switch`'s every
//! session and `space-session-switch`'s the space in front's, in the order given: the space in
//! front's first, each group by its buffers' order, the one shown last first and the one the
//! tree's selected window shows last, so that `RET` alone shows the session the person was at
//! before. That order moves with the buffer selected, so the lists are made again once another
//! is.
//!
//! Must not depend on: how a frame is drawn, or key presses.

use std::collections::HashMap;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;

use super::placing::tree_buffer_of;
use crate::app::App;
use crate::commands::agent_sessions::{SESSIONS_LIST, SPACE_SESSIONS_LIST};
use crate::sessions::list::{Entry, Key};

/// A session's row in the switches: whether it is the space in front's, whether the tree's
/// selected window shows it, its buffer's place in the buffers' order, and its candidates, of
/// every space's and of the one in front's.
struct Row {
    here: bool,
    selected: bool,
    rank: usize,
    every: Candidate,
    front: Candidate,
}

impl App {
    /// Gives the switches their lists, made from `entries`.
    pub(super) fn switch_lists(&mut self, entries: &[Entry]) {
        let selected = tree_buffer_of(&self.editor);
        self.watch.switches_for = selected;
        let rank: HashMap<BufferId, usize> = (self.editor.buffers_by_recency().into_iter())
            .enumerate()
            .map(|(rank, buffer)| (buffer, rank))
            .collect();
        let front = (self.watch.spaces.current())
            .and_then(|at| self.watch.spaces.get(at))
            .map(|space| space.id().clone());
        let rows = entries.iter().filter(|entry| !entry.archived);
        let rows = rows.filter_map(|entry| {
            let Key::Hosted(key) = entry.key else {
                return None;
            };
            let buffer = self.hosting.table().get(key)?.buffer?;
            let name = self.editor.buffer(buffer)?.name();
            // The space is named only where every space's sessions are listed.
            let mut tail = String::new();
            for part in entry.branch.as_deref().into_iter().chain([entry.said()]) {
                if !part.is_empty() {
                    tail.push_str(" · ");
                    tail.push_str(part);
                }
            }
            let state = entry.state;
            Some(Row {
                here: front.is_some() && entry.space_id == front,
                selected: Some(buffer) == selected,
                rank: rank.get(&buffer).copied().unwrap_or(usize::MAX),
                every: Candidate::new(name, "", format!("{state} · {}{tail}", entry.space)),
                front: Candidate::new(name, "", format!("{state}{tail}")),
            })
        });
        let (every, here) = ordered(rows.collect());
        self.editor.set_listed(SESSIONS_LIST, every);
        self.editor.set_listed(SPACE_SESSIONS_LIST, here);
    }

    /// Whether the tree's selected window shows another buffer than when the switches' lists
    /// were made, which moves their order.
    pub(super) fn switch_order_moved(&self) -> bool {
        tree_buffer_of(&self.editor) != self.watch.switches_for
    }
}

/// The lists of `rows`: every space's, the space in front's first; and the space in front's
/// alone. Each group by the buffers' order, the selected window's last.
fn ordered(mut rows: Vec<Row>) -> (Arc<[Candidate]>, Arc<[Candidate]>) {
    rows.sort_by_key(|row| (!row.here, row.selected, row.rank));
    let mut every = Vec::with_capacity(rows.len());
    let mut here = Vec::new();
    for row in rows {
        if row.here {
            here.push(row.front);
        }
        every.push(row.every);
    }
    (every.into(), here.into())
}

#[cfg(test)]
mod tests {
    use oso_core::complete::Candidate;

    use super::{Row, ordered};

    fn row(name: &str, here: bool, selected: bool, rank: usize) -> Row {
        Row {
            here,
            selected,
            rank,
            every: Candidate::new(name, "", ""),
            front: Candidate::new(name, "", ""),
        }
    }

    fn names(list: &[Candidate]) -> Vec<&str> {
        list.iter().map(Candidate::text).collect()
    }

    #[test]
    fn the_space_in_front_comes_first_the_one_shown_last_first_the_selected_one_last() {
        let (every, here) = ordered(vec![
            row("away-old", false, false, 9),
            row("here-selected", true, true, 0),
            row("away-new", false, false, 1),
            row("here-old", true, false, 7),
            row("here-new", true, false, 2),
            row("no-place", true, false, usize::MAX),
        ]);
        assert_eq!(
            names(&every),
            [
                "here-new",
                "here-old",
                "no-place",
                "here-selected",
                "away-new",
                "away-old"
            ]
        );
        assert_eq!(
            names(&here),
            ["here-new", "here-old", "no-place", "here-selected"]
        );
    }

    #[test]
    fn with_no_space_in_front_every_session_is_listed_and_none_here() {
        let (every, here) = ordered(vec![row("b", false, false, 3), row("a", false, false, 1)]);
        assert_eq!(names(&every), ["a", "b"]);
        assert!(here.is_empty());
    }
}
