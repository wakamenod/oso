//! The list of one open file's lines (ADR 0368, "The lines of one file"): which buffers may have
//! one, and the text its search reads.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O.
//!
//! - Only a buffer that visits a file has one, and not one that may hold secrets or still loads.
//! - Its search reads the buffer's text, never the file. A change goes to that buffer; once it was
//!   killed, to the file at its path if that leads to the same place.

use std::path::PathBuf;
use std::sync::Arc;

use super::super::Editor;
use super::{List, ResultSource};
use crate::buffer::{Buffer, BufferId};
use crate::rope::Rope;

/// The open file a list of its lines is of: its buffer, and its real place, links followed, or its
/// path if that is not known.
#[derive(Clone, PartialEq, Eq)]
pub struct ListedFile {
    pub buffer: BufferId,
    pub place: PathBuf,
}

impl std::fmt::Debug for ListedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListedFile")
            .field("buffer", &self.buffer)
            .finish_non_exhaustive()
    }
}

/// The text the search of a file's lines reads: its file's name, and what it was read from.
#[derive(Clone)]
pub struct ListedText {
    pub name: Arc<str>,
    pub text: Rope,
    pub source: ResultSource,
}

impl ListedText {
    pub(super) fn of(name: &str, id: BufferId, buffer: &Buffer) -> Self {
        // A buffer as its file is on disk is told by the file, so that it is known again once it
        // was closed and opened.
        let file = buffer.baseline().and_then(|baseline| baseline.file);
        let source = (file.filter(|_| !buffer.is_modified())).map_or(
            ResultSource::Buffer(id, buffer.revision()),
            ResultSource::File,
        );
        Self {
            name: name.into(),
            text: buffer.text().clone(),
            source,
        }
    }
}

impl Editor {
    /// The directory and the name of the file whose lines the buffer `id` shows, for a list of
    /// them.
    ///
    /// # Errors
    ///
    /// Why it has none, to say.
    pub(in crate::editor) fn file_to_list(
        &self,
        id: BufferId,
    ) -> Result<(PathBuf, String, ListedFile), &'static str> {
        const NO_FILE: &str = "Only a file's lines can be listed";
        let buffer = self.buffer(id).ok_or(NO_FILE)?;
        let path = buffer
            .path()
            .filter(|_| !buffer.is_internal())
            .ok_or(NO_FILE)?;
        let (Some(root), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(NO_FILE);
        };
        let name = name.to_str().ok_or("The file's name is not UTF-8")?;
        if buffer.loading().is_some() {
            return Err("The file is still loading");
        }
        if buffer.verdict().is_withheld() {
            return Err("The file may hold secrets, so its lines are not listed");
        }
        let place = buffer
            .baseline()
            .map_or(path, |baseline| baseline.location.as_path());
        let file = ListedFile {
            buffer: id,
            place: place.to_path_buf(),
        };
        Ok((root.to_path_buf(), name.to_owned(), file))
    }

    /// For `list`, one of a file's lines, the file as it is open now: its buffer, or once that was
    /// killed, another that visits its path.
    pub(super) fn listed_file_now(
        &self,
        list: &List,
    ) -> Result<Option<(PathBuf, String, ListedFile)>, &'static str> {
        let Some(file) = &list.file else {
            return Ok(None);
        };
        let path = list.root.join(&list.name);
        let id = if self.buffer(file.buffer).is_some() {
            file.buffer
        } else {
            (self.buffers())
                .find(|(_, buffer)| buffer.path() == Some(&path))
                .map(|(id, _)| id)
                .ok_or("The file's buffer was closed: visit the file first")?
        };
        self.file_to_list(id).map(Some)
    }
}

#[cfg(test)]
mod tests;
