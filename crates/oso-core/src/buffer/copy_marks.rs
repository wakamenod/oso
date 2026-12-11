//! What a terminal's copy marks in its text (ADR 0203): where each prompt's input starts, as
//! OSC 133 marked them, for copy mode's `C-a` and its moves between prompts, and its terminal's
//! columns, where its rows break (ADR 0268, step 2). A copy is never edited, so the offsets
//! stay where they were put.
//!
//! Must not depend on: `window`, `editor` or `command`.

use super::{Buffer, BufferId, Mode};
use crate::display_map::wrap_map::WrapRule;

/// Offsets in a terminal's copy's text, and its terminal's width.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyMarks {
    /// Where each prompt's input starts, in order.
    pub prompts: Vec<usize>,
    /// Its terminal's columns when it was read; 0 if unknown, which breaks rows at words.
    pub columns: usize,
    /// Its terminal's buffer, whose name and note its modeline says (ADR 0268, step 2).
    pub terminal: Option<BufferId>,
}

impl Buffer {
    /// What this copy marks, if it is a terminal's copy and its host gave them.
    pub fn copy_marks(&self) -> Option<&CopyMarks> {
        self.copy_marks.as_deref()
    }

    /// Where its rows break: a copy's at its terminal's columns (ADR 0268), a native
    /// session's transcript's indented (ADR 0165), any other's at words (ADR 0100).
    pub(crate) fn wrap_rule(&self) -> WrapRule {
        let columns = self.copy_marks().map_or(0, |marks| marks.columns);
        if columns > 0 {
            WrapRule::Column(columns)
        } else if self.is_native_session() {
            WrapRule::Indented
        } else {
            WrapRule::Words
        }
    }

    /// Keeps `marks`, clamped to the text and in order, for a terminal's copy only.
    pub(crate) fn set_copy_marks(&mut self, mut marks: CopyMarks) {
        if self.mode() != Mode::TerminalCopy {
            return;
        }
        let len = self.text().len();
        marks.prompts.retain(|&at| at <= len);
        marks.prompts.sort_unstable();
        marks.prompts.dedup();
        self.copy_marks = Some(Box::new(marks));
    }
}

#[cfg(test)]
mod tests {
    use super::{Buffer, CopyMarks, Mode};

    #[test]
    fn only_a_copy_keeps_marks_clamped_and_in_order() {
        let mut copy = Buffer::internal("*terminal* (copy)");
        copy.set_internal_mode(Mode::TerminalCopy);
        let marks = CopyMarks {
            prompts: vec![4, 0, 4, 99],
            ..CopyMarks::default()
        };
        copy.set_copy_marks(marks.clone());
        let kept = copy.copy_marks().expect("kept");
        assert_eq!(kept.prompts, [0], "in order, once, within the text");
        let mut other = Buffer::internal("*Messages*");
        other.set_copy_marks(marks);
        assert!(other.copy_marks().is_none());
    }
}
