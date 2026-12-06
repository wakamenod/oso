//! Org's same-width glyphs, as the author's `org-modern-mode` draws them (ADR 0240): whether
//! an Org buffer's heading stars and list bullets are drawn as glyphs, as it opens and when
//! toggled. The display map holds the switch; no row moves, so the windows need nothing.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::display_map::PrefixRule;

impl Editor {
    /// Whether Org buffers opened from now on draw their stars and bullets as glyphs, as
    /// `global-org-modern-mode` (`[org] modern`, ADR 0240).
    pub fn set_org_startup_modern(&mut self, on: bool) {
        self.org_visibilities.startup_modern = on;
    }

    /// Whether `org-modern-mode` is on in buffer `id`.
    pub fn org_modern(&self, id: BufferId) -> bool {
        self.buffer(id).is_some_and(Buffer::glyphs)
    }

    /// Turns `org-modern-mode` on or off in buffer `id`, an Org buffer.
    ///
    /// # Errors
    ///
    /// That the buffer is not in Org mode, which has no glyphs in oso.
    pub fn set_org_modern(&mut self, id: BufferId, on: bool) -> Result<(), String> {
        if self.buffer(id).map(Buffer::mode) != Some(Mode::Org) {
            return Err("org-modern-mode needs an Org mode buffer".into());
        }
        self.set_glyphs(id, on);
        Ok(())
    }

    /// Gives Org buffer `id`, as it opens, `org-indent-mode` as its `#+STARTUP` says,
    /// `indented`, or else as set (ADR 0237), and glyphs as `[org] modern` says.
    pub(super) fn org_look_at_open(&mut self, id: BufferId, indented: Option<bool>) {
        self.org_indent_at_open(id, indented);
        self.set_glyphs(id, self.org_visibilities.startup_modern);
    }

    /// Takes buffer `id`'s line prefixes and glyphs away, as another mode has neither.
    pub(super) fn org_look_off(&mut self, id: BufferId) {
        self.set_line_prefixes(id, PrefixRule::None);
        self.set_glyphs(id, false);
    }

    /// Draws buffer `id`'s stars and bullets as glyphs, or as typed.
    pub(super) fn set_glyphs(&mut self, id: BufferId, on: bool) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_glyphs(on);
        }
    }
}
