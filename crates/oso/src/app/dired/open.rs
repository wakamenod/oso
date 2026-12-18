//! `E` in a listing (ADR 0319): the rows chosen are judged on `oso-open-external` and opened in
//! the system's apps, at once if their types are listed, or after a question that names the
//! others.
//!
//! Must not depend on: key presses or how a frame is drawn. The disk is read and the openers
//! started on `oso-open-external`, never here.
//!
//! - **From the row table,** at once: the marked rows, or with none the rows at the lines the
//!   command named, `.` and `..` among them; none says `No file on this line`, more than
//!   [`MOST`] are refused, and so is an `E` while another runs or asks.
//! - **On `oso-open-external`:** the directory must still be the one listed; each row is
//!   joined to it and judged where its links lead. A row of a type oso does not list makes it
//!   ask first, and nothing opens until the answer; `y` judges every row again, asks again
//!   about one the question did not name, and opens the rest. A refused row is named in what
//!   the echo area says; the rest open.
//! - What it says names a row's name, never its directory, and stays out of the log.
//! - This is the one caller of `open_external`, which the openers guard checks. An unlisted
//!   file reaches it only after the person's `y`.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_platform::process::{Child, External, judge_external};

use super::super::opener::{Waited, project_root, waited};
use super::super::{App, UserEvent};
use super::ops::said;

/// The most rows one `E` opens.
pub(super) const MOST: usize = 10;

/// How many names a question lists before it says there are more.
const NAMED: usize = 3;

/// `E`'s state: whether its thread runs, and what its question asked about.
#[derive(Default)]
pub(in crate::app) struct Opening {
    busy: bool,
    asked: Option<Asked>,
}

/// The rows a question asked about, waiting for the person's answer.
struct Asked {
    job: Job,
    judged: Vec<Judged>,
    prompt: oso_core::minibuffer::PromptId,
}

/// What `oso-open-external` is given: the rows of a listing, by name.
#[derive(Clone, Debug)]
pub(crate) struct Job {
    buffer: BufferId,
    directory: PathBuf,
    /// The directory's device and inode, as listed.
    identity: Option<(u64, u64)>,
    names: Vec<OsString>,
    /// The listing's project root, which the opener is found without on `PATH`.
    project: Option<PathBuf>,
}

/// A row as the thread judged it: what opens, or what the echo area says of it.
#[derive(Clone, Debug)]
pub(crate) struct Judged {
    name: OsString,
    judged: Result<External, String>,
}

/// What `oso-open-external` came to.
#[derive(Debug)]
pub(crate) enum Done {
    /// A row of a type oso does not list: the question asks about these.
    Ask { job: Job, judged: Vec<Judged> },
    /// What the echo area says.
    Said(String),
}

impl App {
    /// `E`: the rows of `buffer` it means, checked from the row table, go to the thread.
    pub(super) fn open_listed_rows(&mut self, buffer: BufferId, lines: &[usize]) {
        if self.dired.opening.busy || self.dired.opening.asked.is_some() {
            return self.editor.message("E is still opening files");
        }
        let Some(listing) = self.dired.by_buffer.get(&buffer) else {
            return;
        };
        let names = match chosen(listing, lines) {
            Ok(names) => names,
            Err(why) => return self.editor.message(why),
        };
        let job = Job {
            buffer,
            directory: listing.directory.clone(),
            identity: listing.identity,
            names,
            project: project_root(&self.editor, buffer),
        };
        self.start_opening(job, None);
    }

    /// The question's `y`: the rows asked about, with the rest chosen, go to the thread again.
    pub(super) fn open_confirmed(&mut self, buffer: BufferId) {
        let Some(asked) = self.dired.opening.asked.take() else {
            return;
        };
        if asked.job.buffer != buffer {
            return self.editor.message("Opened nothing: the listing changed");
        }
        self.start_opening(asked.job, Some(asked.judged));
    }

    /// The question closed with anything but `y`, unless `confirming`: nothing opens.
    pub(super) fn forget_refused_open(&mut self, confirming: bool) {
        let open = |id| self.editor.prompts().iter().any(|prompt| prompt.id() == id);
        let asked = (self.dired.opening.asked.as_ref()).is_some_and(|asked| open(asked.prompt));
        if !asked && !confirming && self.dired.opening.asked.take().is_some() {
            self.editor.message("Opened nothing");
        }
    }

    fn start_opening(&mut self, job: Job, asked: Option<Vec<Judged>>) {
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-open-external".into())
            .spawn(move || {
                let project = job.project.clone();
                let mut open = |external: &External| {
                    oso_platform::process::open_external(external, project.as_deref())
                };
                let done = run(job, asked.as_deref(), &mut open);
                let _ = waker.send(UserEvent::OpenedExternally(Box::new(done)));
            });
        match spawned {
            Ok(_) => self.dired.opening.busy = true,
            Err(error) => self.editor.message(format!(
                "Cannot open files now: cannot start a thread: {error}"
            )),
        }
    }

    /// `oso-open-external` ended: what it says, or the question it asks.
    pub(in crate::app) fn opened_externally(&mut self, done: Done) {
        self.dired.opening.busy = false;
        let (job, judged) = match done {
            Done::Said(said) => return self.editor.message_unlogged(said),
            Done::Ask { job, judged } => (job, judged),
        };
        let question = question(&judged);
        match (self.editor).ask_with(
            question,
            "dired-do-open-confirmed",
            ["open", "open nothing"],
        ) {
            Ok(prompt) => {
                self.dired.opening.asked = Some(Asked {
                    job,
                    judged,
                    prompt,
                });
                self.request_redraw();
            }
            Err(error) => self.editor.message(error.to_string()),
        }
    }
}

/// The names of the rows `E` means in `listing`: the marked ones, or with none those at
/// `lines`, `.` and `..` among them; or why it opens none.
fn chosen(listing: &super::Listing, lines: &[usize]) -> Result<Vec<OsString>, String> {
    if listing.rows_of != listing.directory {
        return Err("Still listing the directory".into());
    }
    let marked = !listing.marked.is_empty();
    let names: Vec<OsString> = if marked {
        (listing.rows.iter())
            .filter(|row| listing.marked.contains(&row.name))
            .map(|row| row.name.clone())
            .collect()
    } else {
        let mut names: Vec<OsString> = Vec::new();
        for row in lines.iter().filter_map(|line| listing.row_at(*line)) {
            if !names.contains(&row.name) {
                names.push(row.name.clone());
            }
        }
        names
    };
    match names.len() {
        0 => Err("No file on this line".into()),
        n if n > MOST => {
            let how = if marked { "marked" } else { "chosen" };
            Err(format!(
                "E opens at most {MOST} files at once; {n} are {how}"
            ))
        }
        _ => Ok(names),
    }
}

/// What `oso-open-external` does with `job`: the directory checked, each row judged, then the
/// question if a row's type is not listed and `asked` did not name it as it is now, else each
/// row opened with `open`, and what the echo area says.
pub(super) fn run(
    job: Job,
    asked: Option<&[Judged]>,
    open: &mut dyn FnMut(&External) -> io::Result<Child>,
) -> Done {
    let opened = oso_platform::file_meta::Directory::open(&job.directory)
        .and_then(|opened| opened.identity());
    match opened {
        Err(error) => return Done::Said(format!("Cannot read the directory: {error}")),
        Ok(opened) if job.identity.is_some() && opened != job.identity => {
            return Done::Said(
                "The directory changed since it was listed: g lists it again".into(),
            );
        }
        Ok(_) => {}
    }
    let judged: Vec<Judged> = (job.names.iter())
        .map(|name| Judged {
            name: name.clone(),
            judged: judge(&job.directory, name),
        })
        .collect();
    let named_before = |row: &Judged| {
        asked.is_some_and(|asked| {
            asked
                .iter()
                .any(|before| before.name == row.name && before.judged == row.judged)
        })
    };
    let ask = judged.iter().any(|row| {
        (row.judged.as_ref()).is_ok_and(|external| !external.listed()) && !named_before(row)
    });
    if ask {
        return Done::Ask { job, judged };
    }
    let mut ends: Vec<(String, Result<usize, String>)> = Vec::new();
    let mut children = Vec::new();
    for row in &judged {
        let shown = shown(row);
        let end = match &row.judged {
            Ok(external) => match open(external) {
                Ok(child) => {
                    children.push(child);
                    Ok(children.len() - 1)
                }
                Err(error) => Err(format!("Cannot open {shown}: {error}")),
            },
            Err(why) => Err(why.clone()),
        };
        ends.push((shown, end));
    }
    let waits = waited(children);
    let ends: Vec<(String, Result<Waited, String>)> = (ends.into_iter())
        .map(|(shown, end)| {
            let end = end.map(|at| waits.get(at).cloned().unwrap_or(Waited::Opening));
            (shown, end)
        })
        .collect();
    Done::Said(said_of(&ends))
}

/// The judgement of `name` in `directory`, or what the echo area says of it.
fn judge(directory: &Path, name: &OsString) -> Result<External, String> {
    judge_external(&directory.join(name)).map_err(|error| match error.kind() {
        io::ErrorKind::InvalidInput => format!("E {error}: {}", said(name)),
        _ => format!("Cannot open {}: {error}", said(name)),
    })
}

/// A row as what the echo area says names it: its name, or for `.` and `..` the directory's.
fn shown(row: &Judged) -> String {
    match &row.judged {
        Ok(external) if row.name == "." || row.name == ".." => {
            said(std::ffi::OsStr::new(external.name()))
        }
        _ => said(&row.name),
    }
}

/// What the echo area says of rows that each opened, still open, or failed and why.
fn said_of(ends: &[(String, Result<Waited, String>)]) -> String {
    let failure = ends.iter().find_map(|(shown, end)| match end {
        Err(why) => Some(why.clone()),
        Ok(Waited::Failed(_) | Waited::Lost(_)) => end.as_ref().ok().map(|end| end.said(shown)),
        Ok(_) => None,
    });
    let good = ends
        .iter()
        .filter(|(_, end)| matches!(end, Ok(Waited::Opened | Waited::Opening)))
        .count();
    let opening = (ends.iter()).any(|(_, end)| matches!(end, Ok(Waited::Opening)));
    match (failure, ends) {
        (None, [(shown, Ok(end))]) => end.said(shown),
        (None, _) => {
            let verb = if opening { "Opening" } else { "Opened" };
            format!("{verb} {} files", ends.len())
        }
        (Some(failure), [_]) => failure,
        (Some(failure), _) => format!("Opened {good} of {}; {failure}", ends.len()),
    }
}

/// The question about the rows of `judged` whose types oso does not list.
fn question(judged: &[Judged]) -> String {
    let unlisted: Vec<&Judged> = (judged.iter())
        .filter(|row| (row.judged.as_ref()).is_ok_and(|external| !external.listed()))
        .collect();
    if let [row] = unlisted.as_slice() {
        let ending = (row.judged.as_ref().ok())
            .and_then(|external| Path::new(external.name()).extension())
            .map(|ending| format!(".{}", said(ending)));
        let kind = ending.unwrap_or_else(|| "a file with no extension".to_owned());
        return format!(
            "Open {} in the system's app? oso does not know {kind} as a document, picture, sound \
             or video, and its app may run code from it.",
            shown(row)
        );
    }
    let mut names: Vec<String> = unlisted.iter().take(NAMED).map(|row| shown(row)).collect();
    if unlisted.len() > NAMED {
        names.push("…".into());
    }
    format!(
        "Open {} files of types oso does not know ({})? Their apps may run code from them.",
        unlisted.len(),
        names.join(", ")
    )
}

#[cfg(test)]
mod tests;
