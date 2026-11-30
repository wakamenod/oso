//! Copy mode's read on a terminal's thread (ADR 0203): between reads, the engine reads the
//! screen in use and its scrollback as text, within `limits::COPY_BYTES_MAX`, into the next
//! snapshot. The program keeps running; nothing waits for the UI.
//!
//! Must not depend on: the PTY or the policy.

use super::Running;
use crate::engine::Engine;
use crate::limits;
use crate::snapshot::{Copied, ScreenCell};

impl Running<'_> {
    /// Reads the copy that `ask` asked for, with `region` placed, into the next snapshot.
    pub(super) fn serve_copy(&mut self, ask: u64, region: Option<[ScreenCell; 2]>) {
        let copied = self.engine.copy(limits::COPY_BYTES_MAX, region);
        self.next.copied = Some(Box::new(Copied { ask, ..copied }));
        self.changed = true;
    }
}
