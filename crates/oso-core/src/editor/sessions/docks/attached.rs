//! Whether something goes with a composer's draft, which has a row of its composer's float then
//! (ADR 0373).
//!
//! Must not depend on: what goes, which the host works out and says there.

use crate::buffer::BufferId;
use crate::editor::Editor;

impl Editor {
    /// Whether something goes with the draft in `host`'s composer, which the host then says in the
    /// row [`FrameLayout::attached`] gives. The frame is laid out again as it changes.
    ///
    /// [`FrameLayout::attached`]: crate::frame::FrameLayout::attached
    pub fn set_attached(&mut self, host: BufferId, attached: bool) {
        if self.sessions.docks.attached.contains(&host) == attached {
            return;
        }
        let mut hosts = std::mem::take(&mut self.sessions.docks.attached);
        hosts.retain(|&other| other != host && self.buffer(other).is_some());
        if attached {
            hosts.push(host);
        }
        self.sessions.docks.attached = hosts;
        self.lay_out(self.frame.size());
    }

    /// Whether `host`'s session reads the file an `@PATH` in a message names: until the host says so,
    /// the list over its composer puts in paths alone. A list open already goes by it too.
    pub fn set_reads_mentions(&mut self, host: BufferId, reads: bool) {
        if self.reads_mentions(host) == reads {
            return;
        }
        let mut hosts = std::mem::take(&mut self.sessions.docks.mentions);
        hosts.retain(|&other| other != host && self.buffer(other).is_some());
        if reads {
            hosts.push(host);
        }
        self.sessions.docks.mentions = hosts;
        self.list_reads_mentions(host, reads);
    }

    pub(in crate::editor) fn reads_mentions(&self, host: BufferId) -> bool {
        self.sessions.docks.mentions.contains(&host)
    }
}
