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
//! - A read that panics leaves the thread with nothing kept, and says so.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

use oso_core::rope::Rope;

use super::write::{Laid, lay};
use super::{Blame, MAX_INPUT, MAX_LINES, MAX_OUTPUT, Source, args, parse};
use crate::dired::Offsets;
use crate::git::{Git, TrustedRoot};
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
}

/// What the thread found.
pub(crate) enum BlameReport {
    /// The annotation's text, for the request `generation`, of the commit annotated (`None`
    /// for a buffer's text), and whether git wrote more lines than were kept.
    Laid {
        generation: u64,
        laid: Laid,
        commit: Option<String>,
        cut: bool,
    },
    /// Why nothing could be read.
    Failed { generation: u64, why: String },
}

impl std::fmt::Debug for BlameReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Laid { generation, .. } => write!(f, "Laid({generation})"),
            Self::Failed { generation, .. } => write!(f, "Failed({generation})"),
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
            BlameRequest::Read { generation, .. } | BlameRequest::Lay { generation, .. } => {
                *generation
            }
        };
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Some(BlameRequest::Read { path, input, .. }) = read {
                // Only for what it keeps: the lay out after it answers.
                let _ = annotate(&mut state, root, state_dir.as_deref(), path, input);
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
            if let Err(why) = annotate(state, root, state_dir, path, input) {
                return BlameReport::Failed { generation, why };
            }
            (generation, columns)
        }
        BlameRequest::Lay {
            generation,
            columns,
        } => (generation, columns),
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
        laid: lay(blame, path, columns, &mut date),
        commit: commit.clone(),
        cut: blame.cut,
    }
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
    root.check()?;
    if state.git.is_none() {
        let hooks = hooks_dir(state_dir)?;
        state.git = Some(find(root.path(), &hooks)?.with_limit(LIMIT));
    }
    let Some(git) = state.git.as_ref() else {
        return Err("no git".into());
    };
    let (source, given) = match input {
        Input::Text { text, bom } => (Source::Text, Some(bytes(&text, bom)?)),
        Input::Revision(revision) => {
            let id = (git.resolve(&revision, "commit"))
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("no commit is named {revision}"))?;
            (Source::Commit(id.as_str().to_owned()), None)
        }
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
