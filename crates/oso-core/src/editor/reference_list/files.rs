//! The project's files in the list over a session's composer (ADR 0373): the walk that finds them,
//! what choosing one puts in the draft, and the preview of the selected one.
//!
//! Must not depend on: `command` or `keymap`, the host's I/O, or how a path is written for a session,
//! which the host says ([`ReferenceFiles::put`]).
//!
//! - The names come first and keep their places, as the list's order takes them for its history: the
//!   files the walk finds go after them, the shorter first (ADR 0114).
//! - Links are not listed: a link's name does not say whether it leads to a file that may hold secrets.
//! - A file whose open buffer withholds its text goes as its path alone: the session's program would
//!   read the secret from disk.
//! - A file goes in only once a frame drew its row as the selected one, as a name does.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::ReferenceRow;
use crate::buffer::{Buffer, BufferId};
use crate::editor::file_preview::{Lister, PreviewAt, Wanted};
use crate::editor::visits::VisitColumn;
use crate::editor::{Editor, Preview};
use crate::minibuffer::PromptId;

/// The files the list offers beside its names.
#[derive(Clone, Debug)]
pub struct ReferenceFiles {
    /// The project's root, which is walked.
    pub root: PathBuf,
    /// Where the session runs: a path inside is written from there.
    pub directory: PathBuf,
    /// The session reads the file an `@PATH` names: else paths go in alone.
    pub mentions: bool,
    /// What the file at a path from the root puts in the draft.
    pub put: PutFile,
}

/// What the file at `path` from the root of `files` puts in the draft, after the character `before`,
/// if there is one, in place of its `@`; `None` for one that is not offered. One `withheld`, as an
/// open buffer of it holds a secret, must not be attached.
pub type PutFile =
    fn(files: &ReferenceFiles, path: &str, withheld: bool, before: Option<char>) -> Option<FilePut>;

/// What a file puts in the draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePut {
    /// The text, in place of the `@`.
    pub text: String,
    /// The session's program reads the file for the message: else only its path goes.
    pub attaches: bool,
}

/// What an answer with no row selected says while files are still being found.
const STILL_FINDING: &str = "Still finding files";

impl Editor {
    /// Asks for the walk of `files` for the list `prompt`, whose names are those of `rows`.
    pub(super) fn walk_references(
        &mut self,
        prompt: PromptId,
        rows: &[ReferenceRow],
        files: &ReferenceFiles,
    ) {
        let names: Arc<[String]> = rows.iter().map(|row| row.name.to_owned()).collect();
        self.reference_preview.reset();
        self.walk_into(prompt, files.root.clone(), names, false);
    }

    /// The files the list over the selected composer offers, each putting in what `put` says: none for
    /// a session in no project.
    pub fn composers_files(&self, put: PutFile) -> Option<ReferenceFiles> {
        let (host, _) = self.current().0.docked()?;
        let transcript = self.buffer(host)?;
        let root = self.project(transcript.project()?)?.root().to_path_buf();
        Some(ReferenceFiles {
            root,
            directory: transcript.session_directory()?.to_path_buf(),
            mentions: self.reads_mentions(host),
            put,
        })
    }

    /// The host said whether `host`'s session reads the file an `@PATH` names: a list open over its
    /// composer goes by that too, as one opened before the composer's first frame was told nothing.
    pub(in crate::editor) fn list_reads_mentions(&mut self, host: BufferId, reads: bool) {
        let list = (self.reference_list.as_mut()).filter(|list| list.host == Some(host));
        if let Some(files) = list.and_then(|list| list.files.as_mut()) {
            files.mentions = reads;
        }
    }

    /// An answer came with no row selected: if a file still being found may match, says so, and the
    /// list stays.
    pub(super) fn says_still_finding(&mut self) -> bool {
        let finding = self.project_files_pending();
        if finding {
            self.prompt_says(STILL_FINDING);
        }
        finding
    }

    /// Takes [`STILL_FINDING`] away once a row can be taken, or all files were found.
    pub(super) fn drop_still_finding(&mut self) {
        let over = self.selected_reference().is_some() || !self.project_files_pending();
        let said = self.prompt().and_then(|prompt| prompt.message());
        if over && self.lists_references() && said == Some(STILL_FINDING) {
            self.clear_prompt_message();
        }
    }

    /// Whether the innermost prompt lists names for a composer with a project's files.
    pub(in crate::editor) fn lists_reference_files(&self) -> bool {
        (self.listed_references()).is_some_and(|list| list.files.is_some())
    }

    /// The item and the path from the root of the row selected, if it is a file's.
    pub(in crate::editor) fn selected_reference_file(&self) -> Option<(usize, &str)> {
        let item = self.selected_reference()?;
        let path = self.reference_file(item)?;
        Some((item, path))
    }

    /// The path from the root of the list's `item`, if it is a file.
    fn reference_file(&self, item: usize) -> Option<&str> {
        let list = self.listed_references()?;
        let candidates = self.prompt()?.candidates()?;
        (list.files.is_some() && item >= list.rows.len())
            .then(|| candidates.items().get(item))?
            .map(|candidate| candidate.text())
    }

    /// The whole path of the list's `item`, if it is a file.
    pub(super) fn reference_path(&self, item: usize) -> Option<PathBuf> {
        let root = &self.listed_references()?.files.as_ref()?.root;
        Some(root.join(self.reference_file(item)?))
    }

    /// What the list's `item`, a file, puts in the draft, or `None` if it is not offered; nothing if
    /// it is no file.
    pub(super) fn put_of(&self, item: usize) -> Option<Option<FilePut>> {
        let path = self.reference_file(item)?;
        let files = self.listed_references()?.files.as_ref()?;
        let withheld = self.withholds_reference(item, &files.root.join(path));
        let before = self.before_reference();
        Some((files.put)(files, path, withheld, before))
    }

    /// Whether the file at `whole`, the list's `item`, is known to hold a secret though its name does
    /// not say so: an open buffer of it withholds its text, as one a secret was yanked into, or the
    /// preview of the selected row found that it must.
    fn withholds_reference(&self, item: usize, whole: &Path) -> bool {
        let selected = self.selected_reference() == Some(item);
        self.withholds_file(whole)
            || (selected && self.reference_file_preview() == Some(Preview::Withheld))
    }

    /// The selected file as its preview wants it.
    pub(in crate::editor) fn reference_wanted(&self) -> Option<Wanted<'_>> {
        let (item, path) = self.selected_reference_file()?;
        let root = &self.listed_references()?.files.as_ref()?.root;
        Some(Wanted {
            key: (self.walk_generation(), item),
            root,
            path: Path::new(path),
            at: PreviewAt::Line {
                line: 1,
                column: VisitColumn::Chars(0),
            },
            // The reader judges it again by where it is.
            secret: Buffer::name_may_hold_secrets(&root.join(path)),
        })
    }

    /// What the preview shows of the selected file.
    pub(in crate::editor) fn reference_file_preview(&self) -> Option<Preview> {
        self.file_row_preview(Lister::References)
    }
}

#[cfg(test)]
mod tests;
