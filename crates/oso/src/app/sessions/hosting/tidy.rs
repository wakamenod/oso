//! `sessions-tidy` (ADR 0275, section 5): `*sessions tidy*` lists the sessions to archive, as
//! `sessions::tidy` chooses them, and one question asks; `y` archives each one listed that still
//! may be, and their buffers close as any archive's do. No tool reaches it.
//!
//! Must not depend on: key presses or how a frame is drawn.

use oso_core::buffer::BufferId;

use super::super::super::App;
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::tidy::{Looked, offered};
use crate::sessions::worker::SessionKey;

/// The plan's buffer, and the sessions its question was asked about.
#[derive(Debug, Default)]
pub(in crate::app) struct Tidy {
    plan: Option<BufferId>,
    asked: Option<Vec<SessionKey>>,
}

/// The plan's buffer's name.
const PLAN: &str = "*sessions tidy*";

impl App {
    /// `sessions-tidy`: lists the sessions to archive, those untouched `days` or more among
    /// them, in `*sessions tidy*`, and asks once.
    pub(in crate::app) fn sessions_tidy(&mut self, days: u32) {
        let listed = self.tidy_offered(days);
        if listed.is_empty() {
            return self.editor.message(format!(
                "Nothing to tidy: no stopped session of a closed space, none untouched for {days} days"
            ));
        }
        let mut text = format!(
            "Sessions to archive, with their buffers ({}):\n\n",
            listed.len()
        );
        for (_, row) in &listed {
            text.push_str(row);
            text.push('\n');
        }
        text.push_str("\ny in the question archives them all; A under Archived brings one back.\n");
        if !super::super::show_withheld(&mut self.editor, &mut self.hosting.tidy.plan, PLAN, &text)
        {
            return self
                .editor
                .message("Cannot show *sessions tidy* now".to_owned());
        }
        let counted = super::super::worktrees::sessions_counted(listed.len());
        match self.ask_confirm(format!("Archive {counted} and close their buffers?")) {
            Ok(_) => self.hosting.tidy.asked = Some(listed.into_iter().map(|(k, _)| k).collect()),
            Err(e) => self.editor.message(e.to_string()),
        }
    }

    /// The sessions `sessions-tidy` offers, with their plan rows: name, why and directory.
    fn tidy_offered(&self, days: u32) -> Vec<(SessionKey, String)> {
        let now = now_ms();
        let spaces = self.watch.spaces();
        (self.hosting.table().iter())
            .filter_map(|session| {
                let space_closed = (self.space_of_session(session))
                    .and_then(|at| spaces.get(at))
                    .is_some_and(|space| !space.is_open());
                let looked = Looked {
                    archived: session.archived,
                    pinned: session.pinned,
                    run: session.run,
                    changed: session.changed,
                    space_closed,
                };
                let why = offered(&looked, now, days)?;
                let row = format!(
                    "  {}  {}  {}",
                    session.name,
                    why.said(),
                    session.directory.display()
                );
                Some((session.key, row))
            })
            .collect()
    }

    /// Forgets the sessions a tidy's question was about, as another question opens.
    pub(in crate::app) fn forget_tidy_asked(&mut self) {
        self.hosting.tidy.asked = None;
    }

    /// `y` to a tidy's question: each session listed that is still not archived, pinned or
    /// running is archived, and its buffers close once nothing keeps them. Whether the question
    /// was a tidy's.
    pub(in crate::app) fn tidy_confirmed(&mut self) -> bool {
        let Some(asked) = self.hosting.tidy.asked.take() else {
            return false;
        };
        let mut archived = 0;
        for key in asked {
            let Some(session) = self.hosting.table.get_mut(key) else {
                continue;
            };
            if session.archived || session.pinned || session.runs() {
                continue;
            }
            session.archived = true;
            let id = session.id.clone();
            archived += 1;
            self.drop_session_images(id);
            self.archived_buffers_close(key);
        }
        if let Some(plan) = self.hosting.tidy.plan.take() {
            self.editor.remove_internal_buffer(plan);
        }
        self.remember_sessions();
        self.sessions_touched();
        let counted = super::super::worktrees::sessions_counted(archived);
        self.editor.message(format!(
            "Archived {counted}; A under Archived brings one back"
        ));
        true
    }
}
