//! The modeline's texts split for their faces: the language server's counts by severity (ADR
//! 0138), and the state around a native session's usage, in its severity's face (ADR 0165, part
//! 3a, amended).
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.

use std::ops::Range;

use super::Status;
use crate::diagnostic::Severity;

impl Status {
    /// [`Self::lsp_counts`] in three, each for its severity's face: ` E2`, ` W5`, then ` I1` with
    /// the gap after it, which no face shows. A count that is zero is empty.
    pub fn count_parts(&self) -> [(&str, Severity); 3] {
        let [warnings, information] = self.count_starts;
        // Nothing, rather than a panic, if the text was changed since it was made.
        let part = |range: Range<usize>| self.lsp_counts.get(range).unwrap_or_default();
        [
            (part(0..warnings), Severity::Error),
            (part(warnings..information), Severity::Warning),
            (
                part(information..self.lsp_counts.len()),
                Severity::Information,
            ),
        ]
    }

    /// [`Self::state`] in three: what is before a native session's toned usage, the usage with
    /// the severity whose face draws it, and what is after it. With nothing toned, all of it is
    /// first, and the others are empty.
    pub fn state_parts(&self) -> [(&str, Option<Severity>); 3] {
        let whole = [(self.state.as_str(), None), ("", None), ("", None)];
        let Some((range, severity)) = &self.state_tone else {
            return whole;
        };
        // All of it in the modeline's face, rather than a panic, if the text was changed since.
        let state = &self.state;
        match (
            state.get(..range.start),
            state.get(range.clone()),
            state.get(range.end..),
        ) {
            (Some(before), Some(toned), Some(after)) => {
                [(before, None), (toned, Some(*severity)), (after, None)]
            }
            _ => whole,
        }
    }
}
