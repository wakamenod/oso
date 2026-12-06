//! The tangle's thread, `oso-tangle` (ADR 0228): it plans an Org buffer's text, looks at each
//! target it would write, and writes the targets the person let it, one job at a time, in
//! order, so that the UI thread never parses, looks at a file or writes one.
//!
//! Must not depend on: the editor or the question; a job carries all it needs, and what it
//! found goes back whole through the waker.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use oso_core::buffer::ChangedBy;
use oso_core::org::tangle::{self, Refusal, Scope, Target, TargetSet};
use oso_core::rope::Rope;

use super::super::{UserEvent, Waker};
use crate::saver::tangle::{self as writer, Outcome};

/// What the thread is asked.
pub(super) enum Job {
    /// Plan `text`, an Org buffer's, whose file is at `source`, for `scope`; `quiet` for a
    /// save's, which says nothing of a file with no target (ADR 0228, step 7).
    Plan {
        number: u64,
        text: Rope,
        source: PathBuf,
        scope: Scope,
        quiet: bool,
    },
    /// Write each target, or skip one whose flag is set, as a buffer visiting it has unsaved
    /// changes.
    Write {
        number: u64,
        name: String,
        targets: Vec<(Target, bool)>,
    },
}

/// What the thread found, for the UI thread.
pub(crate) enum Done {
    /// A plan, with nothing that refuses it.
    Planned(Box<Planned>),
    /// What a tangle that writes nothing says: why it is refused, or that it has no target.
    Said { number: u64, said: String },
    /// A save's file has no target, and nothing is said.
    Untangled { number: u64 },
    /// How each target's write ended, in the plan's order, for the Org file `name`.
    Written {
        number: u64,
        name: String,
        rows: Vec<Row>,
    },
    /// The remembered Org files were read (`remembered`).
    Read,
}

impl fmt::Debug for Done {
    /// Never what a target holds.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Planned(planned) => f
                .debug_struct("Planned")
                .field("number", &planned.number)
                .field("targets", &planned.targets.len())
                .finish_non_exhaustive(),
            Self::Said { number, .. } => write!(f, "Said {{ number: {number}, .. }}"),
            Self::Untangled { number } => write!(f, "Untangled {{ number: {number} }}"),
            Self::Written { number, rows, .. } => f
                .debug_struct("Written")
                .field("number", number)
                .field("rows", &rows.len())
                .finish(),
            Self::Read => f.write_str("Read"),
        }
    }
}

/// A tangle planned, with every target it writes looked at.
pub(crate) struct Planned {
    pub(super) number: u64,
    /// The Org file's name, as the question says it.
    pub(super) name: String,
    /// The Org file's canonical path, which the record keeps, if it could be told.
    pub(super) canonical: Option<PathBuf>,
    /// The home directory, which the paths shown begin with `~` for.
    pub(super) home: PathBuf,
    /// The set the question lists: the whole file's, or with `partial` the scope's.
    pub(super) set: TargetSet,
    /// Why the rest of the file cannot tangle, when only the scope can: then a yes is not
    /// remembered.
    pub(super) partial: Option<String>,
    /// What to write.
    pub(super) targets: Vec<Target>,
    /// Who other than the person changed the buffer since its last yes, which the host says
    /// and the question names (ADR 0228, Q11).
    pub(super) changed_by: Option<ChangedBy>,
}

/// How one target's write ended, for the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    pub(super) path: PathBuf,
    pub(super) blocks: usize,
    pub(super) mode: Option<u32>,
    /// `None`: skipped, as a buffer visiting it has unsaved changes.
    pub(super) outcome: Option<Outcome>,
}

/// Starts the thread, which sends what each job found through `waker`.
pub(super) fn start(waker: Waker) -> Option<Sender<Job>> {
    let (jobs, waiting): (Sender<Job>, Receiver<Job>) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("oso-tangle".into())
        .spawn(move || {
            for job in waiting {
                let done = match job {
                    Job::Plan {
                        number,
                        text,
                        source,
                        scope,
                        quiet,
                    } => plan(number, &text, &source, scope, quiet),
                    Job::Write {
                        number,
                        name,
                        targets,
                    } => write(number, name, targets),
                };
                if !waker.send(UserEvent::Tangle(done)) {
                    return;
                }
            }
        });
    match spawned {
        Ok(_) => Some(jobs),
        Err(e) => {
            log::warn!("the tangle's thread did not start: {e}");
            None
        }
    }
}

/// What a refusal says, as the echo area shows it after `Tangle refused: `.
pub(super) fn refusal(refused: &Refusal) -> String {
    format!("{} (line {})", refused.reason, refused.line)
}

/// `path` as the person reads it: under `home` with `~`.
pub(super) fn shown(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if !home.as_os_str().is_empty() && home != Path::new("/") => {
            format!("~/{}", rest.display())
        }
        _ => path.display().to_string(),
    }
}

/// Plans `text` for `scope`, as the whole file's when it can, and looks at each target. A file
/// with no target says so, unless `quiet`.
pub(super) fn plan(number: u64, text: &Rope, source: &Path, scope: Scope, quiet: bool) -> Done {
    let said = |said: String| Done::Said { number, said };
    let Some(home) = oso_platform::privacy::home() else {
        return said("Tangle refused: the home directory is not known, so ~ cannot be read".into());
    };
    match planned(number, text, source, &home, scope) {
        Ok(planned) if planned.targets.is_empty() && quiet => Done::Untangled { number },
        Ok(planned) if planned.targets.is_empty() => {
            said(format!("No block of {} tangles to a file", planned.name))
        }
        Ok(planned) => Done::Planned(Box::new(planned)),
        Err(why) => said(why),
    }
}

/// [`plan`] with the home directory given, as tests give their own: a file with no target
/// plans no target.
pub(super) fn planned(
    number: u64,
    text: &Rope,
    source: &Path,
    home: &Path,
    scope: Scope,
) -> Result<Planned, String> {
    // As Emacs: a block that cannot tangle elsewhere in the file does not stop a scope that
    // can, but the set approved is then only the scope's, and not remembered.
    let plan = tangle::plan(text, source, home, scope)
        .map_err(|why| format!("Tangle refused: {}", refusal(&why)))?;
    let partial = plan.rest_refused().map(refusal);
    let set = plan.target_set();
    let targets = plan.targets().to_vec();
    let name = (source.file_name()).map_or_else(
        || source.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    for target in &targets {
        let path = shown(&target.path, home);
        match writer::look(&target.path, source) {
            Ok(None) => {}
            Ok(Some(why)) => return Err(format!("Tangle refused: {path} {why}")),
            Err(e) => {
                return Err(format!(
                    "Tangle refused: {path} could not be looked at: {e}"
                ));
            }
        }
    }
    Ok(Planned {
        number,
        name,
        canonical: std::fs::canonicalize(source).ok(),
        home: home.to_path_buf(),
        set,
        partial,
        targets,
        changed_by: None,
    })
}

/// Writes each target not skipped, each whatever became of the one before.
pub(super) fn write(number: u64, name: String, targets: Vec<(Target, bool)>) -> Done {
    let rows = (targets.into_iter())
        .map(|(target, skipped)| Row {
            outcome: (!skipped)
                .then(|| writer::write(&target.path, &target.bytes, target.mode, target.mkdirp)),
            path: target.path,
            blocks: target.blocks,
            mode: target.mode,
        })
        .collect();
    Done::Written { number, name, rows }
}
