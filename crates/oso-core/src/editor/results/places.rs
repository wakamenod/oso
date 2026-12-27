//! The list of a language server's places (ADR 0368, "References"): which places the float's rows
//! lead to now, and what of them the host may read.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O.
//!
//! - The places are those the float shows, as the person's input left them, moved by the edits of
//!   their buffers since. The server is not asked again.
//! - A row's text is cut, so the host reads each line again, whole: an open file's from its buffer.
//! - A file that may hold secrets gives no line; its places are counted.
//! - A file outside the server's root is listed by its whole path. The host refuses a change to it,
//!   as it does in any list of a directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::servers::ListedHit;
use super::super::{Editor, VisitColumn, XrefKind};
use super::ListedText;
use crate::buffer::Buffer;

/// The places a list is made of.
pub struct ListedPlaces {
    pub kind: XrefKind,
    pub files: Vec<PlacesOfFile>,
    /// The files of open buffers that withhold their text, which are not read under another name.
    pub withheld: Vec<WithheldFile>,
    /// How many places were left out, as their files may hold secrets.
    pub left_out: usize,
}

/// The places in one file.
pub struct PlacesOfFile {
    pub path: PathBuf,
    /// The path the list shows: from the root, or whole outside it.
    pub name: Arc<str>,
    /// The text of the buffer that holds it, if one does.
    pub open: Option<ListedText>,
    /// The line, from 1, and the column of each.
    pub at: Vec<(usize, VisitColumn)>,
}

/// A file whose buffer withholds its text: a path to it, and its device and inode.
pub struct WithheldFile {
    pub path: PathBuf,
    pub identity: Option<(u64, u64)>,
}

impl std::fmt::Debug for ListedPlaces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListedPlaces")
            .field("kind", &self.kind)
            .field("files", &self.files.len())
            .finish_non_exhaustive()
    }
}

impl XrefKind {
    /// What a list of them is named for.
    pub(super) fn listed_as(self) -> &'static str {
        match self {
            Self::Definitions => "definitions",
            Self::References => "references",
            Self::Implementations => "implementations",
            Self::Run => "errors",
        }
    }

    /// Why its list is not searched for again.
    pub(super) fn not_again(self) -> &'static str {
        match self {
            Self::Definitions => "Ask the server again with M-. at the name",
            Self::References => "Ask the server again with M-? at the name",
            Self::Implementations => {
                "Ask the server again with M-x lsp-find-implementation at the name"
            }
            Self::Run => "Run again for its errors",
        }
    }
}

/// `path` as a list of `root` names it. A path under it is spelled with `/` on every system.
fn name_of(path: &Path, root: &Path) -> Arc<str> {
    let under = (path.strip_prefix(root).ok()).filter(|under| under.file_name().is_some());
    let name = under.unwrap_or(path).to_string_lossy();
    #[cfg(windows)]
    let name = if under.is_some() {
        name.replace('\\', "/").into()
    } else {
        name
    };
    Arc::from(&*name)
}

impl Editor {
    /// Whether the innermost prompt lists a server's places, which may be listed in a buffer.
    pub fn lists_server_places(&self) -> bool {
        self.places_shown().is_some()
    }

    /// The root and the kind of the places the innermost prompt lists.
    pub(in crate::editor) fn places_shown(&self) -> Option<(&Path, XrefKind)> {
        let kind = self.xrefs_kind().filter(|kind| *kind != XrefKind::Run)?;
        Some((self.xrefs_root(), kind))
    }

    /// The places the innermost prompt's rows lead to.
    ///
    /// # Errors
    ///
    /// Why there are none to list, to say.
    pub(in crate::editor) fn places_to_list(
        &self,
        root: &Path,
        kind: XrefKind,
    ) -> Result<ListedPlaces, &'static str> {
        const PENDING: &str = "The places have not come yet";
        let rows = (self.prompts.last()).and_then(|prompt| prompt.candidates());
        let rows = rows
            .filter(|rows| !rows.pending() && !self.xrefs_pending())
            .ok_or(PENDING)?;
        if rows.is_empty() {
            return Err("No place to list");
        }
        let mut places = ListedPlaces {
            kind,
            files: Vec::new(),
            withheld: self.withheld_now(),
            left_out: 0,
        };
        let mut known: HashMap<PathBuf, usize> = HashMap::new();
        for item in (0..rows.len()).filter_map(|row| rows.item_at(row)) {
            let Some((path, hit)) = self.xref_hit(item) else {
                continue;
            };
            let (open, at) = match hit {
                ListedHit::Buffer { id, offset } => {
                    let Some(buffer) = self.buffer(id) else {
                        continue;
                    };
                    if buffer.is_secret() || buffer.verdict().is_withheld() {
                        places.left_out += 1;
                        continue;
                    }
                    let row = buffer.text().offset_to_point(offset).row;
                    let column = offset - buffer.text().line_start(row);
                    (Some((id, buffer)), (row + 1, VisitColumn::Utf8(column)))
                }
                ListedHit::File { line, column, .. } => (None, (line, column)),
            };
            if Buffer::name_may_hold_secrets(&path) {
                places.left_out += 1;
                continue;
            }
            let file = *known.entry(path).or_insert_with_key(|path| {
                let name = name_of(path, root);
                places.files.push(PlacesOfFile {
                    path: path.clone(),
                    open: open.map(|(id, buffer)| ListedText::of(&name, id, buffer)),
                    name,
                    at: Vec::new(),
                });
                places.files.len() - 1
            });
            places.files[file].at.push(at);
        }
        Ok(places)
    }

    /// The files whose buffers withhold their text now, by their paths and where those lead.
    fn withheld_now(&self) -> Vec<WithheldFile> {
        let mut withheld = Vec::new();
        for (_, buffer) in self.buffers() {
            if !buffer.is_secret() && !buffer.verdict().is_withheld() {
                continue;
            }
            let baseline = buffer.baseline();
            let identity = baseline.and_then(|baseline| baseline.file?.identity);
            let place = baseline.map(|baseline| baseline.location.as_path());
            withheld.extend([buffer.path(), place].into_iter().flatten().map(|path| {
                WithheldFile {
                    path: path.to_path_buf(),
                    identity,
                }
            }));
        }
        withheld
    }
}

#[cfg(test)]
mod tests;
