//! Org's visibility commands over a buffer (ADR 0228, step 10): `TAB` (`org-cycle`) on a
//! heading, a drawer, a block or a plain list item, `S-TAB`
//! (`org-shifttab`) and `C-c C-TAB` (`org-cycle-force-archived`), as Org 9.8 runs them with its
//! defaults, and what they ask the host for a buffer too large to read its outline on the UI
//! thread.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.
//!
//! - The outline is read on the UI thread for a buffer of [`ORG_OUTLINE_LIMIT`] bytes or
//!   fewer, about a millisecond and a half; for a larger one the host reads it on a thread of
//!   its own and gives it back ([`Editor::org_outline_read`]), which applies the command if the
//!   text is the same, asks once again on the new text if it is not, and then gives up.
//! - Each buffer keeps what Org keeps buffer-local, the state the last `TAB` on a heading and
//!   the last global cycle left, dropped with the buffer; a command reads it only when it
//!   follows itself, as Org's `last-command` checks.
//! - Each command changes the folds in one [`Editor::refold`], every fold ` ▼`, keeping the
//!   drawers' and blocks' folds unless it shows them.
//! - What Org says is said, as Org says it: unlogged, but for the message on an archived
//!   subtree and the errors.

use std::collections::HashMap;
use std::ops::Range;

use super::Editor;
use crate::buffer::{BufferId, Mode};
use crate::org::{
    Cycle, Hidden, ItemCycle, Outline, Startup, Visibility, cycle, cycle_item, global_folds,
};
use crate::rope::Rope;
use doc::{Doc, key};

/// The largest Org buffer whose outline a command reads on the UI thread, in bytes.
pub const ORG_OUTLINE_LIMIT: usize = 1 << 20;

/// What Org shows in place of a fold, after a folded heading, drawer or block.
const ELLIPSIS: &str = " ▼";

/// What the archived subtree's message says, as Org's `org-cycle-hide-archived-subtrees` does.
const ARCHIVED: &str = "Subtree is archived and stays closed.  Use C-c C-<tab> to cycle it anyway.";

/// A prefix argument as Org's commands read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrgPrefix {
    /// `C-u` typed this many times over: 4, 16, 64.
    Universal(isize),
    /// A number, `M--` and `C-u -` included.
    Number(isize),
}

/// Which of Org's visibility commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrgCommand {
    /// `org-cycle`, `TAB`.
    Cycle,
    /// `org-cycle-force-archived`, `C-c C-TAB`: `org-cycle` that opens archived subtrees.
    ForceArchived,
    /// `org-shifttab`, `S-TAB`.
    ShiftTab,
    /// What opening the buffer in Org mode shows: its folds start over from what
    /// `org-cycle-set-startup-visibility` makes, as a visit, `revert-buffer` and setting the
    /// mode make them ([`Editor::org_opened`]).
    Startup,
}

/// A run of one of Org's visibility commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrgCall {
    pub command: OrgCommand,
    pub prefix: Option<OrgPrefix>,
    /// Whether the same command ran just before, which Org reads as `last-command`.
    pub repeated: bool,
}

/// What a command over an Org buffer too large to read on the UI thread asks the host: to
/// read `text`'s outline and give it back with this.
#[derive(Clone)]
pub struct OrgOutlineRequest {
    pub buffer: BufferId,
    /// The buffer's revision `text` is.
    pub revision: u64,
    pub text: Rope,
    pub call: OrgCall,
    /// The cursor the command ran at.
    pub at: usize,
    /// Whether this is the second asking, as the text changed while the first was read.
    pub retried: bool,
}

impl std::fmt::Debug for OrgOutlineRequest {
    /// Leaves out the text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OrgOutlineRequest")
            .field("buffer", &self.buffer)
            .field("revision", &self.revision)
            .field("call", &self.call)
            .field("retried", &self.retried)
            .finish_non_exhaustive()
    }
}

/// What a visibility command left to its caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrgDone {
    /// Nothing.
    Done,
    /// `TAB` off a heading, a drawer and a block runs `TAB`'s global command, as Org's
    /// `org-cycle-emulate-tab` does.
    Indent,
}

/// The state of Org's global cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Global {
    Overview,
    Contents,
    All,
}

/// What Org keeps buffer-local between its visibility commands.
#[derive(Clone, Debug, Default)]
pub(super) struct OrgState {
    /// `org-cycle-subtree-status`.
    subtree: Option<Cycle>,
    /// `org-cycle-global-status`.
    global: Option<Global>,
    /// Where each cursor's cycle of an empty item started, Org's `org-tab-ind-state`, when
    /// the last `TAB` moved empty items; empty otherwise.
    items: Vec<Option<ItemCycle>>,
}

/// The Org states of the buffers, the outlines asked of the host, and how Org buffers open.
#[derive(Default)]
pub(super) struct OrgVisibilities {
    states: HashMap<BufferId, OrgState>,
    requests: Vec<OrgOutlineRequest>,
    /// `[org] startup-indented`: Org buffers open indented unless `#+STARTUP` says (ADR 0237).
    pub(super) startup_indented: bool,
}

impl Editor {
    /// Runs `call` on the current window's buffer at its cursor, if it is an Org buffer.
    ///
    /// # Errors
    ///
    /// What Org would signal, as the echo area says it.
    pub fn org_visibility(&mut self, call: OrgCall) -> Result<OrgDone, String> {
        let (window, buffer) = self.current();
        if buffer.mode() != Mode::Org {
            return Err("Not an Org buffer".into());
        }
        let id = window.buffer();
        let at = window.selections.primary().cursor;
        let text = buffer.text().clone();
        if text.len() <= ORG_OUTLINE_LIMIT {
            let outline = Outline::new(&text);
            return self.org_apply(id, at, call, &text, &outline);
        }
        let revision = buffer.revision();
        self.org_visibilities.requests.push(OrgOutlineRequest {
            buffer: id,
            revision,
            text,
            call,
            at,
            retried: false,
        });
        Ok(OrgDone::Done)
    }

    /// Folds Org buffer `id` as Org opens it, and starts its cycles over, after its file is
    /// all in, a revert, or its mode set to Org: `content` unless `#+STARTUP` says otherwise,
    /// its `:VISIBILITY:` properties, its drawers. Every fold it had goes. A buffer larger than
    /// [`ORG_OUTLINE_LIMIT`] has its outline read by the host first. Nothing for another mode.
    ///
    /// Org's error for a `:VISIBILITY:` before the first heading is said, as Emacs says it.
    pub fn org_opened(&mut self, id: BufferId) {
        let Some(buffer) = self.buffer(id).filter(|buffer| buffer.mode() == Mode::Org) else {
            // Another mode has no line prefixes (ADR 0237).
            self.set_line_prefixes(id, crate::display_map::PrefixRule::None);
            return;
        };
        let text = buffer.text().clone();
        let call = OrgCall {
            command: OrgCommand::Startup,
            prefix: None,
            repeated: false,
        };
        if text.len() <= ORG_OUTLINE_LIMIT {
            let outline = Outline::new(&text);
            if let Err(error) = self.org_apply(id, 0, call, &text, &outline) {
                self.message(error);
            }
            return;
        }
        let revision = buffer.revision();
        self.org_visibilities
            .requests
            .retain(|request| request.buffer != id || request.call.command != OrgCommand::Startup);
        self.org_visibilities.requests.push(OrgOutlineRequest {
            buffer: id,
            revision,
            text,
            call,
            at: 0,
            retried: false,
        });
    }

    /// The outlines asked for since the last call, in order.
    pub fn take_org_outline_requests(&mut self) -> Vec<OrgOutlineRequest> {
        std::mem::take(&mut self.org_visibilities.requests)
    }

    /// The host read `outline` for `request`: the command runs if the buffer's text is still
    /// the one read; else it asks once more, a command at the cursor of the current window if
    /// that shows the buffer, and then gives up. Nothing for a buffer that went.
    ///
    /// # Errors
    ///
    /// What Org would signal, or that the text kept changing.
    pub fn org_outline_read(
        &mut self,
        request: OrgOutlineRequest,
        outline: &Outline,
    ) -> Result<OrgDone, String> {
        let Some(buffer) = self.buffer(request.buffer) else {
            return Ok(OrgDone::Done);
        };
        if buffer.revision() == request.revision {
            let text = request.text;
            return self.org_apply(request.buffer, request.at, request.call, &text, outline);
        }
        let (window, _) = self.current();
        let startup = request.call.command == OrgCommand::Startup;
        if request.retried || (!startup && window.buffer() != request.buffer) {
            return Err("The buffer changed while its outline was read".into());
        }
        let at = if startup {
            0
        } else {
            window.selections.primary().cursor
        };
        self.org_visibilities.requests.push(OrgOutlineRequest {
            revision: buffer.revision(),
            text: buffer.text().clone(),
            at,
            retried: true,
            ..request
        });
        Ok(OrgDone::Done)
    }

    /// Drops buffer `id`'s Org state, as the buffer goes.
    pub(super) fn forget_org_state(&mut self, id: BufferId) {
        self.org_visibilities.states.remove(&id);
        self.org_visibilities
            .requests
            .retain(|request| request.buffer != id);
    }

    fn org_state(&mut self, id: BufferId) -> &mut OrgState {
        self.org_visibilities.states.entry(id).or_default()
    }

    fn org_apply(
        &mut self,
        id: BufferId,
        at: usize,
        call: OrgCall,
        text: &Rope,
        outline: &Outline,
    ) -> Result<OrgDone, String> {
        let name = self
            .buffer(id)
            .map(|buffer| buffer.name().to_owned())
            .unwrap_or_default();
        let doc = Doc {
            id,
            name: &name,
            text,
            outline,
        };
        if matches!(call.command, OrgCommand::Cycle | OrgCommand::ForceArchived) {
            // An empty heading or item changes level first, as in Org's `org-cycle`, before
            // any prefix is read; any other `TAB` ends a cycle of empty items.
            let items = std::mem::take(&mut self.org_state(id).items);
            if let Some(done) = self.org_tab_level(&doc, call.repeated, items) {
                return done;
            }
        }
        match (call.command, call.prefix) {
            (OrgCommand::Startup, _) => {
                self.org_startup(&doc, true)?;
                Ok(OrgDone::Done)
            }
            (OrgCommand::ShiftTab, Some(OrgPrefix::Number(n))) => {
                self.org_levels(&doc, n);
                Ok(OrgDone::Done)
            }
            (OrgCommand::ShiftTab, Some(OrgPrefix::Universal(4))) => {
                self.org_startup(&doc, false)?;
                self.message_unlogged("Startup visibility, plus VISIBILITY properties.");
                Ok(OrgDone::Done)
            }
            (OrgCommand::ShiftTab, _) => {
                self.org_global_cycle(&doc, call.repeated);
                Ok(OrgDone::Done)
            }
            (_, Some(OrgPrefix::Universal(n))) if n >= 64 => {
                self.refold(id, 0..text.len(), |_| false, &[], ELLIPSIS);
                self.message_unlogged("Entire buffer visible, including drawers");
                Ok(OrgDone::Done)
            }
            (_, Some(OrgPrefix::Universal(n))) if n >= 16 => {
                self.org_startup(&doc, false)?;
                self.message_unlogged("Startup visibility, plus VISIBILITY properties");
                Ok(OrgDone::Done)
            }
            (_, Some(OrgPrefix::Universal(_))) => {
                self.org_global_cycle(&doc, call.repeated);
                Ok(OrgDone::Done)
            }
            (_, Some(OrgPrefix::Number(n))) => {
                self.org_show_subtree_up(&doc, at, n)?;
                Ok(OrgDone::Done)
            }
            (command, None) => {
                let force = command == OrgCommand::ForceArchived;
                self.org_cycle_at(&doc, at, call.repeated, force)
            }
        }
    }

    /// `TAB` with no prefix at `at`: a block's or a drawer's first or last line toggles it, a
    /// heading's line cycles its subtree, and elsewhere `TAB` indents, or in a read-only
    /// buffer goes to the heading, as Org's `org-cycle` does.
    fn org_cycle_at(
        &mut self,
        doc: &Doc<'_>,
        at: usize,
        repeated: bool,
        force: bool,
    ) -> Result<OrgDone, String> {
        if let Some(container) = doc.container_at(at) {
            self.org_toggle(doc, at, container);
            return Ok(OrgDone::Done);
        }
        let Some(heading) = doc.heading_at(at) else {
            if self.org_cycle_item(doc, at, repeated) {
                return Ok(OrgDone::Done);
            }
            if self.buffer(doc.id).is_some_and(|b| b.read_only().is_some()) {
                let start = doc.heading_before(at)?;
                self.org_move_cursor(doc.id, start);
                return Ok(OrgDone::Done);
            }
            return Ok(OrgDone::Indent);
        };
        let hidden = doc.hidden(self);
        let after_children = repeated && self.org_state(doc.id).subtree == Some(Cycle::Children);
        let Some(cycled) = cycle(
            doc.text,
            doc.outline,
            heading,
            &hidden,
            after_children,
            force,
        ) else {
            return Ok(OrgDone::Done);
        };
        let mut other = hidden.other;
        other.sort_by_key(|fold| (fold.start, fold.end));
        let keep = |fold: &Range<usize>| {
            other
                .binary_search_by_key(&(fold.start, fold.end), |f| (f.start, f.end))
                .is_ok()
        };
        self.refold(doc.id, cycled.range, keep, &cycled.folds, ELLIPSIS);
        self.org_state(doc.id).subtree = cycled.cycle;
        self.message_unlogged(match cycled.cycle {
            None => "EMPTY ENTRY",
            Some(Cycle::Folded) => "FOLDED",
            Some(Cycle::Children) => "CHILDREN",
            Some(Cycle::Subtree) if cycled.children_skipped => "SUBTREE (NO CHILDREN)",
            Some(Cycle::Subtree) => "SUBTREE",
        });
        let opened = matches!(cycled.cycle, Some(Cycle::Children | Cycle::Subtree));
        if opened && !force && doc.outline.headings[heading].archived {
            self.message(ARCHIVED);
        }
        Ok(OrgDone::Done)
    }

    /// `TAB` on a plain list item's first line at `at`, as `org-cycle` cycles it with
    /// `org-cycle-include-plain-lists` at its default (ADR 0228, step 10f). Whether an item
    /// starts on the line.
    fn org_cycle_item(&mut self, doc: &Doc<'_>, at: usize, repeated: bool) -> bool {
        let hidden = doc.hidden(self);
        let after_children = repeated && self.org_state(doc.id).subtree == Some(Cycle::Children);
        let Some(cycled) = cycle_item(doc.text, doc.outline, at, &hidden, after_children) else {
            return false;
        };
        let mut other = hidden.other;
        other.sort_by_key(key);
        self.refold(
            doc.id,
            cycled.range,
            |fold| other.binary_search_by_key(&key(fold), key).is_ok(),
            &cycled.folds,
            ELLIPSIS,
        );
        self.org_state(doc.id).subtree = cycled.cycle;
        self.message_unlogged(match cycled.cycle {
            None => "EMPTY ENTRY",
            Some(Cycle::Folded) => "FOLDED",
            Some(Cycle::Children) => "CHILDREN",
            Some(Cycle::Subtree) if cycled.children_skipped => "SUBTREE (NO CHILDREN)",
            Some(Cycle::Subtree) => "SUBTREE",
        });
        // Org's cycle hook says so under an archived heading, as after the heading's `TAB`.
        let index = doc
            .outline
            .headings
            .partition_point(|heading| heading.line.start <= at);
        let archived = index
            .checked_sub(1)
            .is_some_and(|index| doc.outline.headings[index].archived);
        if archived && matches!(cycled.cycle, Some(Cycle::Children | Cycle::Subtree)) {
            self.message(ARCHIVED);
        }
        true
    }

    /// Folds `container`, or shows it if it is folded, as `org-fold-hide-drawer-toggle` and
    /// `org-fold-hide-block-toggle` do: a cursor its fold hides goes to its first line's start.
    fn org_toggle(&mut self, doc: &Doc<'_>, at: usize, container: Range<usize>) {
        let (fold, start) = (container.clone(), doc.container_start(&container));
        let folded = self
            .buffer(doc.id)
            .is_some_and(|buffer| buffer.display().every_fold().contains(&fold));
        if folded {
            self.refold(doc.id, fold.clone(), |other| *other != fold, &[], ELLIPSIS);
            return;
        }
        self.refold(
            doc.id,
            fold.clone(),
            |_| true,
            std::slice::from_ref(&fold),
            ELLIPSIS,
        );
        if at > fold.start && at <= fold.end {
            self.org_move_cursor(doc.id, start);
        }
    }

    /// The global cycle, OVERVIEW, CONTENTS and SHOW ALL, as `org-cycle-internal-global`:
    /// from the overview unless the same command ran before.
    fn org_global_cycle(&mut self, doc: &Doc<'_>, repeated: bool) {
        let last = self.org_state(doc.id).global.filter(|_| repeated);
        let (next, visibility, said) = match last {
            Some(Global::Overview) => (Global::Contents, Visibility::Contents, "CONTENTS...done"),
            Some(Global::Contents) => (Global::All, Visibility::ShowAll, "SHOW ALL"),
            _ => (Global::Overview, Visibility::Overview, "OVERVIEW"),
        };
        let folds = global_folds(doc.text, doc.outline, visibility);
        let blocks = doc.blocks();
        let shows_blocks = visibility == Visibility::ShowAll;
        let hidden = doc.hidden(self);
        self.org_replace(doc, &hidden, &folds, |fold| {
            !(shows_blocks
                && blocks
                    .binary_search_by_key(&(fold.start, fold.end), key)
                    .is_ok())
        });
        self.org_state(doc.id).global = Some(next);
        self.message_unlogged(said);
    }

    /// `C-u N S-TAB`: the headings of level `n` and above, as `org-shifttab` shows them, and
    /// the global cycle goes on from the overview.
    fn org_levels(&mut self, doc: &Doc<'_>, n: isize) {
        let level = usize::try_from(n).unwrap_or(0);
        let folds = global_folds(doc.text, doc.outline, Visibility::Levels(level));
        let hidden = doc.hidden(self);
        self.org_replace(doc, &hidden, &folds, |_| true);
        self.org_state(doc.id).global = Some(Global::Overview);
        self.message_unlogged(format!("Content view to level: {n}"));
    }

    /// The visibility at open, as `org-cycle-set-startup-visibility` sets it, with `content`
    /// when `#+STARTUP` says none, over no fold if `fresh`, as a buffer that Org mode opens
    /// has. Org's `last-command` is set aside: the next command starts its cycle again.
    ///
    /// # Errors
    ///
    /// Org's for a `:VISIBILITY:` property before the first heading, which stops it after
    /// the global view and the blocks, as in Org.
    fn org_startup(&mut self, doc: &Doc<'_>, fresh: bool) -> Result<(), String> {
        let startup = Startup::read(doc.text, doc.outline, Visibility::Contents);
        if fresh {
            // As `org-mode` turns `org-indent-mode` on (ADR 0237).
            let on = Startup::indented(doc.text, doc.outline);
            self.org_indent_at_open(doc.id, on);
        }
        let folds = startup.folds(doc.text, doc.outline);
        // The overview and the contents leave the drawers and blocks as they were before
        // folding them as `#+STARTUP` says; SHOW ALL shows them first.
        let shows = fresh
            || matches!(
                startup.visibility,
                Visibility::ShowAll | Visibility::ShowEverything
            );
        let hidden = doc.hidden(self);
        self.org_replace(doc, &hidden, &folds, |_| !shows);
        *self.org_state(doc.id) = OrgState::default();
        match doc.outline.top_visibility {
            Some(line) => doc.heading_before(line).map(|_| ()),
            None => Ok(()),
        }
    }

    /// `M-N TAB`: shows all of the subtree `n` levels above the heading at or before `at`, or
    /// `-n` levels up for a negative `n`, as `org-cycle` with a number does.
    fn org_show_subtree_up(&mut self, doc: &Doc<'_>, at: usize, n: isize) -> Result<(), String> {
        doc.heading_before(at)?;
        let mut index = doc
            .outline
            .headings
            .partition_point(|heading| heading.line.start <= at)
            - 1;
        let level = doc.outline.headings[index].level;
        if level <= 1 {
            return Err("Already at top level of the outline".into());
        }
        let level = isize::try_from(level).unwrap_or(isize::MAX);
        let mut up = if n < 0 { n.saturating_neg() } else { level - n };
        while up > 0 && doc.outline.headings[index].level > 1 {
            let below = doc.outline.headings[index].level;
            index = (0..index)
                .rev()
                .find(|&i| doc.outline.headings[i].level < below)
                .unwrap_or(index);
            up -= 1;
        }
        let start = doc.outline.headings[index].line.start;
        let end = doc.subtree_end(index);
        let hidden = doc.hidden(self);
        let mut other = hidden.other;
        other.sort_by_key(key);
        self.refold(
            doc.id,
            start..end,
            |fold| other.binary_search_by_key(&key(fold), key).is_ok(),
            &[],
            ELLIPSIS,
        );
        Ok(())
    }

    /// Replaces the outline's folds over the whole buffer with `folds`, keeping the drawers'
    /// and blocks' folds that `keep` keeps.
    fn org_replace(
        &mut self,
        doc: &Doc<'_>,
        hidden: &Hidden,
        folds: &[Range<usize>],
        keep: impl Fn(&Range<usize>) -> bool,
    ) {
        let mut other = hidden.other.clone();
        other.sort_by_key(key);
        self.refold(
            doc.id,
            0..doc.text.len(),
            |fold| other.binary_search_by_key(&key(fold), key).is_ok() && keep(fold),
            folds,
            ELLIPSIS,
        );
    }

    /// Takes the current window's cursors to `offset` if it shows buffer `id`, as Org moves
    /// point.
    fn org_move_cursor(&mut self, id: BufferId, offset: usize) {
        let (window, _) = self.current_mut();
        if window.buffer() == id {
            window.selections.update(|selection| {
                selection.move_to(offset);
                Ok::<(), ()>(())
            });
        }
    }
}

mod doc;
mod reveal;
mod tab_level;

pub use reveal::OrgEdit;

#[cfg(test)]
mod tests;
