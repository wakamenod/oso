//! The keys of CSV mode (ADR 0384), in a keymap above the global one in a CSV or TSV buffer: `TAB` and
//! `S-TAB` go from field to field, `RET` opens one that is cut, `C-c C-c` shows the
//! text as written or lined up, `C-c M-w` copies the column, and
//! `C-c '` opens a field's value in a buffer of its own, which has keys too, and `C-c ^` and `C-c /` list the rows
//! sorted or some of them, in one that has its own.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in a CSV buffer only.
pub const KEYS: &[(&str, &str)] = &[
    ("TAB", "csv-next-field"),
    ("S-TAB", "csv-previous-field"),
    ("RET", "csv-toggle-field"),
    ("C-c C-c", "csv-toggle-table"),
    ("C-c M-w", "csv-copy-column"),
    ("C-c '", "csv-edit-field"),
    ("C-c ^", "csv-sort"),
    ("C-c /", "csv-filter"),
];

/// Key sequences and the commands they run, in a list of a table's rows only.
pub const LIST: &[(&str, &str)] = &[
    ("TAB", "csv-next-field"),
    ("S-TAB", "csv-previous-field"),
    ("n", "next-line"),
    ("p", "previous-line"),
    ("RET", "csv-list-visit"),
    ("o", "csv-toggle-field"),
    ("s", "csv-sort"),
    ("C-c ^", "csv-sort"),
    ("/", "csv-filter"),
    ("C-c /", "csv-filter"),
    ("g", "csv-list-again"),
    ("q", "quit-window"),
    ("C-c C-c", "csv-toggle-table"),
    ("C-c M-w", "csv-copy-column"),
];

/// Key sequences and the commands they run, in the buffer of a field's value, in place of its mode's: as in a
/// Markdown code block's.
pub const FIELD: &[(&str, &str)] = &[
    ("C-c '", "csv-field-exit"),
    ("C-x C-s", "csv-field-save"),
    ("C-c C-k", "csv-field-abort"),
];

/// A table's keymaps: its buffer's, that of a field's value, and that of a list of its rows.
pub const TABLES: [&[(&str, &str)]; 3] = [KEYS, FIELD, LIST];
