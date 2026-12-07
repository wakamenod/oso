//! Org's same-width glyphs, as the author's `org-modern-mode` draws them (ADR 0240): whether
//! an Org buffer's heading stars and list bullets are drawn as glyphs, as it opens and when
//! toggled. The display map holds the switch; no row moves, so the windows need nothing.
//! And how Org buffers open, `[org]`'s settings, for those that opened before they came too,
//! with how far a src block's code is indented (ADR 0242). What they hide of their markup is
//! [`super::org_conceal`]'s.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.

use std::collections::HashMap;

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::display_map::{Headings, PrefixRule};

/// How Org buffers open, and those that opened before the host's settings came.
#[derive(Debug, Default)]
pub(super) struct OrgLooks {
    /// `[org] startup-indented`: Org buffers open indented unless `#+STARTUP` says (ADR 0237).
    pub(super) indented: bool,
    /// `[org] modern`: Org buffers open with glyphs (ADR 0240).
    pub(super) modern: bool,
    /// Whether the host's first settings came ([`Editor::settle_org_startup`]).
    settled: bool,
    /// The Org buffers that opened before they came, and whose look no toggle changed since,
    /// with what their `#+STARTUP` said of indenting.
    pub(super) early: HashMap<BufferId, Option<bool>>,
    /// `[org] src-content-indentation`, if set: the columns a src block's code is indented
    /// past its first line, `org-src-content-indentation` (ADR 0242).
    pub(super) src_content: Option<usize>,
    /// What Org buffers hide of their markup (ADR 0244).
    pub(super) conceals: super::org_conceal::OrgConceals,
}

impl Editor {
    /// Whether Org buffers opened from now on draw their stars and bullets as glyphs, as
    /// `global-org-modern-mode` (`[org] modern`, ADR 0240).
    pub fn set_org_startup_modern(&mut self, on: bool) {
        self.org_visibilities.looks.modern = on;
    }

    /// Says that the host's first settings came: the Org buffers that opened before them, such
    /// as the file named at launch or one a restart carried over, and whose look no toggle
    /// changed since, are given the look they would have opened with, as `[org]` now says.
    /// Later calls do nothing: the settings then are for the buffers that open after them.
    pub fn settle_org_startup(&mut self) {
        let looks = &mut self.org_visibilities.looks;
        if std::mem::replace(&mut looks.settled, true) {
            return;
        }
        for (id, indented) in std::mem::take(&mut looks.early) {
            if self.buffer(id).map(Buffer::mode) == Some(Mode::Org) {
                self.org_look_at_open(id, indented);
            }
        }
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
        self.org_visibilities.looks.early.remove(&id);
        self.set_glyphs(id, on);
        // The `#+` of keywords hides with the glyphs (ADR 0244).
        self.conceal_whole(id);
        Ok(())
    }

    /// Gives Org buffer `id`, as it opens, `org-indent-mode` as its `#+STARTUP` says,
    /// `indented`, or else as set (ADR 0237), glyphs as `[org] modern` says, and its level-1
    /// headings drawn at the scale (ADR 0246).
    /// Until the host's settings come, the buffer waits for them as well.
    pub(super) fn org_look_at_open(&mut self, id: BufferId, indented: Option<bool>) {
        let looks = &mut self.org_visibilities.looks;
        if !looks.settled {
            looks.early.insert(id, indented);
        }
        self.org_indent_at_open(id, indented);
        self.set_glyphs(id, self.org_visibilities.looks.modern);
        self.org_conceal_at_open(id);
        self.set_scaled_lines(id, Some(Headings::Org));
    }

    /// Takes buffer `id`'s line prefixes, glyphs and Org's scaled headings away, as another
    /// mode has none of them; a Markdown buffer's level-1 headings are drawn at the scale
    /// instead, as the author's Emacs draws them (ADR 0246, PR 7).
    pub(super) fn org_look_off(&mut self, id: BufferId) {
        self.org_visibilities.looks.early.remove(&id);
        self.set_line_prefixes(id, PrefixRule::None);
        self.set_glyphs(id, false);
        self.org_conceal_off(id);
        let markdown = self
            .buffer(id)
            .is_some_and(|buffer| buffer.mode() == Mode::Markdown);
        self.set_scaled_lines(id, markdown.then_some(Headings::Markdown));
    }

    /// Draws buffer `id`'s stars and bullets as glyphs, or as typed.
    pub(super) fn set_glyphs(&mut self, id: BufferId, on: bool) {
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_glyphs(on);
        }
    }
}

#[cfg(test)]
mod tests;
