//! Default key bindings of a date prompt's calendar (ADR 0193).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// The keys of a date prompt, over the minibuffer's, as `org-read-date`'s (ADR 0193): each moves
/// the calendar's day and writes it into the answer.
pub const DATE: &[(&str, &str)] = &[
    ("S-<left>", "calendar-backward-day"),
    ("S-<right>", "calendar-forward-day"),
    ("S-<up>", "calendar-backward-week"),
    ("S-<down>", "calendar-forward-week"),
    ("M-S-<left>", "calendar-backward-month"),
    ("M-S-<right>", "calendar-forward-month"),
    ("<", "calendar-backward-month"),
    (">", "calendar-forward-month"),
];
