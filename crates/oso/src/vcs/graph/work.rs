//! A graph buffer's thread, `oso-vcs-graph` (ADR 0127, step 4): it reads the commits of the
//! refs asked for a page at a time, lays out their lanes, and lays out the buffer's text.
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; the caller hands requests in,
//! takes reports out, and supplies the wake-up.
//!
//! - It starts only from a [`TrustedRoot`], looks at the root before each request, and finds
//!   git as the status's thread does: the repository's top must be the root, git runs with the
//!   empty hooks directory and a read's variables, and each read is bounded and killed past ten
//!   seconds.
//! - The lanes go on from page to page: a page lays out after the rows already read, and only
//!   its own rows are written; what is kept is the text and the lanes, not the commits. A read
//!   starts again from the first page.
//! - A page that adds no commit, past the graph's most, or one whose single record is past what
//!   a page reads, ends the paging; a page asked when none can be read is answered at once.
//! - A file's log (ADR 0209) reads with `--follow` and draws one lane, its rows in git's order;
//!   so does a graph whose filters hide commits whose children it shows (step 4c).
//! - Only the latest read is answered: a read asked while one is under way replaces it, and
//!   kills the git it waits for, as dropping the thread's handle does (step 4c).
//! - A filtered page may take longer: [`FILTERED_LIMIT`], or [`CHANGES_LIMIT`] when it searches
//!   each commit's changes (`-S`, `-G`); past it, the echo area says how to narrow it.
//! - A page that panics leaves the thread as it was at its start, and says so.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

use oso_core::editor::GraphFilters;

use super::filter::{self, Matcher};
use super::lanes::Lanes;
use super::write::{Laid, Text};
use super::{MAX_COMMITS, MAX_PAGE, PAGE, args, date, parse};
use crate::dired::Offsets;
use crate::git::{Git, GitError, TrustedRoot};
use crate::vcs::read::{find, hooks_dir, set};

/// The one lane of a file's log, which no commit's id, all hex, can be.
const FILE_LANE: &str = "file";
/// How long a filtered page may take.
pub(crate) const FILTERED_LIMIT: Duration = Duration::from_secs(30);
/// How long a page that searches each commit's changes may take.
pub(crate) const CHANGES_LIMIT: Duration = Duration::from_secs(60);
/// The generation that no read has, which stops the read under way as the handle goes.
const GONE: u64 = u64::MAX;

/// What the thread is asked.
pub(crate) enum GraphRequest {
    /// Read the first page of `refs` again, under the heading `title`; with `follow`, only
    /// the commits that changed the file git names so in the first ref, following its renames
    /// (a file's log, ADR 0209); and only those `filters` let through (step 4c), boxed, as
    /// the other request is small.
    Read {
        generation: u64,
        refs: Vec<String>,
        follow: Option<Vec<u8>>,
        filters: Box<GraphFilters>,
        title: String,
    },
    /// Read the next page, if git has more.
    More { generation: u64 },
}

/// What the thread found.
pub(crate) enum GraphReport {
    /// The text of every row read so far, for the request `generation`. Boxed, as it holds a
    /// display map and the other reports are small.
    Laid { generation: u64, laid: Box<Laid> },
    /// No page could be read: the graph holds all it will.
    Unchanged { generation: u64 },
    /// Why nothing could be read.
    Failed { generation: u64, why: String },
}

impl std::fmt::Debug for GraphReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Laid { generation, .. } => write!(f, "Laid({generation})"),
            Self::Unchanged { generation } => write!(f, "Unchanged({generation})"),
            Self::Failed { generation, .. } => write!(f, "Failed({generation})"),
        }
    }
}

/// A graph buffer's thread. Dropping it stops the read under way and ends the thread.
pub(crate) struct GraphWorker {
    requests: Sender<GraphRequest>,
    /// The newest read's generation: a page of another stops its git.
    latest: Arc<AtomicU64>,
}

impl Drop for GraphWorker {
    fn drop(&mut self) {
        self.latest.store(GONE, Ordering::Relaxed);
    }
}

impl GraphWorker {
    /// Starts the thread for the project at `root`, with the empty hooks directory under
    /// `state`, handing each report to `send`, which says `false` once the event loop has gone.
    pub(crate) fn start(
        root: TrustedRoot,
        state: Option<PathBuf>,
        send: impl FnMut(GraphReport) -> bool + Send + 'static,
    ) -> std::io::Result<GraphWorker> {
        let (requests, queue) = mpsc::channel();
        let latest = Arc::new(AtomicU64::new(0));
        let read = Arc::clone(&latest);
        thread::Builder::new()
            .name("oso-vcs-graph".into())
            .spawn(move || serve(&queue, send, &root, state, &read))?;
        Ok(GraphWorker { requests, latest })
    }

    /// Asks the thread for `request`; `false` if it has ended. A read stops the one under way.
    pub(crate) fn ask(&self, request: GraphRequest) -> bool {
        if let GraphRequest::Read { generation, .. } = &request {
            self.latest.store(*generation, Ordering::Relaxed);
        }
        self.requests.send(request).is_ok()
    }
}

/// What the thread keeps between requests: the rows read, the lanes after them, where the next
/// page starts and the refs it reads.
#[derive(Default)]
struct State {
    git: Option<Git>,
    refs: Vec<String>,
    follow: Option<Vec<u8>>,
    filters: GraphFilters,
    /// What the rows mark as matched, of `filters`.
    matcher: Matcher,
    /// The heading's badges, of `filters`.
    badges: Vec<(&'static str, String)>,
    title: String,
    text: Text,
    lanes: Lanes,
    more: bool,
    /// The local zone's offsets, asked once an hour of time.
    offsets: Offsets,
}

fn serve(
    queue: &Receiver<GraphRequest>,
    mut send: impl FnMut(GraphReport) -> bool,
    root: &TrustedRoot,
    state_dir: Option<PathBuf>,
    latest: &AtomicU64,
) {
    let mut state = State::default();
    while let Ok(first) = queue.recv() {
        // The last read asked meanwhile is answered, and a page asked after it waits for the
        // host to ask again; with no read, one page.
        let mut request = first;
        while let Ok(newer) = queue.try_recv() {
            if matches!(newer, GraphRequest::Read { .. })
                || matches!(request, GraphRequest::More { .. })
            {
                request = newer;
            }
        }
        let (generation, read) = match request {
            GraphRequest::Read {
                generation,
                refs,
                follow,
                filters,
                title,
            } => {
                state.refs = refs;
                state.follow = follow;
                state.matcher = Matcher::new(&filters);
                state.badges = filter::badges(&filters);
                state.filters = *filters;
                state.title = title;
                state.text = Text::default();
                state.lanes = Lanes::default();
                state.more = true;
                (generation, true)
            }
            GraphRequest::More { generation } => (generation, false),
        };
        let stopped = || latest.load(Ordering::Relaxed) != generation;
        let paged = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            page(&mut state, root, state_dir.as_deref(), read, &stopped)
        }));
        let paged = paged.unwrap_or_else(|_| {
            log::warn!("a graph's page panicked");
            state = State::default();
            Err("the graph's thread failed: g reads it again".into())
        });
        let report = match paged {
            Ok(true) => GraphReport::Laid {
                generation,
                laid: Box::new(state.text.laid(&state.title, &state.badges, state.more)),
            },
            Ok(false) => GraphReport::Unchanged { generation },
            Err(why) => GraphReport::Failed { generation, why },
        };
        if !send(report) {
            return;
        }
    }
}

/// Reads the next page into `state`, the first if `first`; nothing past [`MAX_COMMITS`].
/// Whether its text changed. Its git is killed once `stopped` says so.
fn page(
    state: &mut State,
    root: &TrustedRoot,
    state_dir: Option<&std::path::Path>,
    first: bool,
    stopped: &dyn Fn() -> bool,
) -> Result<bool, String> {
    root.check()?;
    if state.git.is_none() {
        let hooks = hooks_dir(state_dir)?;
        state.git = Some(find(root.path(), &hooks)?);
    }
    let Some(git) = state.git.as_ref() else {
        return Err("no git".into());
    };
    let read = state.text.rows();
    if !first && (!state.more || read >= MAX_COMMITS) {
        return Ok(false);
    }
    let filters = filter::args(&state.filters)?;
    let words = args(&state.refs, state.follow.as_deref(), &filters, read);
    let words: Vec<&OsStr> = (words.iter())
        .map(|word| crate::git::os_path(word))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let limit = if filter::searches_changes(&state.filters) {
        Some(CHANGES_LIMIT)
    } else {
        (!state.filters.is_empty()).then_some(FILTERED_LIMIT)
    };
    let git = limit.map_or_else(|| git.clone(), |limit| git.with_limit(limit));
    let out = (git.output_until(&words, &set(), MAX_PAGE, stopped)).map_err(|e| match (e, limit) {
        (GitError::TimedOut, Some(limit)) => format!(
            "git log took more than {} s: a narrower scope (l o) or a since filter (f d) reads less",
            limit.as_secs()
        ),
        (e, _) => e.to_string(),
    })?;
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
    let room = MAX_COMMITS - read;
    let (commits, more) = parse(&out.stdout[..whole], PAGE.min(room));
    // A page cut before its first whole record would read the same again: it ends the paging.
    state.more = more || (out.cut && !commits.is_empty());
    for commit in &commits {
        // A file's log draws one lane through its rows: `--follow` gives each commit's own
        // parents, which need not be the commit before it that changed the file, and lanes
        // that wait for them would never end.
        let (cells, _) = if state.follow.is_some() || filter::one_lane(&state.filters) {
            let one = [FILE_LANE.to_owned()];
            state.lanes.row(FILE_LANE, &one)
        } else {
            state.lanes.row(&commit.id, &commit.parents)
        };
        // A crafted time past what the system's clock holds takes no offset.
        let at = SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(commit.time.max(0).unsigned_abs()));
        let offset = at.map_or(0, |at| state.offsets.at(at));
        state
            .text
            .push(&cells, commit, &date(commit.time, offset), &state.matcher);
    }
    Ok(first || !commits.is_empty())
}

#[cfg(all(test, unix))]
mod stop_tests;
#[cfg(test)]
mod tests;
