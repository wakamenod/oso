//! Org's virtual indentation, `org-indent-mode` (ADR 0237): whether an Org buffer's lines are
//! drawn after the prefixes Org gives them, as it opens and when toggled, and its level-1
//! headings drawn at a scale (ADR 0246). The display map
//! holds the prefixes; the windows follow in one splice over the whole buffer.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};
use crate::display_map::PrefixRule;

impl Editor {
    /// Whether Org buffers opened from now on start with `org-indent-mode` on, unless their
    /// `#+STARTUP` says, as `org-startup-indented` (`[org] startup-indented`, ADR 0237).
    pub fn set_org_startup_indented(&mut self, on: bool) {
        self.org_visibilities.looks.indented = on;
    }

    /// Whether `org-indent-mode` is on in buffer `id`.
    pub fn org_indented(&self, id: BufferId) -> bool {
        self.buffer(id)
            .is_some_and(|buffer| buffer.prefix_rule() == PrefixRule::Org)
    }

    /// Turns `org-indent-mode` on or off in buffer `id`, an Org buffer, as Emacs's toggle does.
    ///
    /// # Errors
    ///
    /// That the buffer is not in Org mode, whose lines have no prefixes in oso.
    pub fn set_org_indented(&mut self, id: BufferId, on: bool) -> Result<(), String> {
        if self.buffer(id).map(Buffer::mode) != Some(Mode::Org) {
            return Err("org-indent-mode needs an Org mode buffer".into());
        }
        let rule = if on {
            PrefixRule::Org
        } else {
            PrefixRule::None
        };
        self.org_visibilities.looks.early.remove(&id);
        self.set_line_prefixes(id, rule);
        Ok(())
    }

    /// Gives Org buffer `id`, as it opens, `org-indent-mode` as its `#+STARTUP` says, `on`,
    /// or else as [`Editor::set_org_startup_indented`] set.
    pub(super) fn org_indent_at_open(&mut self, id: BufferId, on: Option<bool>) {
        let rule = if on.unwrap_or(self.org_visibilities.looks.indented) {
            PrefixRule::Org
        } else {
            PrefixRule::None
        };
        self.set_line_prefixes(id, rule);
    }

    /// Draws buffer `id`'s lines after the prefixes `rule` gives them, and brings its windows
    /// along: every line's rows may change. Nothing if the rule is the one it has.
    pub(crate) fn set_line_prefixes(&mut self, id: BufferId, rule: PrefixRule) {
        let Some(before) = self
            .buffer(id)
            .filter(|buffer| buffer.prefix_rule() != rule)
            .map(Buffer::display)
        else {
            return;
        };
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_prefix_rule(rule);
        }
        self.whole_display_changed(id, before);
    }

    /// Draws buffer `id`'s level-1 headings at the scale, or no longer (ADR 0246), and brings
    /// its windows along: the lines whose scale changed wrap again at their width.
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "Org's level-1 headings scale with it in ADR 0246's PR 6b"
        )
    )]
    pub(crate) fn set_scaled_lines(&mut self, id: BufferId, on: bool) {
        let Some(before) = self.buffer(id).map(Buffer::display) else {
            return;
        };
        if self
            .buffer_mut(id)
            .is_some_and(|buffer| buffer.set_scaled(on))
        {
            self.whole_display_changed(id, before);
            for index in 0..self.windows.len() {
                if self.windows[index].buffer() == id {
                    self.sync_wrap(index);
                }
            }
        }
    }
}
