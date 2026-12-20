//! The list of projects `project-switch-project` reads (ADR 0197): the scan its prompt asked
//! for, started on the scanning thread with the roots oso knows, the recent files and
//! `[projects]`, and the roots it finds, handed to the editor as rows.
//!
//! Must not depend on: key presses or how a frame is drawn. The file system is looked at on the
//! scanning thread, never here, and nothing here logs what it found.
//!
//! A row is a root's path from the home directory as `~/`, drawn name first (ADR 0330), and says
//! `open` when a buffer's project is that root. A root whose path is not UTF-8 or holds a control
//! or invisible character is left out, as a row's text is the answer, read back as the root's
//! path, and shows as it is. The rows a scan found by its end are what the next list opens with,
//! until its own scan comes.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use oso_core::complete::{Candidate, Picked};

use super::{App, UserEvent, Waker};
use crate::commands::PROJECTS_LIST;
use crate::project::scan::{Limits, Scan, Scanned, Scanner};
use crate::sessions::spaces::stored::is_plain;

/// What `open` says of a row.
const OPEN: &str = "open";

/// The rows the newest scan has found, as text and annotation, and its generation.
#[derive(Default)]
pub(super) struct LastScan {
    generation: u64,
    rows: Vec<(Box<str>, &'static str)>,
}

/// The scanner for the app, waking the event loop with [`UserEvent::Scanned`].
pub(super) fn scanner(waker: &Waker) -> Scanner {
    let waker = Mutex::new(waker.clone());
    Scanner::new(super::home(), move |scanned| {
        waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(UserEvent::Scanned(scanned))
    })
}

impl App {
    /// Starts the scan a list of projects asked for, if any. The scan before it, if one runs,
    /// has been stopped.
    pub(super) fn start_project_scans(&mut self) {
        let Some(request) = self.editor.take_project_scan() else {
            return;
        };
        let home = super::home();
        let projects = self.configuration.projects();
        let search = (projects.search_path.iter())
            .filter_map(|written| crate::config::expand(written, home.as_deref()))
            .collect();
        let depth = projects.search_depth();
        self.project_rows = LastScan {
            generation: request.generation,
            rows: Vec::new(),
        };
        self.scanner.scan(Scan {
            request,
            known: self.known_roots(),
            recent: self.editor.recent_files().to_vec(),
            search,
            depth,
            limits: Limits::default(),
        });
    }

    /// The scan found roots, or ended: the list takes them as rows, if the scan is still its
    /// list's, and a scan that ended leaves them for the next list.
    pub(super) fn scanned(&mut self, scanned: Scanned) {
        // Only the newest list's scan is still waited for.
        if scanned.generation != self.project_rows.generation {
            return;
        }
        let open: HashSet<PathBuf> = (self.open_projects())
            .filter_map(|id| self.editor.project(id))
            .map(|project| project.root().to_path_buf())
            .collect();
        let rows: Vec<(Box<str>, &'static str)> = (scanned.roots.iter())
            .filter_map(|root| {
                let text = row(&self.editor, root)?;
                let note = if open.contains(root) { OPEN } else { "" };
                Some((text, note))
            })
            .collect();
        let candidates = (rows.iter())
            .map(|(text, note)| candidate(text, note))
            .collect();
        self.project_rows.rows.extend(rows);
        if scanned.end.is_some() {
            let kept: Vec<Candidate> = (self.project_rows.rows.iter())
                .map(|(text, note)| candidate(text, note))
                .collect();
            self.editor.set_listed(PROJECTS_LIST, kept.into());
        }
        (self.editor).projects_scanned(scanned.generation, candidates, scanned.end);
        self.request_redraw();
    }
}

/// The candidate whose row is `text`, saying `note` after its directory while there is room.
fn candidate(text: &str, note: &str) -> Candidate {
    Candidate::picked(text, "", Picked::place(0).with_word_giving_way(note))
}

/// The row of `root`: its path from the home directory as `~/`, if it is UTF-8 with no control
/// or invisible character.
fn row(editor: &oso_core::editor::Editor, root: &std::path::Path) -> Option<Box<str>> {
    root.to_str()?;
    let text = editor.recent_file_row(root);
    text.chars().all(is_plain).then(|| text.into_boxed_str())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use oso_core::editor::Editor;

    #[test]
    fn a_row_is_the_path_from_home_and_a_root_that_would_mislead_is_left_out() {
        let mut editor = Editor::default();
        editor.set_home(Some(PathBuf::from("/u")));
        let row = |path: &str| super::row(&editor, Path::new(path)).map(String::from);
        assert_eq!(row("/u/src/oso").as_deref(), Some("~/src/oso"));
        assert_eq!(row("/srv/x").as_deref(), Some("/srv/x"));
        for misleading in ["/u/a\u{7}b", "/u/a\u{202e}b", "/u/a\u{200b}b"] {
            assert_eq!(row(misleading), None, "{misleading:?}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let bytes = std::ffi::OsStr::from_bytes(b"/u/a\xffb");
            assert_eq!(super::row(&editor, Path::new(bytes)), None);
        }
    }
}
