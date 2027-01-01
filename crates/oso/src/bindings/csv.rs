//! The keys of CSV mode (ADR 0384), in a keymap above the global one in a CSV or TSV buffer: `TAB` and
//! `S-TAB` go from field to field, `RET` opens one that is cut, `C-c C-c` shows the
//! text as written or lined up, and `C-c M-w` copies the column.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in a CSV buffer only.
pub const KEYS: &[(&str, &str)] = &[
    ("TAB", "csv-next-field"),
    ("S-TAB", "csv-previous-field"),
    ("RET", "csv-toggle-field"),
    ("C-c C-c", "csv-toggle-table"),
    ("C-c M-w", "csv-copy-column"),
];
