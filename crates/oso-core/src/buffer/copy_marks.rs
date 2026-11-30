//! What a terminal's copy marks in its text (ADR 0203): where each prompt's input starts, as
//! OSC 133 marked them, for copy mode's `C-a` and its moves between prompts. A copy is never edited, so the offsets stay where they were put.
//!
//! Must not depend on: `window`, `editor` or `command`.

use super::{Buffer, Mode};

/// Offsets in a terminal's copy's text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyMarks {
    /// Where each prompt's input starts, in order.
    pub prompts: Vec<usize>,
}

impl Buffer {
    /// What this copy marks, if it is a terminal's copy and its host gave them.
    pub fn copy_marks(&self) -> Option<&CopyMarks> {
        self.copy_marks.as_deref()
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
        };
        copy.set_copy_marks(marks.clone());
        let kept = copy.copy_marks().expect("kept");
        assert_eq!(kept.prompts, [0], "in order, once, within the text");
        let mut other = Buffer::internal("*Messages*");
        other.set_copy_marks(marks);
        assert!(other.copy_marks().is_none());
    }
}
