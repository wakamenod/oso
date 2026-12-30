//! The drafts in native sessions' composers across `oso-restart` (ADR 0165, "Drafts across
//! `oso-restart`, as amended"): the instance going names each composer, and the new one puts each
//! draft back into its session's composer, or into a buffer of its own.
//!
//! Must not depend on: key presses or how a frame is drawn. The state's field is written and read
//! by the restart state's own module.
//!
//! - **Back in its composer:** of the session of that id which this instance's record has as a
//!   native one, while that composer is empty and not secret. Point goes back where it was, and the
//!   composer is hidden again if the person had hidden it (ADR 0308). It is modified, as a
//!   composer that holds text is.
//! - **Else in `*draft: NAME*`:** a session archived or forgotten since, a record that did not
//!   read, a session now in the TUI, or a composer that holds text already. The buffer is the
//!   person's, withheld from agents as the composer was, visits no file and is modified: an exit
//!   asks about it, and a later restart refuses it until the person saves or kills it. The echo
//!   area names it. Nothing of it is written anywhere.
//! - **Once:** as the state is taken, or, where the record is not read yet, as it is read. A
//!   restart that stays in the instance going drops those not put back yet: it keeps them.

use oso_core::buffer::{BufferId, Mode, Replacement};
use oso_core::display_map::DisplaySnapshot;
use oso_core::rope::Rope;
use oso_core::selection::SelectionSet;
use oso_core::sum_tree::Bias;
use oso_core::window::DockSlot;

use crate::app::App;
use crate::app::sessions::{empty_composer, withheld_draft};
use crate::carry::native_drafts::{Draft, NativeDraft};
use crate::carry::native_outputs::CarriedOutput;

/// What a restart's state carries of the composers, until it is put back.
#[derive(Debug, Default)]
pub(super) struct Coming {
    drafts: Vec<(NativeDraft, Rope)>,
    /// The sessions whose composers showed.
    composers: Vec<String>,
    /// And the output of their shell commands (ADR 0374).
    pub(super) outputs: Vec<CarriedOutput>,
}

/// `offset` moved to the start of the display cluster it is in, or the end.
fn clip(display: &DisplaySnapshot, offset: usize) -> usize {
    display.display_point_to_offset(display.offset_to_display_point(offset), Bias::Left)
}

impl App {
    /// Each native session's composer, by its session: what a restart carries the drafts of. A
    /// session set aside while it runs in the TUI keeps its composer too (part 4d).
    pub(in crate::app) fn drafts_to_carry(&self) -> Vec<Draft> {
        let natives = &self.hosting.natives;
        (natives.map.iter().chain(natives.aside.iter()))
            .filter_map(|(key, native)| {
                let composer = native.composing.buffer?;
                let session = self.hosting.table.get(*key)?;
                Some(Draft {
                    id: session.id.as_str().to_owned(),
                    name: session.name.clone(),
                    composer,
                })
            })
            .collect()
    }

    /// A restart's state carries `drafts`, each with its text: each goes back now if the record
    /// is read, else as it is read.
    pub(in crate::app) fn native_drafts_carried(&mut self, drafts: Vec<(NativeDraft, Rope)>) {
        self.hosting.natives.resuming.drafts.drafts = drafts;
        self.put_native_drafts_back();
    }

    /// A restart's state names the sessions `ids` whose composers showed: each shows again, now if the
    /// record is read, else as it is read. Every other comes hidden (ADR 0308, "Called and put away,
    /// as amended").
    pub(in crate::app) fn native_composers_carried(&mut self, ids: Vec<String>) {
        self.hosting.natives.resuming.drafts.composers = ids;
        self.put_native_drafts_back();
    }

    fn show_native_composers_carried(&mut self) {
        let ids = std::mem::take(&mut self.hosting.natives.resuming.drafts.composers);
        let shown: Vec<BufferId> = (self.hosting.table.iter())
            .filter(|session| session.native && ids.iter().any(|id| id == session.id.as_str()))
            .filter_map(|session| Some(self.hosting.natives.map.get(&session.key)?.buffer))
            .collect();
        for transcript in shown {
            (self.editor).set_dock_hidden(transcript, DockSlot::Composer, false);
        }
    }

    /// Once the record of sessions is read, or if it never will be: the drafts a restart's state
    /// carries go back, each into its session's composer or a buffer of its own.
    pub(in crate::app) fn put_native_drafts_back(&mut self) {
        if !self.hosting.adopting.recalled && self.sessions.is_some() {
            return;
        }
        self.put_native_outputs_back();
        self.show_native_composers_carried();
        let drafts = std::mem::take(&mut self.hosting.natives.resuming.drafts.drafts);
        if drafts.is_empty() {
            return;
        }
        let mut kept = Vec::new();
        for (draft, text) in drafts {
            let text = text.to_string();
            if !self.draft_to_composer(&draft, &text) {
                kept.extend(self.draft_to_buffer(&draft.name, &text));
            }
        }
        if !kept.is_empty() {
            let names: Vec<&str> = (kept.iter())
                .filter_map(|id| self.editor.buffer(*id).map(oso_core::buffer::Buffer::name))
                .collect();
            let message = format!(
                "oso-restart: a draft whose session did not come back is in {}",
                names.join(", ")
            );
            self.editor.message(message);
        }
        self.request_redraw();
    }

    /// Puts `draft`, whose text is `text`, into its session's composer. Whether it did.
    fn draft_to_composer(&mut self, draft: &NativeDraft, text: &str) -> bool {
        let key = (self.hosting.table.iter())
            .find(|session| session.id.as_str() == draft.id && session.native)
            .map(|session| session.key);
        let Some((key, transcript)) =
            key.and_then(|key| Some((key, self.hosting.natives.map.get(&key)?.buffer)))
        else {
            return false;
        };
        let Some(id) = self.composer(key) else {
            return false;
        };
        if !self.editor.buffer(id).is_some_and(empty_composer) {
            return false;
        }
        let edit = Replacement { range: 0..0, text };
        if self.editor.apply_edits(id, &[edit]).is_err() {
            return false;
        }
        let window = self.editor.dock_window(transcript, DockSlot::Composer);
        if let Some((window, buffer)) = window.and_then(|w| self.editor.window_mut_of(w)) {
            window.selections = SelectionSet::new(clip(&buffer.display(), draft.point));
        }
        (self.editor).set_dock_hidden(transcript, DockSlot::Composer, draft.hidden);
        true
    }

    /// Puts `text`, the draft of the session named `name`, into a buffer of its own, which it
    /// returns.
    fn draft_to_buffer(&mut self, name: &str, text: &str) -> Option<BufferId> {
        let base = format!("*draft: {}*", crate::sessions::identity::clean_name(name));
        let called = (1..)
            .map(|n| match n {
                1 => base.clone(),
                n => format!("{base}<{n}>"),
            })
            .find(|called| self.editor.buffer_named(called).is_none())?;
        let id = withheld_draft(&mut self.editor, &called, Mode::Fundamental, "");
        let edit = Replacement { range: 0..0, text };
        if let Err(e) = self.editor.apply_edits(id, &[edit]) {
            log::warn!("oso-restart: a draft could not be put back: {e:?}");
        }
        Some(id)
    }
}
