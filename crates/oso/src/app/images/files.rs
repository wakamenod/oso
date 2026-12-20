//! image-mode's `n` and `p` (ADR 0231, step 4b-2): the picture some steps after or before the
//! selected window's in its directory, visited in place of its buffer, as Emacs's
//! `image-next-file` does with `find-alternate-file`.
//!
//! Must not depend on: anything that blocks the UI thread. The directory is read, and the next
//! picture chosen, on a thread of its own, oso-image-files, which hands back its path.
//!
//! - The order is an open dired listing's of the directory, as it shows its rows, as Emacs walks
//!   a dired buffer's lines; with none open, the order a new listing would show. No listing is
//!   opened, and no listing's point moves.
//! - In the picture viewer they walk the group it was opened on, which the viewer knows (ADR
//!   0325).
//! - The pictures are the entries whose name gives image-mode, besides the buffer's own file,
//!   and no directory. The walk stops at either end: it does not go round.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{ImageChange, ImageRequest, PdfChange};
use oso_core::window::WindowId;
use oso_platform::file_meta::{Directory, EntryKind, EntryMeta};

use super::super::{App, UserEvent};
use crate::dired::{self, Row};

/// The picture the thread found, or why there is none, for the window and buffer that asked.
#[derive(Debug)]
pub(crate) struct Found {
    window: WindowId,
    buffer: BufferId,
    next: Result<PathBuf, String>,
}

impl App {
    /// image-mode's requests since the last event, with the visits `n` and `p` asked for
    /// started here, and pdf-view-mode's made on its views (step 5b-2), and its `C-c C-o` (ADR
    /// 0249): the rest change a window's view of a picture.
    pub(in crate::app) fn take_view_requests(&mut self) -> Vec<ImageRequest> {
        let mut rest = Vec::new();
        for request in self.editor.take_image_requests() {
            match request.change {
                // In the picture viewer, the conversation's next picture (ADR 0325).
                ImageChange::Visit(steps) if self.viewer_shows(request.buffer) => {
                    self.turn_viewer(steps);
                }
                ImageChange::Visit(steps) => {
                    self.find_picture(request.window, request.buffer, steps);
                }
                ImageChange::InWindow => self.open_viewed(request.buffer),
                ImageChange::Pdf(PdfChange::OpenExternally) => {
                    self.open_pdf_externally(request.buffer);
                }
                ImageChange::Pdf(change) => self.change_pdf(request.window, request.buffer, change),
                _ => rest.push(request),
            }
        }
        rest
    }

    /// Starts looking for the picture `steps` after `buffer`'s own in its directory.
    fn find_picture(&mut self, window: WindowId, buffer: BufferId, steps: i64) {
        let Some(path) = self.editor.buffer(buffer).and_then(|buffer| buffer.path()) else {
            self.editor
                .message("The current image is not associated with a file");
            return;
        };
        let path = path.to_path_buf();
        let rows = path
            .parent()
            .and_then(|directory| self.dired.rows_of(directory));
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-image-files".into())
            .spawn(move || {
                let next = next_picture(&path, steps, rows.as_deref());
                let found = Found {
                    window,
                    buffer,
                    next,
                };
                let _ = waker.send(UserEvent::PictureFound(Box::new(found)));
            });
        if spawned.is_err() {
            self.editor.message("Cannot look for the next picture now");
        }
    }

    /// The thread found the next picture: it is visited in the window, and the buffer that
    /// asked killed, if that window is still selected and shows it.
    pub(in crate::app) fn picture_found(&mut self, found: Found) {
        let selected = self.editor.window();
        if selected.id() != found.window || selected.buffer() != found.buffer {
            return;
        }
        match found.next {
            Err(why) => self.editor.message(why),
            Ok(path) => {
                self.editor.request_visit(path, oso_core::load::UNASKED);
                self.serve_files();
                if self.editor.window().buffer() != found.buffer {
                    self.editor.kill_buffer(found.buffer);
                }
            }
        }
        self.request_redraw();
    }
}

/// Off the UI thread: the picture `steps` after `path` in its directory, before it if
/// negative, in `rows`' order if they hold `path`'s name, else in a new listing's.
fn next_picture(path: &Path, steps: i64, rows: Option<&[Row]>) -> Result<PathBuf, String> {
    let (Some(directory), Some(own)) = (path.parent(), path.file_name()) else {
        return Err("The current image is not associated with a file".into());
    };
    let listed = rows.and_then(|rows| {
        let names = rows
            .iter()
            .filter(|row| !row.enters)
            .map(|row| row.name.as_os_str());
        pick(names, own, steps)
    });
    let picked = match listed {
        Some(picked) => picked,
        None => {
            let entries = read(directory)?;
            let names = entries.iter().map(|entry| entry.name.as_os_str());
            pick(names, own, steps).unwrap_or(None)
        }
    };
    picked.map(|name| directory.join(name)).ok_or_else(|| {
        let which = if steps > 0 { "next" } else { "prev" };
        format!("No {which} file in this directory")
    })
}

/// Among `names`, in order, the picture `steps` after `own`: `None` if `own` is not among them,
/// `Some(None)` if there is no picture that far.
fn pick<'a>(
    names: impl Iterator<Item = &'a OsStr>,
    own: &OsStr,
    steps: i64,
) -> Option<Option<OsString>> {
    let pictures: Vec<&OsStr> = names
        .filter(|name| *name == own || is_picture(name))
        .collect();
    let at = pictures.iter().position(|name| *name == own)?;
    let to = i64::try_from(at).ok().and_then(|at| at.checked_add(steps));
    let to = to.and_then(|to| usize::try_from(to).ok());
    Some(
        to.and_then(|to| pictures.get(to))
            .map(|name| name.to_os_string()),
    )
}

/// Whether a file named `name` opens in image-mode by its name.
fn is_picture(name: &OsStr) -> bool {
    matches!(Mode::for_path(Path::new(name)), Mode::Image(_))
}

/// `directory`'s files and links, at most a listing's worth, as a new listing orders them.
fn read(directory: &Path) -> Result<Vec<EntryMeta>, String> {
    let cannot = |error: std::io::Error| format!("Cannot read {}: {error}", directory.display());
    let opened = Directory::open(directory).map_err(cannot)?;
    let mut entries = Vec::new();
    opened
        .list_with_metadata(&mut |entry| {
            if let Ok(entry) = entry
                && matches!(entry.kind, EntryKind::File | EntryKind::Link)
            {
                entries.push(entry);
            }
            entries.len() < dired::MAX_ENTRIES
        })
        .map_err(cannot)?;
    dired::sort_as_listed(&mut entries);
    Ok(entries)
}

#[cfg(test)]
mod tests;
