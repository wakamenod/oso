//! An open menu as one line at the bottom of its area (ADR 0371): some of its heads side by side, each
//! `key  label` with a short label, and `? all`, so that the text it works on is seen.
//!
//! Must not depend on: `keymap`, or any GPU or window-system type. It only counts cells.
//!
//! - A menu that names no such heads is never one.
//! - It becomes one once a head that stays has run, and `?` makes it whole. From then on it is as the
//!   person's last `?` left it, until it closes.
//! - Where the line is too narrow for all, its last heads are left out, and `? all` stays.

use super::{Column, Definition, Layout, Row};
use crate::frame::CellRect;
use crate::key::{Key, KeyPress};
use crate::minibuffer::cells_of;

/// The key that makes such a menu whole, and one line again, where none of its heads binds it.
pub const WHOLE: KeyPress = KeyPress::plain(Key::Char('?'));

/// What the line says of it.
pub const WHOLE_LABEL: [&str; 2] = ["?", " all"];

/// The cells between a head and the next, between a key and its label, and at each side.
const BETWEEN: usize = 2;
const GAP: usize = 1;
const SIDE: usize = 1;

/// The line of `definition` on the last row of `area`, in the middle of it.
pub fn strip(definition: &Definition, area: CellRect) -> Layout {
    let whole = WHOLE_LABEL.iter().map(|text| cells_of(text)).sum::<usize>();
    let room = area.columns.saturating_sub(2 * SIDE);
    let mut parts = Vec::new();
    let mut used = whole;
    for (head, label) in definition.strip_heads() {
        let Some(given) = definition.heads().get(*head) else {
            continue;
        };
        let key = cells_of(&given.keys.to_string());
        let label = cells_of(label);
        let cells = key + GAP + label;
        if used + cells + BETWEEN > room {
            break;
        }
        used += cells + BETWEEN;
        parts.push((*head, key, label));
    }
    let outer = CellRect {
        row: area.row + area.rows.saturating_sub(1),
        column: area.column + area.columns.saturating_sub(used + 2 * SIDE) / 2,
        rows: area.rows.min(1),
        columns: (used + 2 * SIDE).min(area.columns),
    };
    let at = |column, columns| CellRect {
        column,
        columns,
        ..outer
    };
    let mut column = outer.column + SIDE;
    let mut columns = Vec::new();
    for (head, key, label) in parts {
        let cells = key + GAP + label;
        columns.push(Column {
            group: 0,
            title: None,
            rule: None,
            rows: vec![Row {
                head,
                cells: at(column, cells),
                key: at(column, key),
                check: None,
                label: at(column + key + GAP, label),
                note: None,
            }],
            more: None,
        });
        column += cells + BETWEEN;
    }
    Layout {
        outer,
        inner: at(
            outer.column + SIDE.min(outer.columns / 2),
            outer.columns.saturating_sub(2 * SIDE),
        ),
        title: at(outer.column, 0),
        prefix: None,
        line: None,
        columns,
        quit: (whole <= room).then(|| at(column, whole)),
    }
}

#[cfg(test)]
mod tests;
