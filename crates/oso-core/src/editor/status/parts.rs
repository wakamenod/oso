//! The modeline's texts split for their faces: the language server's counts by severity (ADR
//! 0138), and the state around a native session's usage, in its severity's face (ADR 0165, part
//! 3a, amended); and the state and the name in the parts a header draws apart (ADR 0300).
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.

use std::ops::Range;

use super::cut::text_cells;
use super::state::StateAt;
use super::{GAP, Status};
use crate::diagnostic::Severity;

/// [`Status::state`] in the parts a header draws apart (ADR 0300). They make up the state, in
/// order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateSplit<'a> {
    /// Before the mode: a load's progress, the position and the cursors, or a PDF's page.
    pub before: &'a str,
    /// The buffer's mode, such as `Rust`, `Term` or `Session`, or nothing.
    pub mode: &'a str,
    /// After the mode and before the encoding: a terminal's or a session's note, or a listing's
    /// order, with a native session's usage apart in its severity, as [`Status::state_parts`]
    /// splits it. With no mode, all of the state but an encoding.
    pub note: [(&'a str, Option<Severity>); 3],
    /// The encoding and line endings, such as `UTF-8 LF`, or nothing.
    pub encoding: &'a str,
    /// After the encoding: `Def` while a keyboard macro records, or a review's state.
    pub after: &'a str,
}

impl Status {
    /// The modeline as one string.
    pub fn modeline(&self) -> String {
        format!(
            "{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}{}",
            self.sign.mark(),
            self.sign.text(),
            self.agent,
            self.dictation,
            self.sessions,
            self.warnings,
            self.name,
            self.project,
            self.restricted,
            self.space,
            self.lsp,
            self.lsp_counts,
            self.flutter,
            self.on_save,
            self.run,
            self.debug,
            self.waits,
            self.state,
            self.region,
            self.page
        )
    }

    /// The cells of all but the name, whose `marker` counts too.
    pub(super) fn cells_beside_name(&self, marker: &str) -> usize {
        // These parts are ASCII, so their bytes are their cells.
        text_cells(self.sign.mark())
            + text_cells(self.sign.text())
            + self.agent.len()
            + text_cells(self.dictation)
            + text_cells(&self.sessions)
            + self.warnings.len()
            + marker.len()
            + 1
            + GAP.len()
            + text_cells(&self.project)
            + self.restricted.len()
            + text_cells(&self.space)
            + self.lsp.len()
            + self.lsp_counts.len()
            + text_cells(&self.flutter)
            + self.on_save.len()
            + text_cells(&self.run)
            + text_cells(&self.debug)
            + self.waits.len()
            + self.region.len()
            + text_cells(&self.state)
    }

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

    /// [`Self::state`] but for the words of the buffer's text in it, what a CSV file calls a column (ADR
    /// 0384): in two, what is before them and what is after.
    pub fn state_in_own_words(&self) -> [&str; 2] {
        let column = self.state_at.column.clone();
        match (self.state.get(..column.start), self.state.get(column.end..)) {
            (Some(before), Some(after)) if !column.is_empty() => [before, after],
            _ => [&self.state, ""],
        }
    }

    /// [`Self::state`] in the parts a header draws apart (ADR 0300). All of it is in
    /// [`StateSplit::before`], rather than a panic, if the text was changed since it was made.
    pub fn state_split(&self) -> StateSplit<'_> {
        let state = self.state.as_str();
        let whole = StateSplit {
            before: state,
            ..StateSplit::default()
        };
        let StateAt { mode, encoding, .. } = &self.state_at;
        let encoding = if encoding.is_empty() {
            state.len()..state.len()
        } else {
            encoding.clone()
        };
        let parts = (
            state.get(..mode.start),
            state.get(mode.clone()),
            state.get(mode.end..encoding.start),
            state.get(encoding.clone()),
            state.get(encoding.end..),
        );
        let (Some(before), Some(mode_text), Some(note), Some(code), Some(after)) = parts else {
            return whole;
        };
        let note = match &self.state_tone {
            Some((toned, severity)) if toned.start >= mode.end && toned.end <= encoding.start => {
                let (start, end) = (toned.start - mode.end, toned.end - mode.end);
                match (note.get(..start), note.get(start..end), note.get(end..)) {
                    (Some(a), Some(b), Some(c)) => [(a, None), (b, Some(*severity)), (c, None)],
                    _ => [(note, None), ("", None), ("", None)],
                }
            }
            _ => [(note, None), ("", None), ("", None)],
        };
        StateSplit {
            before,
            mode: mode_text,
            note,
            encoding: code,
            after,
        }
    }

    /// [`Self::name`] in two: its marker, `--`, `**`, `%%` or `%*` as Emacs's, and the name as
    /// cut, without the blanks around it. Both are empty for a buffer whose note names it.
    pub fn name_parts(&self) -> (&str, &str) {
        let name = self.name.trim_end_matches(' ');
        let marker = name.get(..2).unwrap_or_default();
        (
            marker,
            name.get(2..).unwrap_or_default().trim_start_matches(' '),
        )
    }
}
