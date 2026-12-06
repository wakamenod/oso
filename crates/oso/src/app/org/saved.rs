//! Tangle after the person's saves (ADR 0228, step 7), and what makes a file ask again before
//! it does (Q11).
//!
//! Must not depend on: the question's window or the thread's plan; this decides only whether a
//! save's tangle runs, asks for the command, or says why not.
//!
//! - Every `.org` file the person saves and writes tangles after the save: `C-x C-s`, `C-x s`
//!   and the exit guard's saves. Never the agent channel's, an emergency copy or a save carried
//!   over a restart, whose end no start here is known for. The text planned is the text saved.
//! - The save never waits for its tangle, and the exit waits for the tangles its saves started,
//!   at most as long as it waits for a save.
//! - A file with no target says nothing. A refusal says why. A set the person never said yes
//!   to, a buffer an agent changed, or one that read text from outside oso since its last yes,
//!   writes nothing, and the echo area says why and which key asks: never the question, which
//!   opens only from the command (ADR 0072). Nor while the command's question is open.
//! - Text from outside oso is a reload or revert that brought other text, or, for a file the
//!   record keeps, a file opened whose stamp is not the one the record keeps. The person's save
//!   of a buffer no one else changed keeps its new stamp, so that the next open asks nothing.

use std::path::{Path, PathBuf};
use std::time::Instant;

use oso_core::buffer::{Acted, BufferId, ChangedBy, FileStamp, Mode};
use oso_core::org::tangle::Scope;
use oso_core::rope::Rope;

use super::super::App;
use super::super::shell::Loop;
use super::remembered::Remembered;
use super::work::{Job, Planned};
use super::{Next, Tangle, next};
use crate::saver::FINISH_TIMEOUT;

/// What a save of an Org buffer needs from its start to its end: the text it writes, and who
/// other than the person had changed it then.
pub(in crate::app) struct Saving {
    text: Rope,
    changed_by: Option<ChangedBy>,
}

/// An Org file opened before the record was read: its buffer, the file's canonical path, and
/// its stamp as it was read.
pub(in crate::app) struct Opened {
    buffer: BufferId,
    file: PathBuf,
    stamp: Option<FileStamp>,
}

impl Tangle {
    /// Whether the exit waits for the tangles saves started: it does while one runs, at most
    /// [`FINISH_TIMEOUT`] from `now` the first time it is asked, as it waits for a save. Past
    /// that, the exit goes, and the log says so.
    pub(super) fn hold_exit(&mut self, now: Instant) -> bool {
        if self.after_saves.is_empty() {
            self.exit_held = None;
            return false;
        }
        let until = *self.exit_held.get_or_insert(now + FINISH_TIMEOUT);
        if now < until {
            return true;
        }
        log::error!(
            "leaving with {} tangles after saves not finished: their targets may or may not be written",
            self.after_saves.len()
        );
        self.after_saves.clear();
        self.exit_held = None;
        false
    }
}

/// Why a save's tangle of the Org file `name` writes nothing, with which key asks, or `None`
/// when it writes: someone other than the person changed the text saved, as `changed_by`
/// says, or its set needs the person's yes, as `next` says. An agent's change is said first,
/// then one from outside oso.
pub(super) fn not_tangled(
    name: &str,
    changed_by: Option<ChangedBy>,
    next: &Next,
) -> Option<String> {
    Some(match (changed_by, next) {
        (Some(ChangedBy::Agent), _) => {
            format!("Not tangled: an agent changed {name}; C-c C-v t asks")
        }
        (Some(ChangedBy::Outside), _) => {
            format!("Not tangled: {name} changed outside oso; C-c C-v t asks")
        }
        (None, Next::Ask(_)) => format!("Not tangled: {name}'s targets need a yes; C-c C-v t asks"),
        (None, Next::Write) => return None,
    })
}

/// Whether the Org file at `file`, its canonical path, read with `stamp`, holds text from
/// outside oso: the record keeps it, with no stamp or another.
pub(super) fn read_from_outside(
    remembered: &Remembered,
    file: &Path,
    stamp: Option<FileStamp>,
) -> bool {
    if remembered.targets(file).is_none() {
        return false;
    }
    let kept = remembered.stamp(file);
    !matches!((kept, stamp), (Some(kept), Some(read)) if kept.same_file(read))
}

impl App {
    /// What the person's save of `buffer`, writing `text`, needs to tangle after it, if it
    /// visits an Org file: kept by [`Self::tangle_save_started`] once the save has started.
    pub(in crate::app) fn tangle_saving(&self, buffer: BufferId, text: &Rope) -> Option<Saving> {
        let shown = self.editor.buffer(buffer)?;
        (shown.mode() == Mode::Org && shown.path().is_some()).then(|| Saving {
            text: text.clone(),
            changed_by: shown.changed_by(),
        })
    }

    /// The person's save of `buffer` started, with what [`Self::tangle_saving`] found.
    pub(in crate::app) fn tangle_save_started(&mut self, buffer: BufferId, saving: Saving) {
        self.tangle.saving.insert(buffer, saving);
    }

    /// The save of `buffer` ended and was taken in. If the person started it and it wrote the
    /// Org file, the text saved is planned on the thread, unless the command's question is
    /// open; the stamp it left is kept for a buffer no one else changed.
    pub(in crate::app) fn tangle_after_save(&mut self, buffer: BufferId, by: Acted, wrote: bool) {
        let Some(saving) = self.tangle.saving.remove(&buffer) else {
            return;
        };
        let Some(shown) = self.editor.buffer(buffer) else {
            return;
        };
        let (Some(path), Some(baseline)) = (shown.path(), shown.baseline()) else {
            return;
        };
        if by != Acted::Person || !wrote || shown.mode() != Mode::Org {
            return;
        }
        let source = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if saving.changed_by.is_none()
            && let Some(stamp) = baseline.file
        {
            let file = baseline.location.clone();
            self.tangle.remembered.restamp(&file, stamp);
        }
        if self.tangle.asking.is_some() {
            return self
                .editor
                .message("Not tangled: a tangle question is open; C-c C-v t asks");
        }
        let number = self.tangle.next_number();
        self.tangle.after_saves.insert(number, saving.changed_by);
        self.send_tangle(Job::Plan {
            number,
            text: saving.text,
            source,
            scope: Scope::File,
            quiet: true,
        });
        if self.tangle.jobs.is_none() {
            self.tangle.after_saves.remove(&number);
        }
    }

    /// A save's plan came: written if its set is the one the person said yes to and no one else
    /// changed the text, else the echo area says why not and which key asks. One that comes
    /// before the record was read waits for it.
    pub(super) fn save_planned(&mut self, planned: Box<Planned>) {
        if !self.tangle.remembered.ready() {
            self.tangle.saves_waiting.push(*planned);
            return;
        }
        let Some(changed_by) = self.tangle.after_saves.get(&planned.number).copied() else {
            return;
        };
        let next = next(&self.tangle.remembered, &planned);
        if let Some(why) = not_tangled(&planned.name, changed_by, &next) {
            self.tangle.after_saves.remove(&planned.number);
            return self.editor.message(why);
        }
        let Planned {
            number,
            name,
            targets,
            ..
        } = *planned;
        self.write_targets(number, name, targets);
    }

    /// The file `id` visits was read whole: an Org buffer is folded as Org opens a file, and
    /// checked against the record of tangles (ADR 0228).
    pub(in crate::app) fn org_opened(&mut self, id: BufferId) {
        self.editor.org_opened(id);
        self.tangle_opened(id);
    }

    /// The Org file `id` visits was read whole: if the record keeps it, its stamp as read must
    /// be the one kept, or the buffer holds text from outside oso. Judged once the record is
    /// read.
    fn tangle_opened(&mut self, id: BufferId) {
        let Some(buffer) = self.editor.buffer(id) else {
            return;
        };
        let Some(baseline) = buffer.baseline().filter(|_| buffer.mode() == Mode::Org) else {
            return;
        };
        let opened = Opened {
            buffer: id,
            file: baseline.location.clone(),
            stamp: baseline.file,
        };
        if self.tangle.remembered.ready() {
            self.judge_opened(opened);
        } else {
            self.tangle.unjudged.push(opened);
        }
    }

    /// Judges the Org files opened before the record was read.
    pub(super) fn judge_unjudged(&mut self) {
        for opened in std::mem::take(&mut self.tangle.unjudged) {
            self.judge_opened(opened);
        }
    }

    fn judge_opened(&mut self, opened: Opened) {
        if read_from_outside(&self.tangle.remembered, &opened.file, opened.stamp)
            && let Some(buffer) = self.editor.buffer_mut(opened.buffer)
        {
            buffer.note_changed_by(ChangedBy::Outside);
        }
    }

    /// Whether the exit waits for the tangles saves started (`Tangle::hold_exit`).
    pub(in crate::app) fn tangles_hold_exit(&mut self) -> bool {
        self.tangle.hold_exit(Instant::now())
    }

    /// When an exit that waits for tangles goes on: `None` with none waiting.
    pub(in crate::app) fn tangle_exit_deadline(&self) -> Option<Instant> {
        self.tangle.exit_held
    }

    /// Goes, if an exit waits for tangles and they have ended or its time is up.
    pub(in crate::app) fn exit_after_tangles(&mut self, event_loop: &Loop<'_>) {
        if self.tangle.exit_held.is_some() {
            self.go(event_loop);
        }
    }
}

#[cfg(test)]
mod tests;
