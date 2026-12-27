//! The files that a name in a run's output may mean, when several have it (ADR 0361, step 2): a
//! prompt offers them, and the one picked opens and is taken for the name from then on.
//!
//! Must not depend on: the disk; what is offered was looked at on the look's thread, and opening
//! it asks the loader as `C-x C-f` does.
//!
//! - The prompt opens only if no key came since the one that asked, so that nothing typed
//!   meanwhile picks (ADR 0207); else the echo area says how many files have the name.
//! - It keeps no history and offers each file from the root, escaped. Two that read alike open
//!   neither.
//! - What is picked opens only if the window that asked still shows what it did. It is kept by
//!   root and name, in memory, for at most [`MAX_PICKED`] names a root.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::complete::Candidate;
use oso_core::editor::CompletionStyle;

use super::{App, Looked, places};
use crate::commands::runs::PICK;
use crate::git::printable;

/// The most of a path that is shown, in characters.
const MAX_SHOWN: usize = 200;
/// The most names of a root whose file is remembered, and the most roots.
const MAX_PICKED: usize = 64;

/// The files offered, and what they were looked for for.
#[derive(Debug)]
pub(super) struct Choosing {
    looked: Looked,
    root: PathBuf,
    offered: Vec<String>,
}

impl App {
    /// Offers the files that `looked` found for one name.
    pub(super) fn offer_files(&mut self, looked: Looked) {
        let Some(found) = &looked.found else {
            return;
        };
        let (named, count) = (printable(&found.named, MAX_SHOWN), found.paths.len());
        if self.dispatcher.received() != looked.received {
            let said = format!("{count} files have the name {named}; ask again to choose");
            return self.editor.echo_withheld_text(said);
        }
        let root = self.editor.run_root(looked.run);
        let shown = |path: &PathBuf| {
            let path = path.strip_prefix(&root).unwrap_or(path);
            printable(&path.to_string_lossy(), MAX_SHOWN)
        };
        let offered: Vec<String> = found.paths.iter().map(shown).collect();
        let items: Arc<[Candidate]> = (offered.iter())
            .map(|text| Candidate::new(text.clone(), "", ""))
            .collect();
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        let editor = &mut self.editor;
        let opened = self.dispatcher.read_for_host(editor, PICK, |editor| {
            let label = format!("{count} files have this name. Open {named}: ");
            let prompt = editor.open_completion_as(label, PICK, items, style)?;
            editor.keep_out_of_history(prompt);
            Ok(prompt)
        });
        if opened.is_none() {
            return (self.editor)
                .message("A prompt is open; the files of this name were not offered");
        }
        self.runs.choosing = Some(Choosing {
            looked,
            root,
            offered,
        });
        self.request_redraw();
    }

    /// Opens `picked`, one of the files the prompt offered, and remembers it for the name.
    pub(super) fn run_file_picked(&mut self, picked: &str) {
        let Some(choosing) = self.runs.choosing.take() else {
            return self.editor.message("No name waits for a file to be picked");
        };
        let Choosing {
            looked,
            root,
            offered,
        } = choosing;
        let here = self.editor.window();
        if here.id() != looked.window || here.buffer() != looked.shown {
            return;
        }
        let mut alike = (offered.iter().enumerate()).filter(|(_, text)| *text == picked);
        let at = match (alike.next(), alike.next()) {
            (Some((at, _)), None) => at,
            (Some(_), Some(_)) => {
                return (self.editor).message("Two of the files offered read alike; not opened");
            }
            (None, _) => return self.editor.message("Not one of the files offered"),
        };
        let Some((path, named)) = (looked.found.as_ref())
            .and_then(|found| Some((found.paths.get(at)?.clone(), found.named.clone())))
        else {
            return;
        };
        if let Some(name) = places::bare(&named) {
            self.remember_file(&root, name, &path);
        }
        self.go_to_place(&looked, path);
    }

    /// Notes that `name` means `path` in the runs of `root`.
    fn remember_file(&mut self, root: &Path, name: &str, path: &Path) {
        let picked = &mut self.runs.picked;
        if picked.len() >= MAX_PICKED && !picked.contains_key(root) {
            picked.clear();
        }
        let files = picked.entry(root.to_owned()).or_default();
        if files.len() >= MAX_PICKED && !files.contains_key(name) {
            files.clear();
        }
        files.insert(name.to_owned(), path.to_owned());
    }
}
