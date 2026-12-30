//! The text of a buffer that a program was built from (ADR 0371): kept as the build begins, and used
//! once the host has said that the file on disk was that text all through the build.
//!
//! Must not depend on: `editor` or `window`, or file I/O; the host looks at the file.
//!
//! - It is kept only of a buffer with no unsaved edits, whose file was not seen to have changed, and
//!   never of one that may hold secrets. It is let go after more edits than are kept.
//! - Another program may have written the file with oso not having seen it, so a text kept is not
//!   used until the file's stamps from before and after the build are both the one oso read or
//!   wrote. An edit or a save in oso in the meantime changes nothing of that rule.
//! - Where there is no text, why is said, and no line is guessed.

use super::{Breaks, Buffer};
use crate::breakpoint::{Built, LineAt, Unplaced};
use crate::buffer::{DiskState, FileStamp};

#[cfg(test)]
mod tests;

/// The largest text kept as the one a program was built from.
const MAX_BUILT: usize = 8 << 20;

/// A text kept, and the file it was read from or written to.
#[derive(Clone)]
pub(in crate::buffer) struct Kept {
    pub(super) text: Built,
    stamp: BuiltStamp,
    /// Whether the file is known to have been this text all through the build.
    checked: bool,
}

/// The file that a text kept is of, and for which build it was kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BuiltStamp {
    file: FileStamp,
    build: u64,
}

impl Breaks {
    /// Lets go of the text built from, if one is kept, and remembers why.
    pub(in crate::buffer) fn let_built_go(&mut self, why: Unplaced) {
        if self.built.is_ok() {
            self.built = Err(why);
        }
    }

    /// The text built from, if it may be used.
    fn known(&self) -> Result<&Built, Unplaced> {
        match &self.built {
            Ok(kept) if kept.checked => Ok(&kept.text),
            Ok(_) => Err(Unplaced::Unchecked),
            Err(why) => Err(*why),
        }
    }
}

impl Buffer {
    /// Keeps the text now as the one a program is built from, sharing its memory, if it is at most
    /// `room` bytes and 8 MiB, and is what a build reads as far as oso knows. Returns what to
    /// compare the file with, for [`Self::built_file_seen`].
    pub(crate) fn keep_built(&mut self, room: usize) -> Option<BuiltStamp> {
        self.breaks.builds += 1;
        self.breaks.built = self.to_keep(room);
        self.breaks.built.as_ref().ok().map(|kept| kept.stamp)
    }

    fn to_keep(&self, room: usize) -> Result<Kept, Unplaced> {
        if self.internal {
            return Err(Unplaced::NoText);
        }
        if self.is_secret() {
            return Err(Unplaced::Secret);
        }
        if self.loading.is_some() || self.is_modified() {
            return Err(Unplaced::Unsaved);
        }
        // Seen to be another, or gone, and not read again yet.
        let as_read = self.disk_acted.is_none() && !self.changed_on_disk && !self.gone_from_disk;
        let file = (self.baseline.as_ref())
            .and_then(|baseline| baseline.file)
            .filter(|_| as_read)
            .ok_or(Unplaced::OnDisk)?;
        let len = self.text.len();
        if len > MAX_BUILT {
            return Err(Unplaced::TooLarge);
        }
        if len > room {
            return Err(Unplaced::NoRoom);
        }
        Ok(Kept {
            text: Built::new(self.text.clone()),
            stamp: BuiltStamp {
                file,
                build: self.breaks.builds,
            },
            checked: false,
        })
    }

    /// Takes in what the host saw of the file right before the build of `stamp` and right after it.
    /// The text is used only if both are the file it was kept of; else it is let go, as the build
    /// may have read another.
    pub(crate) fn built_file_seen(
        &mut self,
        stamp: BuiltStamp,
        before: DiskState,
        after: DiskState,
    ) {
        let Ok(kept) = &mut self.breaks.built else {
            return;
        };
        if kept.stamp.build != stamp.build || kept.checked {
            return;
        }
        let file = kept.stamp.file;
        let same = |seen| matches!(seen, DiskState::File(seen) if seen.same_file(file));
        if same(before) && same(after) {
            kept.checked = true;
        } else {
            self.breaks.built = Err(Unplaced::OnDisk);
        }
    }

    /// Takes the text now, which has just loaded, as the one a program was built from, if its file is still
    /// `file`, which was the same all through the build.
    pub(crate) fn take_built(&mut self, file: FileStamp, room: usize) {
        self.breaks.builds += 1;
        self.breaks.built = match self.to_keep(room) {
            Ok(kept) if !kept.stamp.file.same_file(file) => Err(Unplaced::Loaded),
            kept => kept.map(|kept| Kept {
                checked: true,
                ..kept
            }),
        };
    }

    /// The file whose text a program was built from, if that is known.
    pub(crate) fn known_built_file(&self) -> Option<FileStamp> {
        self.breaks.known().ok()?;
        Some(self.breaks.built.as_ref().ok()?.stamp.file)
    }

    /// Keeps no text as the one a program was built from.
    pub(crate) fn forget_built(&mut self, why: Unplaced) {
        self.breaks.built = Err(why);
    }

    /// How many bytes the text built from has, if one is kept.
    pub(crate) fn built_len(&self) -> Option<usize> {
        self.breaks.built.as_ref().ok().map(|kept| kept.text.len())
    }

    /// Where the lines `rows` of the text built from are now; a guess where one is not
    /// [there](LineAt::there). Asked for together they share one limit of what is read.
    ///
    /// # Errors
    ///
    /// Why the text built from is not known.
    pub fn lines_since_built(&self, rows: &[usize]) -> Result<Vec<LineAt>, Unplaced> {
        Ok(self.breaks.known()?.lines_now(rows, &self.text))
    }

    /// The row that each of the lines `rows` has in the text built from, never a guess, or why it
    /// has none; none for a breakpoint that is lost. Asked for together they share one limit of what is read.
    pub fn lines_as_built(&self, rows: &[usize]) -> Vec<Result<usize, Unplaced>> {
        let mut then: Vec<_> = match self.breaks.known() {
            Ok(built) => (built.lines_then(rows, &self.text).into_iter())
                .map(|at| at.there.then_some(at.row).ok_or(Unplaced::Changed))
                .collect(),
            Err(why) => vec![Err(why); rows.len()],
        };
        for (row, then) in rows.iter().zip(&mut then) {
            if self.is_lost_breakpoint(*row) {
                *then = Err(Unplaced::Lost);
            }
        }
        then
    }
}
