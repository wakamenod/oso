//! Internal buffers: text the editor keeps for itself, such as `*Messages*`
//! (ADR 0051, ADR 0063).
//!
//! Must not depend on: `window`, `editor` or `command`.
//!
//! An internal buffer visits no file and holds nothing that could be lost, so it is
//! never handed over, saved or counted at an exit. Most are read-only to keys, and
//! only the editor changes them, with no undo history. A prompt's buffer takes typing
//! and undo like any other, and goes when its prompt closes (ADR 0072).

use super::{Buffer, Mode, Replacement, StagedEdit, normalized};
use crate::secret::Verdict;

impl Buffer {
    /// An empty internal buffer.
    pub(crate) fn internal(name: impl Into<String>) -> Self {
        Self {
            internal: true,
            ..Self::new(name)
        }
    }

    /// Whether it is a native agent session's conversation (ADR 0165), which takes a
    /// terminal's session flags.
    pub fn is_native_session(&self) -> bool {
        self.internal && self.mode == crate::buffer::Mode::NativeSession
    }

    /// An empty internal buffer for a server's description (ADR 0138, Hover): read-only, never
    /// read by the agent channel, and with the highlights the host draws it with.
    pub(crate) fn described(name: impl Into<String>) -> Self {
        Self {
            internal: true,
            described: true,
            withheld_from_agents: true,
            ..Self::new(name)
        }
    }

    /// An empty internal buffer for a side of a file a review shows (ADR 0122): read-only, and
    /// highlighted as the mode it is given says.
    pub(crate) fn review_side(name: impl Into<String>) -> Self {
        Self {
            highlights_as_mode: true,
            ..Self::internal(name)
        }
    }

    /// An empty internal buffer for a prompt, which takes typing. One that reads a
    /// passphrase may hold secrets and keeps no undo record (ADR 0072).
    pub(crate) fn prompt(name: impl Into<String>, passphrase: bool) -> Self {
        Self {
            internal: true,
            takes_typing: true,
            no_history: passphrase,
            verdict: if passphrase {
                Verdict::Passphrase
            } else {
                Verdict::Ordinary
            },
            ..Self::new(name)
        }
    }

    /// Counts a device's buffer as one that may hold secrets while the device has the person's keys.
    pub(crate) fn set_device_keys(&mut self, on: bool) {
        self.verdict = if on {
            Verdict::DeviceKeys
        } else {
            Verdict::Ordinary
        };
        self.recheck_highlighting();
    }

    /// Judges a directory listing as its directory's place says (ADR 0134). Its whole text is
    /// replaced with each listing, with no undo, so a listing that moves to another directory
    /// takes that one's verdict, stricter or not.
    pub(crate) fn set_listing_verdict(&mut self, verdict: Verdict) {
        self.verdict = verdict;
        self.recheck_highlighting();
    }

    /// Counts a file moved to a name that may hold secrets as such (ADR 0134).
    pub(crate) fn judge_moved_secret(&mut self) {
        self.verdict = Verdict::SecretName;
        self.recheck_highlighting();
    }

    /// Whether the editor keeps this buffer for itself. It is not the user's work:
    /// it is not handed over, saved or counted at an exit.
    pub fn is_internal(&self) -> bool {
        self.internal
    }

    /// Whether oso writes what the buffer shows, such as a list, a directory, a conversation or
    /// help, so that its rows are no lines anyone counts (ADR 0097): not what the person types in
    /// a buffer of oso's, nor a file's own lines, beside their commits or from an emergency copy.
    pub(crate) fn written_by_oso(&self) -> bool {
        self.internal
            && !self.takes_typing
            && !self.is_table_list()
            && !matches!(self.mode, Mode::GitBlame | Mode::CopyView)
    }

    /// Makes `edits` on clones, whatever [`Buffer::read_only`] says. `None` if all
    /// are empty.
    pub(crate) fn stage_internal(&self, edits: &[Replacement<'_>]) -> Option<StagedEdit> {
        let splices = normalized(&self.text, edits);
        (!splices.is_empty()).then(|| self.stage_splices(&splices))
    }

    /// Puts a staged edit in the buffer with no undo record, and leaves it
    /// unmodified. Nothing here can panic part way.
    pub(crate) fn commit_internal(&mut self, staged: StagedEdit) {
        self.text = staged.text;
        self.display = staged.display;
        self.revision += 1;
        self.highlighting.commit(self.revision, staged.highlighting);
    }
}
