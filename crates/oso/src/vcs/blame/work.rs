//! An annotation's thread, `oso-vcs-blame` (ADR 0209): it runs `git blame` on a file, reads
//! its lines and lays out the annotation's text.
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; the caller hands requests in,
//! takes reports out, and supplies the wake-up.
//!
//! - It starts only from a [`TrustedRoot`], looks at the root before each read, and finds git
//!   as a graph's thread does: the repository's top must be the root, git runs with the empty
//!   hooks directory and a read's variables, and textconv filters, which run a program the
//!   repository names, are off.
//! - A read is bounded: at most [`MAX_INPUT`] bytes given, [`MAX_OUTPUT`] read and
//!   [`MAX_LINES`] lines kept, and git is killed past [`LIMIT`].
//! - A buffer's text goes to git as it would be saved, its byte order mark first, and is
//!   turned into bytes here, not on the UI thread.
//! - What was read is kept, so that showing or hiding the columns lays it out again without
//!   git.
//! - Only the latest request is answered: one asked while another is under way replaces it.
//! - The file as a commit holds it (`f`, step 3) is read with `git cat-file blob ID:NAME`, at
//!   most [`crate::review::MAX_BLOB`] bytes, and built as a file's text is loaded, here; a
//!   binary one is not shown.
//! - A step to another revision (`n`, `p`, step 2) reads the file's history from `HEAD`,
//!   following its renames, finds the revision shown in it, and annotates the one it names; a
//!   step past either end says so and keeps the text shown.
//! - A read that panics leaves the thread with nothing kept, and says so.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

use oso_core::display_map::TabWidth;
use oso_core::load::{Builder, Reloaded};
use oso_core::rope::Rope;

use super::write::{Laid, lay};
use super::{
    Blame, MAX_HISTORY, MAX_HISTORY_BYTES, MAX_INPUT, MAX_LINES, MAX_OUTPUT, Source, args,
    blob_args, history_args, parse, parse_history,
};
use crate::dired::Offsets;
use crate::git::{Git, TrustedRoot};
use crate::review::MAX_BLOB;
use crate::review::is_binary;
use crate::vcs::graph::date;
use crate::vcs::read::{find, hooks_dir, set};

/// How long git may annotate a file: longer than a status's reads, as a long history takes
/// time.
pub(crate) const LIMIT: Duration = Duration::from_secs(60);

/// What an annotation reads.
pub(crate) enum Input {
    /// A buffer's text, with a byte order mark before it if `bom`.
    Text { text: Rope, bom: bool },
    /// The file in the revision named.
    Revision(String),
    /// The revision of the file `by` steps after the one shown, `from` (`None` for a buffer's
    /// text), which was read as the file git names `shown`: older for a negative `by`. The
    /// request's path is the file's name at `HEAD`, whose history is stepped through.
    Step {
        from: Option<String>,
        shown: Vec<u8>,
        by: isize,
    },
}

/// What the thread is asked.
pub(crate) enum BlameRequest {
    /// Annotate the file git names `path`, from `input`, its columns shown if `columns`.
    Read {
        generation: u64,
        path: Vec<u8>,
        input: Input,
        columns: bool,
    },
    /// Lay out what was read last again, its columns shown if `columns`.
    Lay { generation: u64, columns: bool },
    /// Read the file git names `name` as the commit `id` holds it, to show at its line `line`
    /// (step 3).
    Show {
        generation: u64,
        id: String,
        name: Vec<u8>,
        line: u32,
    },
}

/// What the thread found.
pub(crate) enum BlameReport {
    /// The annotation's text, for the request `generation`, of the commit annotated (`None`
    /// for a buffer's text) and the file's name there, and whether git wrote more lines than
    /// were kept.
    Laid {
        generation: u64,
        /// Boxed, as it holds a display model, so that the other reports stay small.
        laid: Box<Laid>,
        commit: Option<String>,
        name: Vec<u8>,
        cut: bool,
    },
    /// Why nothing could be read.
    Failed { generation: u64, why: String },
    /// Why a step went nowhere: the text shown stays.
    Said { generation: u64, said: String },
    /// The file git names `name` as the commit `id` holds it, built as a buffer's text, to show
    /// at its line `line` (step 3).
    File {
        generation: u64,
        id: String,
        name: Vec<u8>,
        line: u32,
        text: Box<Reloaded>,
    },
}

impl std::fmt::Debug for BlameReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Laid { generation, .. } => write!(f, "Laid({generation})"),
            Self::Failed { generation, .. } => write!(f, "Failed({generation})"),
            Self::Said { generation, .. } => write!(f, "Said({generation})"),
            Self::File { generation, .. } => write!(f, "File({generation})"),
        }
    }
}

/// An annotation's thread. Dropping it ends the thread once its read is done.
pub(crate) struct BlameWorker {
    requests: Sender<BlameRequest>,
}

impl BlameWorker {
    /// Starts the thread for the project at `root`, with the empty hooks directory under
    /// `state`, handing each report to `send`, which says `false` once the event loop has gone.
    pub(crate) fn start(
        root: TrustedRoot,
        state: Option<PathBuf>,
        send: impl FnMut(BlameReport) -> bool + Send + 'static,
    ) -> std::io::Result<BlameWorker> {
        let (requests, queue) = mpsc::channel();
        thread::Builder::new()
            .name("oso-vcs-blame".into())
            .spawn(move || serve(&queue, send, &root, state))?;
        Ok(BlameWorker { requests })
    }

    /// Asks the thread for `request`; `false` if it has ended.
    pub(crate) fn ask(&self, request: BlameRequest) -> bool {
        self.requests.send(request).is_ok()
    }
}

/// What the thread keeps between requests.
#[derive(Default)]
struct State {
    git: Option<Git>,
    /// What was read last, and the file git names.
    read: Option<(Blame, Vec<u8>, Option<String>)>,
    /// The local zone's offsets, asked once an hour of time.
    offsets: Offsets,
}

fn serve(
    queue: &Receiver<BlameRequest>,
    mut send: impl FnMut(BlameReport) -> bool,
    root: &TrustedRoot,
    state_dir: Option<PathBuf>,
) {
    let mut state = State::default();
    while let Ok(first) = queue.recv() {
        // The last request asked meanwhile is answered; a read under it is still made, as a
        // lay out needs one.
        let mut request = first;
        let mut read = None;
        while let Ok(newer) = queue.try_recv() {
            let older = std::mem::replace(&mut request, newer);
            if matches!(older, BlameRequest::Read { .. }) {
                read = Some(older);
            }
        }
        if matches!(request, BlameRequest::Read { .. }) {
            read = None;
        }
        let generation = match &request {
            BlameRequest::Read { generation, .. }
            | BlameRequest::Lay { generation, .. }
            | BlameRequest::Show { generation, .. } => *generation,
        };
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(read) = read {
                // Only for what it keeps: the lay out after it answers.
                let _ = answer(&mut state, root, state_dir.as_deref(), read);
            }
            answer(&mut state, root, state_dir.as_deref(), request)
        }));
        let report = done.unwrap_or_else(|_| {
            log::warn!("an annotation's read panicked");
            state = State::default();
            BlameReport::Failed {
                generation,
                why: "the annotation's thread failed: g reads it again".into(),
            }
        });
        if !send(report) {
            return;
        }
    }
}

/// Carries out `request`.
fn answer(
    state: &mut State,
    root: &TrustedRoot,
    state_dir: Option<&std::path::Path>,
    request: BlameRequest,
) -> BlameReport {
    let (generation, columns) = match request {
        BlameRequest::Read {
            generation,
            path,
            input,
            columns,
        } => {
            let (path, input) = match input {
                Input::Step { from, shown, by } => {
                    match step(state, root, state_dir, &path, from.as_deref(), &shown, by) {
                        Ok(Ok((id, name))) => (name, Input::Revision(id)),
                        Ok(Err(said)) => return BlameReport::Said { generation, said },
                        Err(why) => return BlameReport::Failed { generation, why },
                    }
                }
                input => (path, input),
            };
            if let Err(why) = annotate(state, root, state_dir, path, input) {
                return BlameReport::Failed { generation, why };
            }
            (generation, columns)
        }
        BlameRequest::Lay {
            generation,
            columns,
        } => (generation, columns),
        BlameRequest::Show {
            generation,
            id,
            name,
            line,
        } => return show(state, root, state_dir, generation, (id, name, line)),
    };
    let State { read, offsets, .. } = state;
    let Some((blame, path, commit)) = read.as_ref() else {
        return BlameReport::Failed {
            generation,
            why: "nothing was read: g reads it again".into(),
        };
    };
    let mut date = |time: i64| {
        // A crafted time past what the system's clock holds takes no offset.
        let at =
            SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(time.max(0).unsigned_abs()));
        date(time, at.map_or(0, |at| offsets.at(at)))
    };
    BlameReport::Laid {
        generation,
        laid: Box::new(lay(blame, path, columns, &mut date)),
        commit: commit.clone(),
        name: path.clone(),
        cut: blame.cut,
    }
}

/// The file git names `name` as the commit `id` holds it, to show at `line`; or why not.
fn show(
    state: &mut State,
    root: &TrustedRoot,
    state_dir: Option<&std::path::Path>,
    generation: u64,
    (id, name, line): (String, Vec<u8>, u32),
) -> BlameReport {
    let git = match git(state, root, state_dir) {
        Ok(git) => git,
        Err(why) => return BlameReport::Failed { generation, why },
    };
    let words = blob_args(&id, &name);
    let words: Result<Vec<&OsStr>, _> = (words.iter())
        .map(|word| crate::git::os_path(word))
        .collect();
    let limit = usize::try_from(MAX_BLOB).unwrap_or(usize::MAX);
    let out = match words.map(|words| git.output(&words, &set(), limit)) {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => {
            return BlameReport::Failed {
                generation,
                why: e.to_string(),
            };
        }
        Err(e) => {
            return BlameReport::Failed {
                generation,
                why: e.to_string(),
            };
        }
    };
    if out.cut {
        let said = format!("The file is larger than {} MiB there", MAX_BLOB >> 20);
        return BlameReport::Said { generation, said };
    }
    if !out.status.success() {
        let said = out.stderr.lines().find(|line| !line.trim().is_empty());
        let why = said.unwrap_or("git cat-file failed").to_owned();
        return BlameReport::Failed { generation, why };
    }
    if is_binary(&out.stdout) {
        let said = "The file is binary there: it is not shown".to_owned();
        return BlameReport::Said { generation, said };
    }
    let mut builder = Builder::new(Some(out.stdout.len() as u64), TabWidth::default());
    builder.push(&out.stdout);
    builder.finish();
    let text = Box::new(builder.snapshot().compared_with(&Rope::new()));
    BlameReport::File {
        generation,
        id,
        name,
        line,
        text,
    }
}

/// git for the root, found the first time.
fn git<'a>(
    state: &'a mut State,
    root: &TrustedRoot,
    state_dir: Option<&std::path::Path>,
) -> Result<&'a Git, String> {
    root.check()?;
    if state.git.is_none() {
        let hooks = hooks_dir(state_dir)?;
        state.git = Some(find(root.path(), &hooks)?.with_limit(LIMIT));
    }
    state.git.as_ref().ok_or_else(|| "no git".to_owned())
}

/// The revision `by` steps from `from` in the history of the file git names `head` at `HEAD`,
/// and the file's name there; or what to say when there is none. `from` was read as `shown`.
fn step(
    state: &mut State,
    root: &TrustedRoot,
    state_dir: Option<&std::path::Path>,
    head: &[u8],
    from: Option<&str>,
    shown: &[u8],
    by: isize,
) -> Result<Result<(String, Vec<u8>), String>, String> {
    let git = git(state, root, state_dir)?;
    let words = history_args(head);
    let words: Vec<&OsStr> = (words.iter())
        .map(|word| crate::git::os_path(word))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let out = git
        .output(&words, &set(), MAX_HISTORY_BYTES)
        .map_err(|e| e.to_string())?;
    if !out.cut && !out.status.success() {
        let said = out.stderr.lines().find(|line| !line.trim().is_empty());
        return Err(said.unwrap_or("git log failed").to_owned());
    }
    let whole = if out.cut {
        (out.stdout.iter())
            .rposition(|&byte| byte == 0)
            .map_or(0, |at| at + 1)
    } else {
        out.stdout.len()
    };
    let history = parse_history(&out.stdout[..whole], head, MAX_HISTORY);
    // Where the revision shown is: before the newest commit for a buffer's text, else its
    // commit's place, or that of the newest commit that changed the file before it.
    let at: isize = match from {
        None => -1,
        Some(id) => match history.iter().position(|(listed, _)| listed == id) {
            Some(at) => isize::try_from(at).unwrap_or(isize::MAX),
            None => {
                let Some(before) = changed_by(git, id, shown)? else {
                    return Ok(Err("The file's history does not reach this revision".into()));
                };
                match history.iter().position(|(listed, _)| *listed == before) {
                    Some(at) => isize::try_from(at).unwrap_or(isize::MAX),
                    None => {
                        return Ok(Err("The file's history does not reach this revision".into()));
                    }
                }
            }
        },
    };
    let to = at.saturating_sub(by);
    if to < 0 {
        return Ok(Err(match from {
            None => "No revision is newer than the buffer's text".into(),
            Some(_) => "No later revision changed the file: w annotates the buffer's text".into(),
        }));
    }
    match usize::try_from(to).ok().and_then(|to| history.get(to)) {
        Some(found) => Ok(Ok(found.clone())),
        None => Ok(Err("No earlier revision changed the file".into())),
    }
}

/// The newest commit at or before `id` that changed the file git names `name` there.
fn changed_by(git: &Git, id: &str, name: &[u8]) -> Result<Option<String>, String> {
    let name = crate::git::os_path(name).map_err(|e| e.to_string())?;
    let words = [
        OsStr::new("rev-list"),
        OsStr::new("--max-count=1"),
        OsStr::new(id),
        OsStr::new("--"),
        name,
    ];
    let out = (git.output(&words, &set(), crate::git::MAX_SHORT)).map_err(|e| e.to_string())?;
    let line = crate::git::trim_line(&out.stdout);
    Ok((out.status.success() && !line.is_empty())
        .then(|| String::from_utf8_lossy(line).into_owned()))
}

/// Runs git on the file git names `path`, from `input`, and keeps what it read in `state`.
fn annotate(
    state: &mut State,
    root: &TrustedRoot,
    state_dir: Option<&std::path::Path>,
    path: Vec<u8>,
    input: Input,
) -> Result<(), String> {
    state.read = None;
    let git = git(state, root, state_dir)?;
    let (source, given) = match input {
        Input::Text { text, bom } => (Source::Text, Some(bytes(&text, bom)?)),
        Input::Revision(revision) => {
            let id = (git.resolve(&revision, "commit"))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("no commit is named {revision}"))?;
            (Source::Commit(id.as_str().to_owned()), None)
        }
        // `answer` turns a step into the revision it names first.
        Input::Step { .. } => return Err("a step to no revision".into()),
    };
    let words = args(&path, &source);
    let words: Vec<&OsStr> = (words.iter())
        .map(|word| crate::git::os_path(word))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let out = git
        .output_with(&words, &set(), given, move |stdout| {
            crate::git::read_at_most(stdout, MAX_OUTPUT)
        })
        .map_err(|e| e.to_string())?;
    if out.cut {
        return Err("git wrote more than an annotation reads".into());
    }
    if !out.status.success() {
        let said = out.stderr.lines().find(|line| !line.trim().is_empty());
        return Err(said.unwrap_or("git blame failed").to_owned());
    }
    let blame = parse(&out.stdout, MAX_LINES);
    let commit = match source {
        Source::Text => None,
        Source::Commit(id) => Some(id),
    };
    state.read = Some((blame, path, commit));
    Ok(())
}

/// `text` as a save writes it, its byte order mark first if `bom`; refused past [`MAX_INPUT`].
fn bytes(text: &Rope, bom: bool) -> Result<Vec<u8>, String> {
    if text.len() > MAX_INPUT {
        return Err("the buffer is too long to annotate".into());
    }
    let mut out = Vec::with_capacity(text.len() + 3);
    if bom {
        out.extend_from_slice(oso_core::decode::BOM);
    }
    for chunk in text.chunks() {
        out.extend_from_slice(chunk.as_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
