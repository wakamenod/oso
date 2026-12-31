//! Directory listings, as Emacs's dired shows them (ADR 0134): what a listing is asked for, the
//! entries read on the lister's threads, their order, and the text, highlights and row table
//! each listing builds there, so the UI thread does no O(n) work.
//!
//! Must not depend on: `app`, `dispatch`, `commands`, `lister` or winit; the lister runs
//! [`list`] on its threads and hands back what it builds.
//!
//! Nothing listed is opened or read: an entry's face and columns come from what listing it
//! said, never from its bytes. No process starts.

// `W`'s address, used only where the browser is, and tested on every Unix.
#[cfg(all(
    unix,
    any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    )
))]
pub(crate) mod browse;
mod build;
pub(crate) mod ops;
mod order;
mod read;
pub(crate) mod rows;
pub(crate) mod switches;

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::load::LoadSnapshot;
use oso_core::syntax::Highlights;

pub(crate) use read::{Offsets, list};

/// The most entries a listing keeps; past them it says it is cut (ADR 0134).
pub(crate) const MAX_ENTRIES: usize = 100_000;

/// How a listing orders its rows, as its switches ask.
pub(crate) use switches::Order as Sort;

/// What a listing shows: its order, the switches it comes from, and whether its rows show their
/// details. Each listing's own, as each dired buffer's are (ADR 0134).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) sort: Sort,
    /// The `ls` switches as `C-u s` shows them, which ask for `sort`.
    pub(crate) switches: String,
    pub(crate) details: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            sort: Sort::default(),
            switches: switches::DEFAULT.to_owned(),
            details: true,
        }
    }
}

impl Options {
    /// These options with `switches` in place, if oso honours them; else the switches it does
    /// not, each as typed.
    pub(crate) fn with_switches(&self, switches: &str) -> Result<Self, Vec<String>> {
        let sort = switches::parse(switches)?;
        Ok(Self {
            sort,
            switches: switches.split_whitespace().collect::<Vec<_>>().join(" "),
            details: self.details,
        })
    }

    /// What the modeline says of the order after `Dired`.
    pub(crate) fn note(&self) -> String {
        switches::note(&self.switches, self.sort)
    }
}

/// A listing asked of the lister.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    /// The listing buffer it is for.
    pub(crate) buffer: BufferId,
    /// Which of that buffer's requests this is: only the newest is shown.
    pub(crate) generation: u64,
    pub(crate) directory: PathBuf,
    pub(crate) options: Options,
    /// Whether its rows have room for an icon: not with `[ui] marks = "text"` (ADR 0355).
    pub(crate) icons: bool,
    /// The home directory, which the header writes as `~`.
    pub(crate) home: Option<PathBuf>,
    /// Whether to send partial listings while a large directory is read: not when the buffer
    /// shows a whole listing of it already, which a partial one would cut short.
    pub(crate) partials: bool,
    /// The names marked, which the rows show marked.
    pub(crate) marked: Arc<HashSet<OsString>>,
    /// The names flagged for deletion, none of them marked, which the rows show flagged.
    pub(crate) flagged: Arc<HashSet<OsString>>,
    /// What to do to the marks once the whole listing is read, in order, as `t` and `% m` ask:
    /// the names marked and flagged then come back with it.
    pub(crate) remarks: Vec<Remark>,
}

/// A change to a listing's marks that looks at every entry, which the lister's thread makes as
/// it lists the directory again, so that no pass over the rows runs on the UI thread.
#[derive(Clone, Debug)]
pub(crate) enum Remark {
    /// Mark every entry that is neither marked nor flagged, and unmark the marked (`t`).
    Invert,
    /// Mark the entries whose names `regex` matches, among `within` if given, or unmark them
    /// (`% m`), and say how many changed.
    Regexp {
        regex: Arc<regex::Regex>,
        within: Option<Arc<HashSet<OsString>>>,
        on: bool,
    },
}

impl PartialEq for Remark {
    /// The same regexp is the same one compiled, which a request clones.
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Invert, Self::Invert) => true,
            (
                Self::Regexp { regex, within, on },
                Self::Regexp {
                    regex: other_regex,
                    within: other_within,
                    on: other_on,
                },
            ) => Arc::ptr_eq(regex, other_regex) && within == other_within && on == other_on,
            _ => false,
        }
    }
}

impl Eq for Remark {}

/// A row of a listing: what its line names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// Its name in the directory, `.` and `..` among them.
    pub(crate) name: OsString,
    /// Whether `RET` on it lists it: a directory, or a link a look found leads to one.
    pub(crate) enters: bool,
    /// When it was last modified, by which a listing by date is ordered.
    pub(crate) modified: Option<std::time::SystemTime>,
    /// Its size in bytes, by which a listing by size is ordered.
    pub(crate) len: u64,
    /// The face of its name while it is not marked.
    pub(crate) face: Option<oso_core::syntax::Highlight>,
    /// The bytes its name takes in the text, as it is shown.
    pub(crate) name_len: usize,
    /// The bytes its link's target takes after ` -> `, if the row shows the target exactly, so
    /// that editing it means its words (ADR 0134, "Editing names").
    pub(crate) target_len: Option<usize>,
}

/// The index in `rows`, a listing's ordered by `sort`, of the row named as `row` is, found by
/// what it is ordered by in O(log n), or by its name alone if that has changed. `.` and `..`
/// come first and are found by name.
pub(crate) fn position(rows: &[Row], sort: Sort, row: &Row) -> Option<usize> {
    let dots = rows
        .iter()
        .take(2)
        .take_while(|shown| shown.name == "." || shown.name == "..")
        .count();
    if let Some(index) = rows[..dots].iter().position(|shown| shown.name == row.name) {
        return Some(index);
    }
    let rest = &rows[dots..];
    if let Ok(index) = rest.binary_search_by(|shown| order::compare(shown, row, sort))
        && rest[index].name == row.name
    {
        return Some(dots + index);
    }
    position_of_name(rows, &row.name)
}

/// The index of the row named `name`, looked for one by one: for a name whose kind or time is
/// not known, as the one a command asks point to go to.
pub(crate) fn position_of_name(rows: &[Row], name: &std::ffi::OsStr) -> Option<usize> {
    rows.iter().position(|shown| shown.name == name)
}

impl order::Keyed for oso_platform::file_meta::EntryMeta {
    fn enters(&self) -> bool {
        // A link is taken as leading to no directory: its target is not looked at.
        self.kind == oso_platform::file_meta::EntryKind::Directory
    }

    fn modified(&self) -> Option<std::time::SystemTime> {
        self.modified
    }

    fn len(&self) -> u64 {
        self.len
    }

    fn name(&self) -> &[u8] {
        self.name.as_encoded_bytes()
    }
}

/// Orders `entries` of one directory, neither `.` nor `..` among them, as a new listing of it
/// orders its rows (ADR 0134): what image-mode's `n` and `p` follow where no listing of the
/// directory is open (ADR 0231, step 4b-2).
pub(crate) fn sort_as_listed(entries: &mut [oso_platform::file_meta::EntryMeta]) {
    let sort = Options::default().sort;
    entries.sort_unstable_by(|a, b| order::compare(a, b, sort));
}

/// The marks after a request's remarks.
#[derive(Clone, Debug)]
pub(crate) struct Remarked {
    pub(crate) marked: Arc<HashSet<OsString>>,
    pub(crate) flagged: Arc<HashSet<OsString>>,
    /// What the last remark that says something says, as `% m`'s count.
    pub(crate) said: Option<String>,
}

/// A listing built on a lister's thread.
pub(crate) struct Built {
    pub(crate) text: LoadSnapshot,
    pub(crate) highlights: Highlights,
    /// What each row's line names, the first row on line [`Built::header_lines`].
    pub(crate) rows: Arc<[Row]>,
    pub(crate) header_lines: usize,
    /// The column of each row's name.
    pub(crate) name_column: usize,
    /// The column of the blanks each row's icon is drawn over, if its rows have icons.
    pub(crate) icon_column: Option<usize>,
    /// The directory's real place, and each link's target on the way, for its verdict; `None`
    /// if it could not be found.
    pub(crate) resolved: Option<Vec<PathBuf>>,
    /// Whether every entry is in; a listing still reading shows those read so far.
    pub(crate) done: bool,
    /// How many of its rows are marked.
    pub(crate) marked: usize,
    /// How many of its rows are flagged for deletion.
    pub(crate) flagged: usize,
    /// The directory's device and inode, read from the descriptor it was listed from, which an
    /// operation checks the directory it acts in against.
    pub(crate) identity: Option<(u64, u64)>,
    /// The names marked and flagged in place of the request's, and what the last remark says,
    /// when it asked for remarks.
    pub(crate) remarked: Option<Remarked>,
    /// What the directory's metadata said just before it was read, which the lister sets, so
    /// that a change the watcher sees later is one since the listing.
    pub(crate) stamp: Option<oso_core::buffer::FileStamp>,
}

impl std::fmt::Debug for Built {
    /// Counts only: a listing's names stay out of logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Built")
            .field("rows", &self.rows.len())
            .field("bytes", &self.text.text().len())
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

/// What a lister's thread answers for a listing: one or more partial ones, then the whole one,
/// or why it could not be read.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) buffer: BufferId,
    pub(crate) generation: u64,
    pub(crate) built: Result<Built, String>,
}
