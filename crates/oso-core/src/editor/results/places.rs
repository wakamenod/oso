//! The lists of places: a language server's, its diagnostics and a run's errors (ADR 0368), which
//! places the float's rows lead to now, a project's breakpoints (ADR 0371), and what of them the host
//! may read.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or I/O.
//!
//! - The places are those the float shows, as the person's input left them, moved by the edits of
//!   their buffers since. The server is not asked again.
//! - A row's text is cut, so the host reads each line again, whole: an open file's from its buffer.
//! - A file that may hold secrets gives no line; its places are counted.
//! - What a server or a run says of a place goes with it, and is dropped with a file left out.
//! - A list of diagnostics is made again from what the servers reported last, narrowed by what was
//!   typed in its float; a run's errors are not, as only a run tells them.
//! - A file outside the server's root is listed by its whole path. The host refuses a change to it,
//!   as it does in any list of a directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::servers::ListedHit;
use super::super::visits::column_offset;
use super::super::{DebugStops, DiagnosticRows, Editor, VisitColumn, XrefKind};
use super::{ListedMessage, ListedText};
use crate::buffer::{Buffer, BufferId};
use crate::project::MAX_ROWS;

/// What the places of a list are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacesKind {
    /// Those a language server answered with, or a run's errors.
    Xrefs(XrefKind),
    /// What the servers report of a project's files.
    Diagnostics,
    /// The breakpoints of a project's files, and what else stops a program (ADR 0371). No float shows them first.
    Breakpoints(DebugStops),
}

/// A place a float's row leads to: its file, where in it, and what is said of it.
pub(in crate::editor) type PlaceHit = (PathBuf, ListedHit, Option<ListedMessage>);

/// The places a list is made of.
pub struct ListedPlaces {
    pub kind: PlacesKind,
    pub files: Vec<PlacesOfFile>,
    /// The files of open buffers that withhold their text, which are not read under another name.
    pub withheld: Vec<WithheldFile>,
    /// How many places were left out, as their files may hold secrets.
    pub left_out: usize,
    /// There are more than a list takes, or than the float had.
    pub cut: bool,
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
    /// What is said of a line, by its number.
    pub said: Vec<(usize, ListedMessage)>,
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

impl PlacesKind {
    /// What a list of them is named for.
    pub(super) fn listed_as(self) -> &'static str {
        match self {
            Self::Xrefs(XrefKind::Definitions) => "definitions",
            Self::Xrefs(XrefKind::References) => "references",
            Self::Xrefs(XrefKind::Implementations) => "implementations",
            Self::Xrefs(XrefKind::Run) => "errors",
            Self::Diagnostics => "diagnostics",
            Self::Breakpoints(_) => "breakpoints",
        }
    }

    /// Why its list is not made again, if it is not.
    pub(super) fn not_again(self) -> Option<&'static str> {
        Some(match self {
            Self::Xrefs(XrefKind::Definitions) => "Ask the server again with M-. at the name",
            Self::Xrefs(XrefKind::References) => "Ask the server again with M-? at the name",
            Self::Xrefs(XrefKind::Implementations) => {
                "Ask the server again with M-x lsp-find-implementation at the name"
            }
            Self::Xrefs(XrefKind::Run) => "Run again for its errors",
            Self::Diagnostics | Self::Breakpoints(_) => return None,
        })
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
    /// Whether the innermost prompt lists places, which may be listed in a buffer.
    pub fn may_list_places(&self) -> bool {
        self.places_shown().is_some()
    }

    /// The root and the kind of the places the innermost prompt lists.
    pub(in crate::editor) fn places_shown(&self) -> Option<(&Path, PlacesKind)> {
        if self.lists_diagnostics() {
            return Some((self.diagnostics_root(), PlacesKind::Diagnostics));
        }
        Some((self.xrefs_root(), PlacesKind::Xrefs(self.xrefs_kind()?)))
    }

    /// The places the innermost prompt's rows lead to.
    ///
    /// # Errors
    ///
    /// Why there are none to list, to say.
    pub(in crate::editor) fn places_to_list(
        &self,
        root: &Path,
        kind: PlacesKind,
    ) -> Result<ListedPlaces, &'static str> {
        const PENDING: &str = "The places have not come yet";
        let rows = (self.prompts.last()).and_then(|prompt| prompt.candidates());
        let rows = rows
            .filter(|rows| !(rows.pending() || self.xrefs_pending() || self.diagnostics_pending()))
            .ok_or(PENDING)?;
        if rows.is_empty() {
            return Err("No place to list");
        }
        let hits = (0..rows.len()).filter_map(|row| {
            let (item, text) = (rows.item_at(row)?, rows.get(row)?.text());
            match kind {
                PlacesKind::Xrefs(_) => self.xref_hit(item, text),
                PlacesKind::Diagnostics => self.diagnostic_hit(item, text),
                PlacesKind::Breakpoints(_) => None,
            }
        });
        let cut = self.xrefs_cut() || self.diagnostics_cut();
        Ok(self.places_of(root, kind, hits, cut))
    }

    /// The places of `hits`, in a list of `kind` at `root`; `cut` if some are missing already.
    pub(in crate::editor) fn places_of(
        &self,
        root: &Path,
        kind: PlacesKind,
        hits: impl Iterator<Item = PlaceHit>,
        cut: bool,
    ) -> ListedPlaces {
        let mut places = ListedPlaces {
            kind,
            files: Vec::new(),
            withheld: self.withheld_now(),
            left_out: 0,
            cut,
        };
        let mut known: HashMap<PathBuf, usize> = HashMap::new();
        for (count, (path, hit, message)) in hits.enumerate() {
            if count == MAX_ROWS {
                places.cut = true;
                break;
            }
            let hit = match hit {
                // A run's places say no buffer, but their lines are an open one's.
                ListedHit::File { line, column, .. }
                    if kind == PlacesKind::Xrefs(XrefKind::Run) =>
                {
                    self.place_in_open(&path, line, column)
                }
                hit => hit,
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
                    said: Vec::new(),
                });
                places.files.len() - 1
            });
            let file = &mut places.files[file];
            file.said.extend(message.map(|message| (at.0, message)));
            file.at.push(at);
        }
        places
    }

    /// The place at `line`, from 1, and `column` of the file at `path`: in the buffer that holds it,
    /// if one does.
    fn place_in_open(&self, path: &Path, line: usize, column: VisitColumn) -> ListedHit {
        let open = self.buffers().find(|(_, buffer)| {
            let place = buffer
                .baseline()
                .map(|baseline| baseline.location.as_path());
            buffer.loading().is_none() && (buffer.path() == Some(path) || place == Some(path))
        });
        match open {
            Some((id, buffer)) => ListedHit::Buffer {
                id,
                offset: column_offset(buffer.text(), line.saturating_sub(1), column),
            },
            None => ListedHit::File {
                path: path.to_path_buf(),
                line,
                column,
            },
        }
    }

    /// Asks for the diagnostics reported last, for the list in `buffer`, which keeps its lines
    /// until they come.
    pub(super) fn list_diagnostics_again(&mut self, buffer: BufferId) -> Result<(), &'static str> {
        let list = self.results_list(buffer).ok_or("No such list")?;
        let (root, input) = (list.root.clone(), list.input.clone().unwrap_or_default());
        let asked = self.ask_diagnostics_again(root, buffer, input);
        let generation = asked.ok_or("A list of diagnostics is open")?;
        self.results.again = Some((buffer, generation));
        Ok(())
    }

    /// Takes in the diagnostics that [`Editor::list_diagnostics_again`] asked for, unless the list
    /// changed since. Gives `rows` back if they are for no list.
    pub(in crate::editor) fn diagnostics_came_again(
        &mut self,
        rows: DiagnosticRows,
    ) -> Option<DiagnosticRows> {
        let again = (self.results.again).filter(|(_, asked)| *asked == rows.generation());
        let Some((buffer, _)) = again else {
            return Some(rows);
        };
        self.results.again = None;
        let root = self.results_list(buffer).map(|list| list.root.clone());
        let Some(root) = root.filter(|_| !self.results_editing(buffer)) else {
            return Some(rows);
        };
        let cut = rows.cut();
        let (hits, garbage) = rows.hits(self, &root);
        let places = self.places_of(&root, PlacesKind::Diagnostics, hits.into_iter(), cut);
        self.free_on_the_worker(garbage);
        self.search_for_list(buffer, Some(places));
        None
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
