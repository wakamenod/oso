//! What a native session's footer says (ADR 0165, the look, part G2; ADR 0170): the permission
//! mode in force, in the words Claude Code's terminal has for it, the key that switches it, and the
//! model, each as far as the window has room; and what of them, and of what the send key does, the
//! row inside the composer's float has room for ([`Footer::band`], ADR 0308, as amended).
//!
//! Must not depend on: threads, the stream, the UI or how a frame is drawn; plain values.
//!
//! - The mode's words are oso's, after a mark the stream's text cannot hold. What the stream says
//!   stands in them only for a mode oso does not know, behind oso's own words, and is cut.
//! - The mode is never left out: the key goes first, then the model, then where the mode was set, so
//!   that no name the stream gives takes that one's place.
//! - In the composer's float, what the send key does gives way between the key and the model, from
//!   its end; but a warning, that a send takes nothing, outlasts the model.
//! - An agent of opencode's (ADR 0341, step 8.2) stands behind oso's own word, in the quiet tone and none of
//!   a mode's words, whatever its name: a project may call one `auto`.
//! - A mode not known yet says nothing. One that cannot be shown says so, as an alarm.
//! - The model is at the right edge, or in the float after the mode, dim, and holds ASCII alone
//!   (`wire::status_line::readable`). A quiet mode is dim too: what tells its words are their mark
//!   and their place.

use oso_core::minibuffer::{cells_of, cut_to};

use super::sends::{Part, Piece};
use crate::channel::protocol::mode::PermissionMode;

/// The most cells the model takes, and a mode's name that is not oso's.
const MOST: usize = 24;
/// The blank cells before the model, at the least.
const GAP: usize = 1;
/// What says a side question's answer waits to be seen (ADR 0239).
pub const SIDE: &str = "btw ✓";
/// What stands between two things the composer's float says.
pub const BETWEEN: &str = " · ";
/// The blank cells between what its row says at the left and at the right, at the least.
const APART: usize = 2;
/// What is said of a mode no key here gave (ADR 0181).
const STRAYED: &str = " · set by no key here";
/// Of a session on opencode whose own configuration says what runs unasked (ADR 0341).
const OPENCODES_OWN: &str = "⚠ opencode's own permissions";
/// What stands before the name of the agent that answers on opencode, which is not a permission mode.
const AGENT: &str = "agent ";
/// What is said while the mode is being changed, in the key's place.
const CHANGING: &str = " (changing…)";

/// What kind of mode it is, which its colour says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tone {
    /// Everything that would ask, asks; or no mode was said.
    #[default]
    Quiet,
    /// Edits run unasked.
    Edits,
    /// Claude plans.
    Plan,
    /// Claude Code judges what runs unasked.
    Auto,
    /// Anything may run unasked, or oso does not know the mode, or cannot show it.
    Alarm,
}

/// What is known of a session's mode, for its footer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Said<'a> {
    /// A process runs, or starts.
    pub runs: bool,
    /// The mode it said it is in, if it can be shown.
    pub mode: Option<&'a str>,
    /// It said one that cannot.
    pub unshown: bool,
    /// No key here gave it (ADR 0181).
    pub strayed: bool,
    /// Another is asked for, and not said yet.
    pub changing: bool,
}

/// A native session's footer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Footer {
    tone: Tone,
    mode: Measured,
    strayed: bool,
    changing: bool,
    model: Measured,
    /// No key switches the mode, or the agent.
    fixed: bool,
}

/// A text, and the cells it takes, measured as it is made and not in each frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Measured {
    text: String,
    cells: usize,
}

impl Measured {
    fn new(text: String) -> Self {
        let cells = cells_of(&text);
        Self { text, cells }
    }
}

/// A footer's parts, as they fit a window: each whole or empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts<'a> {
    pub tone: Tone,
    pub mode: &'a str,
    pub strayed: &'static str,
    /// What follows in the dim face: the key, or that the mode is being changed.
    pub then: &'a str,
    pub model: &'a str,
    /// The cells the model takes.
    pub model_cells: usize,
}

/// What the row inside a composer's float says in the room it has: the mode, a side question's
/// mark and the model at its left, and what the send key does at its right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Band<'a> {
    pub left: Parts<'a>,
    /// Whether the side question's mark shows.
    pub side: bool,
    /// What shows of what the send key does.
    pub sends: Sends,
}

/// How much shows of what the send key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sends {
    /// Its first parts, this many.
    Parts(usize),
    /// Only the words of its first that warn.
    Warning,
}

/// The cells `part` takes.
fn part_cells(part: &[Piece]) -> usize {
    part.iter().map(|piece| cells_of(piece.text())).sum()
}

/// The words of `sends` that warn, if its first part has some.
pub fn warning(sends: &[Part]) -> Option<&Piece> {
    let mut first = sends.first()?.iter();
    first.find(|piece| matches!(piece, Piece::Warning(_)))
}

impl Footer {
    /// The footer of a session of whose mode `said` is known, and whose model the status line calls
    /// `model`, if it knows one.
    pub fn of(said: Said<'_>, model: &str) -> Self {
        let (tone, mode) = match said.mode {
            _ if !said.runs => (Tone::Quiet, String::new()),
            Some(mode) => words(mode),
            None if said.unshown => (Tone::Alarm, "⚠ mode not shown".to_owned()),
            None => (Tone::Quiet, String::new()),
        };
        let (kept, cut) = cut_to(model, MOST);
        Self {
            tone,
            strayed: said.strayed && said.runs,
            changing: said.changing && said.runs,
            mode: Measured::new(mode),
            model: Measured::new(format!("{kept}{cut}")),
            fixed: false,
        }
    }

    /// It, of a session that asks only what opencode's own configuration has it ask.
    pub fn of_opencodes_own(self) -> Self {
        Self {
            tone: Tone::Alarm,
            mode: Measured::new(OPENCODES_OWN.to_owned()),
            fixed: true,
            ..self
        }
    }

    /// It, of a session on opencode that its agent `name` answers, in the place of a mode or after what
    /// [`Self::of_opencodes_own`] says; `others` if a key goes to another.
    pub fn with_agent(self, name: &str, others: bool) -> Self {
        let (kept, cut) = cut_to(name, MOST);
        let before = match &*self.mode.text {
            "" => String::new(),
            own => format!("{own}{BETWEEN}"),
        };
        Self {
            mode: Measured::new(format!("{before}{AGENT}{kept}{cut}")),
            fixed: !others,
            ..self
        }
    }

    /// All its parts, with `key` after the mode.
    fn whole<'a>(&'a self, key: &'a str) -> Parts<'a> {
        Parts {
            tone: self.tone,
            mode: &self.mode.text,
            strayed: if self.strayed { STRAYED } else { "" },
            then: match () {
                () if self.mode.text.is_empty() => "",
                () if self.changing => CHANGING,
                () if self.fixed => "",
                () => key,
            },
            model: &self.model.text,
            model_cells: self.model.cells,
        }
    }

    /// What the row inside its composer's float says in `columns` cells: its parts, with `side` a side
    /// question's mark, and `sends`. What does not fit goes whole, in this order: the mode's key,
    /// the parts of `sends` from the end, the model, then all of a warning but its words, where the
    /// mode was set or that it changes, the side question's mark and the warning. The mode stays, cut by its pane at
    /// worst; with no mode to say, the model is what stays.
    pub fn band<'a>(
        &'a self,
        columns: usize,
        (key, side): (&'a str, bool),
        sends: &[Part],
    ) -> Band<'a> {
        let whole = self.whole(key);
        let keeps = usize::from(warning(sends).is_some());
        // That the mode is being changed is no key, and stays as where it was set does.
        let no_key = Parts {
            then: if self.changing { whole.then } else { "" },
            ..whole
        };
        let no_model = Parts {
            model: "",
            model_cells: 0,
            ..no_key
        };
        let mode = Parts {
            strayed: "",
            then: "",
            ..no_model
        };
        let band = |left, side, sends| Band { left, side, sends };
        let mut tries = std::iter::once(band(whole, side, Sends::Parts(sends.len())))
            .chain(
                ((keeps..=sends.len()).rev()).map(|parts| band(no_key, side, Sends::Parts(parts))),
            )
            .chain(
                [
                    band(no_model, side, Sends::Parts(keeps)),
                    band(no_model, side, Sends::Warning),
                    band(mode, side, Sends::Warning),
                    band(mode, false, Sends::Warning),
                ]
                .into_iter()
                .filter(|_| keeps > 0),
            )
            .chain([
                band(no_key, side, Sends::Parts(0)),
                band(no_model, side, Sends::Parts(0)),
                band(mode, side, Sends::Parts(0)),
                band(mode, false, Sends::Parts(0)),
            ]);
        // One that says nothing is no choice: with no mode, the model is cut by the pane instead.
        let fits = |band: &Band<'_>| (1..=columns).contains(&band.cells(sends));
        tries.find(fits).unwrap_or_else(|| {
            let left = if self.mode.text.is_empty() {
                no_key
            } else {
                mode
            };
            band(left, false, Sends::Parts(0))
        })
    }

    /// Its parts in `columns` cells, with `key` after the mode while the mode can be switched there.
    pub fn parts<'a>(&'a self, columns: usize, key: &'a str) -> Parts<'a> {
        let mut parts = self.whole(key);
        let (strayed, then) = (parts.strayed, parts.then);
        let model = match self.model.cells {
            0 => 0,
            cells => cells + GAP,
        };
        let room = columns.saturating_sub(self.mode.cells);
        let strayed = cells_of(strayed);
        if cells_of(then) + strayed + model > room {
            parts.then = "";
            if strayed + model > room {
                (parts.model, parts.model_cells) = ("", 0);
                if strayed > room {
                    parts.strayed = "";
                }
            }
        }
        parts
    }
}

impl Band<'_> {
    /// The cells it takes, `sends` what it was made of.
    fn cells(&self, sends: &[Part]) -> usize {
        let mode = [self.left.mode, self.left.strayed, self.left.then];
        let mode = mode.map(cells_of).iter().sum();
        let side = if self.side { cells_of(SIDE) } else { 0 };
        let said = [mode, side, self.left.model_cells];
        let said = said.into_iter().filter(|cells| *cells > 0);
        let left = said.map(|cells| cells + cells_of(BETWEEN)).sum::<usize>();
        let left = left.saturating_sub(cells_of(BETWEEN));
        let right = match self.sends {
            Sends::Warning => warning(sends).map_or(0, |piece| cells_of(piece.text())),
            Sends::Parts(parts) => {
                let said = sends.iter().take(parts).map(|part| part_cells(part));
                said.sum::<usize>() + parts.saturating_sub(1) * cells_of(BETWEEN)
            }
        };
        left + right + if left > 0 && right > 0 { APART } else { 0 }
    }
}

/// The colour and the words of the mode the CLI calls `name`, as its terminal has them (CLI 2.1.331),
/// behind a mark that no text of the stream's here can hold.
fn words(name: &str) -> (Tone, String) {
    let (tone, words) = match (PermissionMode::named(name), name) {
        (Some(PermissionMode::Default), _) => (Tone::Quiet, "⏸ manual mode on"),
        (Some(PermissionMode::AcceptEdits), _) => (Tone::Edits, "▶▶ accept edits on"),
        (Some(PermissionMode::Plan), _) => (Tone::Plan, "⏸ plan mode on"),
        (Some(PermissionMode::Auto), _) => (Tone::Auto, "▶▶ auto mode on"),
        // What oso never sends.
        (None, "bypassPermissions") => (Tone::Alarm, "▶▶ bypass permissions on"),
        (None, "dontAsk") => (Tone::Alarm, "▶▶ don't ask on"),
        (None, other) => {
            let (kept, cut) = cut_to(other, MOST);
            return (Tone::Alarm, format!("⚠ mode {kept}{cut}"));
        }
    };
    (tone, words.to_owned())
}

#[cfg(test)]
mod tests;
