//! `*report: NAME*` in the app (ADR 0352, section 10): `session-report-show` writes it at once from what oso keeps, and
//! again once git has said what changed since; its `g` does both again, and its `RET` opens a file.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk or runs git.
//!
//! - What it says is `sessions::report::page`'s, made from what the orchestrator's tool answers with.
//! - Each look at a report has a number, and only the last look's answer is written: a slow one never writes an older
//!   report over a newer one.
//! - The buffer is withheld from agents for good.

use std::path::PathBuf;
use std::time::Instant;

use oso_core::buffer::{BufferId, Mode};

use super::super::super::hosting::reports::Last;
use super::{Asked, NOT_READ_YET, Of, What, not_known};
use crate::app::App;
use crate::sessions::identity::SessionId;
use crate::sessions::report::page;
use crate::sessions::report::reply::Compared;
use crate::sessions::reports::Filed;
use crate::sessions::tools::report::Part;
use crate::sessions::worker::SessionKey;

/// What the first writing says of the files, before git has answered.
const COMPARING: &str = "oso compares the files now";

/// The reports shown, each in its buffer.
#[derive(Debug, Default)]
pub(in crate::app::sessions::tools) struct Pages {
    pages: Vec<Page>,
    /// The number of the last look at any of them.
    looks: u64,
}

#[derive(Debug)]
struct Page {
    buffer: BufferId,
    of: SessionId,
    /// The last look at it, whose answer is waited for or written.
    look: u64,
    /// The file each line names.
    files: Vec<(usize, PathBuf)>,
}

impl Pages {
    /// The person looks at the report of `of`: the number of this look, if it has a buffer.
    fn look(&mut self, of: &SessionId) -> Option<u64> {
        let page = self.pages.iter_mut().find(|page| page.of == *of)?;
        self.looks += 1;
        page.look = self.looks;
        Some(page.look)
    }

    /// The page of `of` that waits for look `look`, unless a later one took its place.
    fn waiting(&mut self, of: &SessionId, look: u64) -> Option<&mut Page> {
        (self.pages.iter_mut()).find(|page| page.of == *of && page.look == look)
    }
}

impl App {
    /// `session-report-show` of session `key`.
    pub(in crate::app) fn show_report(&mut self, key: SessionKey) {
        let Some(session) = self.hosting.table().get(key) else {
            return;
        };
        let of = Of {
            key,
            id: session.id.clone(),
            name: session.name.clone(),
        };
        match self.hosting.last_report(&of.id) {
            Last::NotRead => return self.editor.message(NOT_READ_YET),
            Last::None => {
                let said = format!("{} has filed no report", of.name);
                return self.editor.message(said);
            }
            Last::Filed(_) => {}
        }
        let editor = &mut self.editor;
        let pages = &mut self.hosting.tools.reports.pages;
        pages.retain(|page| editor.buffer(page.buffer).is_some());
        let shown = pages.iter().find(|page| page.of == of.id);
        let buffer = shown.map(|page| page.buffer).unwrap_or_else(|| {
            let name = format!("*report: {}*", of.name);
            let buffer = editor.add_internal_buffer(name, Mode::Report);
            if let Some(shown) = editor.buffer_mut(buffer) {
                shown.withhold_from_agents();
            }
            editor.set_wraps(buffer, true);
            pages.push(Page {
                buffer,
                of: of.id.clone(),
                look: 0,
                files: Vec::new(),
            });
            buffer
        });
        self.compare_shown(of);
        self.editor.show(buffer);
        self.request_redraw();
    }

    /// `g` in the buffer.
    pub(in crate::app) fn compare_report_again(&mut self) {
        let shown = self.report_in_front().map(|page| page.of.clone());
        let key = shown.and_then(|id| {
            let session = (self.hosting.table().iter()).find(|session| session.id == id);
            session.map(|session| session.key)
        });
        match key {
            Some(key) => self.show_report(key),
            None => self.editor.message("That session is no longer here"),
        }
    }

    /// `RET` in the buffer, on line `line`.
    pub(in crate::app) fn visit_reported(&mut self, line: usize) {
        let named = self.report_in_front().and_then(|page| {
            let file = page.files.iter().find(|(at, _)| *at == line);
            file.map(|(_, path)| path.clone())
        });
        match named {
            Some(path) => {
                (self.editor).request_visit(path, oso_core::load::UNASKED);
                self.serve_files();
            }
            None => self.editor.message("No file on this line"),
        }
    }

    fn report_in_front(&self) -> Option<&Page> {
        let front = self.editor.window().buffer();
        (self.hosting.tools.reports.pages.iter()).find(|page| page.buffer == front)
    }

    /// Writes the last report of `of`, which the person sees now, and asks git what changed since.
    fn compare_shown(&mut self, of: Of) {
        let Last::Filed(filed) = self.hosting.last_report(&of.id) else {
            return;
        };
        let filed = Box::new(filed.clone());
        let Some(look) = self.hosting.tools.reports.look(&of.id) else {
            return;
        };
        self.hosting.report_seen(&of.id);
        self.write_report_page(&of, &filed, not_known(COMPARING), look);
        let Some(session) = self.hosting.table().get(of.key) else {
            return;
        };
        let worker = self.caller_of(session);
        let asked = Asked {
            pending: None,
            of,
            started: Instant::now(),
            what: What::Show { filed, look },
        };
        self.compare_files(asked, &worker);
    }

    /// Writes report `filed` of `of` in its buffer, its files being as `since` says, if that is still there and look
    /// `look` was the last at it.
    pub(super) fn write_report_page(&mut self, of: &Of, filed: &Filed, since: Compared, look: u64) {
        let claims = &filed.report.words.commands;
        let facts = self.report_facts(of, claims, since, filed.tree.clone());
        let Some(ran) = self.ran_of(of, Part::All, None, claims) else {
            return;
        };
        let written = page::page(&of.name, &filed.report, &facts, &ran);
        let Some(directory) =
            (self.hosting.table().get(of.key)).map(|session| session.directory.clone())
        else {
            return;
        };
        let editor = &mut self.editor;
        let Some(page) = self.hosting.tools.reports.waiting(&of.id, look) else {
            return;
        };
        editor.set_internal_text(page.buffer, &written.text);
        let _ = editor.set_internal_highlights(page.buffer, written.faces);
        page.files = (written.files.into_iter())
            .map(|(line, path)| (line, directory.join(path)))
            .collect();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use super::*;

    #[test]
    fn only_the_last_looks_answer_is_written() {
        let [one, other] = [1, 2].map(|byte| SessionId::from_random([byte; 16]));
        let mut editor = Editor::default();
        let mut page = |of: &SessionId| Page {
            buffer: editor.add_internal_buffer("*report: a*", Mode::Report),
            of: of.clone(),
            look: 0,
            files: Vec::new(),
        };
        let mut pages = Pages {
            pages: vec![page(&one), page(&other)],
            looks: 0,
        };
        let first = pages.look(&one).unwrap();
        assert!(pages.waiting(&one, first).is_some());
        // `g` while git still answers the first, whose answer may come before or after the second's.
        let second = pages.look(&one).unwrap();
        for _ in 0..2 {
            assert!(pages.waiting(&one, first).is_none());
            assert!(pages.waiting(&one, second).is_some());
        }
        // A look at another report is not one at this.
        pages.look(&other).unwrap();
        assert!(pages.waiting(&one, second).is_some());
        // The buffer was closed and opened again: an answer to a look before that is none of the new one's.
        pages.pages[0] = page(&one);
        pages.look(&one).unwrap();
        assert!(pages.waiting(&one, second).is_none());
    }
}
