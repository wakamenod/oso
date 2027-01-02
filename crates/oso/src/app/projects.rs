//! Each file's project (ADR 0114): asking the thread that finds them, taking in its answers,
//! and the record of trusted projects, which another thread reads and writes; and a file's
//! EditorConfig read again after `C-x C-w` or a dev restart (ADR 0115), which another thread
//! reads.
//!
//! Must not depend on: key presses or how a frame is drawn. Projects are found, and the record
//! read and written, on their own threads, never here.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use oso_core::editor::{Editor, ProjectRequest};

use super::{App, UserEvent, Waker};
use crate::config::{Record, TrustFile};
use crate::loader::{EditorConfigReader, Home};
use crate::project::{Detector, Trusted};

/// The thread that finds projects, waking the event loop with [`UserEvent::Projects`]. It never
/// takes the home directory for a project.
pub(super) fn detector(waker: &Waker) -> Detector {
    let waker = Mutex::new(waker.clone());
    Detector::new(super::home(), move || {
        waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(UserEvent::Projects)
    })
}

/// The home directory, after which no EditorConfig is read, and the thread that reads
/// EditorConfig after `C-x C-w`, waking the event loop with [`UserEvent::EditorConfig`].
pub(super) fn editorconfig_reader(waker: &Waker) -> (Home, EditorConfigReader) {
    let home = Home::new(super::home());
    let waker = Mutex::new(waker.clone());
    let reader = EditorConfigReader::new(home.clone(), move || {
        waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(UserEvent::EditorConfig)
    });
    (home, reader)
}

/// Hands `requests` to the thread that finds projects. A file it cannot take is in no project
/// then, so that nothing waits for an answer that never comes.
fn hand_over(
    editor: &mut Editor,
    detector: &mut Detector,
    requests: Vec<ProjectRequest>,
    trusted: &Trusted,
) {
    for request in requests {
        if !detector.find(request.clone(), Arc::clone(trusted)) {
            editor.project_found(&request, None);
        }
    }
}

impl App {
    /// Takes the thread that reads the record of trusted projects, and has it wake the event
    /// loop when it finds something new. Called once, before the window opens.
    pub fn set_trust_file(&mut self, trust_file: Option<TrustFile>) {
        if let Some(trust_file) = &trust_file {
            let waker = self.waker.clone();
            trust_file.set_wake(move || {
                let _ = waker.send(UserEvent::Trust);
            });
        }
        (self.editor).set_trust_record_unread(trust_file.is_some());
        self.trust_file = trust_file;
    }

    /// Hands what a person changed of the record of trusted projects to its thread, to make in
    /// the file. With no file, nothing could be changed: the commands refuse while none is read.
    pub(super) fn write_trust(&mut self) {
        let changes = self.editor.take_trust_changes();
        if let Some(trust_file) = &self.trust_file {
            trust_file.change(changes);
        }
    }

    /// oso is going: hands over what a person changed of the record, and waits a little for it
    /// to be made, as `untrust-project` already said it was done.
    pub(super) fn finish_trust(&mut self) {
        self.write_trust();
        if let Some(trust_file) = &self.trust_file {
            trust_file.finish(std::time::Duration::from_secs(1));
        }
    }

    /// The roots the record of trusted projects holds now, for a thread to compare with.
    pub(super) fn trusted_list(&self) -> Trusted {
        self.editor
            .trust_list()
            .map(|list| list.paths().map(PathBuf::from).collect())
            .unwrap_or_else(|| Arc::from([]))
    }

    /// Hands the files whose project is wanted to the thread that finds them, with the roots
    /// trusted now.
    pub(super) fn find_projects(&mut self) {
        let requests = self.editor.take_project_requests();
        if requests.is_empty() {
            return;
        }
        let trusted = self.trusted_list();
        hand_over(&mut self.editor, &mut self.projects, requests, &trusted);
    }

    /// Hands the files whose EditorConfig is wanted again, after `C-x C-w` or a dev restart, to
    /// the thread that reads it (ADR 0115).
    pub(super) fn read_editorconfigs(&mut self) {
        for request in self.editor.take_editorconfig_requests() {
            self.editorconfigs.read(request);
        }
    }

    /// The thread read EditorConfig: gives what it found to the buffers whose files are still
    /// where they were when asked, and says what was skipped in `*Messages*`.
    pub(super) fn editorconfigs_read(&mut self) {
        for (request, found) in self.editorconfigs.take() {
            if self.editor.editorconfig_read(&request, found.applied) {
                for note in found.notes {
                    self.editor.note(note);
                }
            }
        }
        // A new place may give no size where the old one did (ADR 0392).
        self.start_indent_reads();
        // `*Messages*` may be shown.
        self.request_redraw();
    }

    /// The thread found projects: gives them to their buffers, and asks for a frame, as the
    /// modeline may name one.
    pub(super) fn projects_found(&mut self) {
        let (answers, roots) = self.projects.take();
        // A pull request's head's worktree (ADR 0321), or a start in a space's repository or
        // worktree (ADR 0163).
        if !roots.is_empty() {
            let mut roots = roots;
            self.head_roots_found(&mut roots);
            self.review_roots_found(roots);
            self.request_redraw();
        }
        if answers.is_empty() {
            return;
        }
        let mut ids = Vec::with_capacity(answers.len());
        for (request, found) in answers {
            ids.push(request.buffer);
            self.editor.project_found(&request, found);
        }
        crate::commands::projects_found(&mut self.editor);
        // A file a server's answer led to joins it once it is known to be in no project.
        self.projects_known(&ids);
        self.starting.ask();
        self.settle_opens();
        self.request_redraw();
    }

    /// The record of trusted projects' thread found something: gives the record to the editor,
    /// says what it said, and asks for a frame, as the modeline may say `restricted`. What a
    /// person changed since goes to the thread first, so that an older record never undoes it.
    pub(super) fn trust_reported(&mut self) {
        self.write_trust();
        let Some(look) = self.trust_file.as_ref().and_then(TrustFile::take) else {
            return;
        };
        let first = look.record.is_some() && !self.starting.trust_read;
        if let Some(record) = look.record {
            self.editor.set_trust_list(match record {
                Record::Read(list) => Some(list),
                Record::Refused => None,
            });
            self.starting.trust_read = true;
            self.editor.set_trust_record_unread(false);
            crate::commands::projects_found(&mut self.editor);
        }
        for said in look.said {
            self.editor.message(said);
        }
        self.servers_follow_trust();
        self.watch.try_failed_listings_again();
        self.starting.ask();
        self.settle_opens();
        // A native resume that waited for the record goes (ADR 0165, part 4a), unless all
        // that waits still waits for the configuration.
        if first && !self.starts_wait() {
            self.release_held_starts();
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use oso_core::buffer::{Baseline, Buffer};
    use oso_core::editor::Editor;

    use super::{Detector, hand_over};

    /// Once the thread has gone, a file's project is known to be none rather than looked for
    /// for good (ADR 0117): the review menu's keys and a macro's replay wait for it.
    #[test]
    fn a_file_the_thread_cannot_take_is_looked_for_no_more() {
        // It ends at its first answer, as once the UI has gone.
        let mut detector = Detector::new(None, || false);
        let mut buffer = Buffer::visiting("/nowhere/a.rs".into());
        buffer.finish_empty();
        buffer.set_baseline(Baseline {
            location: "/nowhere/a.rs".into(),
            file: None,
        });
        let mut editor = Editor::with_buffer(buffer);
        let id = editor.tiled().0.buffer();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            editor.request_project(id);
            assert!(editor.project_looked_for(id));
            let requests = editor.take_project_requests();
            hand_over(&mut editor, &mut detector, requests, &Arc::from([]));
            if !editor.project_looked_for(id) {
                break;
            }
            assert!(Instant::now() < deadline, "the thread never went");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
