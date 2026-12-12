//! Where a mouse press goes (ADR 0120, step 4b-2; ADR 0183): dropped while oso holds input, the
//! window it selects, point in a text buffer, a selection of a terminal's cells, or a report to
//! its program.
//!
//! Must not depend on: the app; this is a plain function of what the press met.

/// Where a press goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PressGoes {
    /// oso holds input: nothing happens.
    Dropped,
    /// It only selects the window under it.
    SelectWindow,
    /// It selects the text buffer's window under it, and moves point to its cell (ADR 0183).
    Point,
    /// It begins a selection of cells.
    Selection,
    /// The program gets it.
    Report,
    /// Nothing more: a text window, or no terminal's text, under a selected window.
    Nothing,
}

/// What a press does: oso `holding` input, on a window `selected` or not, of a `terminal` or
/// not, over its text or not (`in_text`), for a program that wants `reports`, with `shift`
/// held, of the `left` button or another.
pub(super) fn route_press(
    holding: bool,
    selected: bool,
    terminal: bool,
    in_text: bool,
    reports: bool,
    shift: bool,
    left: bool,
) -> PressGoes {
    if holding {
        PressGoes::Dropped
    } else if !terminal && in_text && left && !shift {
        PressGoes::Point
    } else if !selected {
        PressGoes::SelectWindow
    } else if !terminal || !in_text {
        PressGoes::Nothing
    } else if reports && !shift {
        PressGoes::Report
    } else if left {
        PressGoes::Selection
    } else {
        PressGoes::Nothing
    }
}
