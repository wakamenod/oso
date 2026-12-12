//! What the sessions worker does with each job, apart from its thread and its clock: the
//! instants come from the caller, so the tests drive it with made-up ones.
//!
//! Must not depend on: `app` or `dispatch`.

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_platform::file_meta::open_for_reading;

use super::{DROP_AFTER, EVALUATE_EVERY, Job, Out, SLOW_AFTER, SessionKey, SpaceJob};
use crate::sessions::engine::{Fallback, evaluate, evaluate_within};
use crate::sessions::explain;
use crate::sessions::messages::{Seen, senders};
use crate::sessions::recap::recap;
use crate::sessions::rules::{BUDGET, Deadline, RuleSet, Source};
use crate::sessions::screen::Evidence;
use crate::sessions::spaces;
use crate::sessions::state::{Target, Tracker};

/// How many ids for new spaces come with the recalled sessions.
const FRESH_SPACE_IDS: usize = 8;

/// The sessions an earlier oso remembered in `directory`, oso's state directory, and the
/// spaces kept with them, or made from them once when no spaces were kept (ADR 0136). With no
/// state directory, nothing: the spaces are then this instance's alone.
fn recall(directory: Option<&Path>) -> Out {
    use spaces::record::Kept;
    let mut sessions = directory
        .map(crate::sessions::record::read)
        .unwrap_or_default();
    let kept = directory.map_or(Kept::Read(Vec::new(), Vec::new()), spaces::record::read);
    let (migrated, readable) = (kept == Kept::Missing, kept != Kept::Refused);
    let (mut spaces, deleted) = match kept {
        Kept::Read(spaces, deleted) => (spaces, deleted),
        Kept::Refused => (Vec::new(), Vec::new()),
        Kept::Missing => {
            let mut ids = || space_ids(1).pop();
            let now = spaces::stored::now_ms();
            let made = spaces::migrate::from_sessions(&mut sessions, &mut ids, now);
            (made, Vec::new())
        }
    };
    if let Some(directory) = directory
        && readable
    {
        super::rekey_recalled(directory, &mut spaces, &mut sessions);
    }
    // What a worktree removal left behind under the spaces' repositories (ADR 0121).
    // Only the repositories a session is under are looked at, on a thread of their own.
    let roots = spaces.iter().flat_map(|space| &space.members);
    let roots = roots.map(|member| member.root.as_path());
    let candidates = crate::sessions::record::stranded_candidates(&sessions, roots);
    let stranded = super::stranded_apart(candidates);
    Out::Recalled(super::Recalled {
        sessions,
        spaces,
        deleted,
        migrated,
        readable,
        pulls: directory
            .map(spaces::pulls::record::read)
            .unwrap_or_default(),
        fresh: space_ids(FRESH_SPACE_IDS),
        stranded,
    })
}

/// Whether `job` runs apart from the worker, on a thread of its own: a space command's look at
/// the disk (step 3), or a space's naming by `claude`, which can take up to its limit (ADR
/// 0159); not keeping the spaces or reading ids, which the worker does in turn.
pub(super) fn runs_apart(job: &SpaceJob) -> bool {
    matches!(
        job,
        SpaceJob::MakeDirectory { .. }
            | SpaceJob::CheckRepository { .. }
            | SpaceJob::Instructions { .. }
            | SpaceJob::Summarize { .. }
            | SpaceJob::Handover { .. }
            | SpaceJob::LookAside { .. }
            | SpaceJob::MoveAside { .. }
    )
}

/// What the spaces asked of the worker (ADR 0136).
pub(super) fn space_job(job: SpaceJob) -> Vec<Out> {
    use spaces::probe;
    let Some(job) = super::keep_records(job) else {
        return Vec::new();
    };
    let out = match job {
        SpaceJob::Ids(count) => Out::SpaceIds(space_ids(count)),
        SpaceJob::Remember { .. } | SpaceJob::RememberPulls { .. } => return Vec::new(),
        SpaceJob::MakeDirectory {
            id,
            root,
            name,
            members,
            taken,
            exact,
        } => {
            let taken = |candidate: &str| taken.iter().any(|name| name == candidate);
            let made = probe::make_directory(&root, &name, &members, &taken, exact);
            let identities = probe::identities(&members);
            Out::SpaceDirMade {
                id,
                made,
                identities,
            }
        }
        SpaceJob::CheckRepository {
            check,
            path,
            as_named,
            known,
        } => {
            let member = if as_named {
                probe::main_checkout_as_named(&path)
            } else {
                probe::main_checkout(&path)
            };
            let known = (member.as_ref()).is_ok_and(|member| probe::known(member, &known));
            Out::RepositoryChecked {
                check,
                path,
                member,
                known,
            }
        }
        SpaceJob::Instructions { id, state } => {
            let file = probe::instructions_file(&state, id.as_str());
            Out::InstructionsReady { id, file }
        }
        SpaceJob::Summarize { id, ask } => {
            // A panic in the run still answers, so that the space takes oso's own names.
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                spaces::summary::run(&ask)
            }));
            Out::SpaceSummarized {
                id,
                named: run.unwrap_or_else(|_| Err("its run failed".to_owned())),
            }
        }
        SpaceJob::LookAside { id, look, today } => {
            let looked = spaces::delete::disk::look(&look, &today);
            Out::AsideLooked { id, looked }
        }
        SpaceJob::MoveAside { id, look, today } => {
            let moved = spaces::delete::disk::move_aside(&look, &today);
            Out::MovedAside { id, moved }
        }
        SpaceJob::Handover { id, handoff, from } => {
            let file = std::fs::symlink_metadata(&handoff).is_ok_and(|meta| meta.is_file());
            let config = crate::sessions::worktree::transcript::config_dir();
            let transcript = config.and_then(|config| {
                crate::sessions::worktree::transcript::find(&config, from.as_str())
            });
            Out::HandoverLooked {
                id,
                from,
                handoff: file,
                transcript,
            }
        }
    };
    vec![out]
}

/// `count` ids for new spaces, from the system's random bytes; fewer if they cannot be read,
/// which is logged.
fn space_ids(count: usize) -> Vec<spaces::SpaceId> {
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        match crate::sessions::identity::random_bytes() {
            Ok(bytes) => ids.push(spaces::SpaceId::from_random(bytes)),
            Err(e) => {
                log::warn!("no random bytes for a space's id: {e}");
                break;
            }
        }
    }
    ids
}

/// The largest saved screen `session-explain-file` reads.
pub const MAX_EXPLAIN_BYTES: u64 = 256 * 1024;

/// One hosted session on the worker.
#[derive(Debug)]
struct Session {
    tracker: Tracker,
    /// The newest look at its screen.
    evidence: Option<Evidence>,
    /// Whether that look has not been judged yet.
    fresh: bool,
    /// When its screen was last judged.
    judged: Option<Instant>,
    /// The last verdict, which a wake-up of the debounce or the grace period gives again: a
    /// screen that has not changed is not judged twice.
    last: Option<Target>,
    /// How many looks in a row ran out of time: each doubles the wait before the next.
    late: u32,
    /// The recap last told the app; none is told yet while it is empty.
    recap: String,
    /// The message lines of the last look judged in time.
    messages: Seen,
    /// Whether the last look matched a hold rule; `None` before the first look judged in
    /// time, and while the newest ran out of time.
    held: Option<bool>,
}

impl Session {
    /// The least time between two judgements of its screen: [`EVALUATE_EVERY`], doubled for
    /// each look in a row that ran out of time, at most [`MAX_BACKOFF`].
    fn every(&self) -> Duration {
        EVALUATE_EVERY
            .saturating_mul(1 << self.late.min(16))
            .min(MAX_BACKOFF)
    }
}

impl Session {
    /// After a look judged in time as `target`: the newest sender of a message line its
    /// screen shows that the last look did not, as the app keeps one a session; and whether
    /// a hold rule matches, if that changed.
    fn after_look(
        &mut self,
        rules: &RuleSet,
        target: Target,
        deadline: &Deadline,
    ) -> (Option<String>, Option<Option<bool>>) {
        let sent_by = self.evidence.as_ref().and_then(|evidence| {
            senders(rules.messages(), evidence, &mut self.messages, deadline)
                .ok()
                .and_then(|mut found| found.pop())
        });
        let held = matches!(target, Target::Hold);
        let changed = (self.held != Some(held)).then_some(Some(held));
        self.held = Some(held);
        (sent_by, changed)
    }
}

/// The longest wait between two judgements of a session whose rules keep running out of time.
const MAX_BACKOFF: Duration = Duration::from_secs(5);

/// The rules in force and the sessions.
#[derive(Debug)]
pub struct Core {
    rules: Arc<RuleSet>,
    sessions: HashMap<SessionKey, Session>,
    /// Whether these rules were said to take too long.
    slow_said: bool,
    /// How long the rules may take over one look.
    budget: Duration,
    /// The rule that was the slowest of the last late looks, and how many in a row.
    streak: Option<(String, u32)>,
    /// The local rules no longer used, until the rules load again.
    dropped: HashSet<String>,
    /// The look at Claude Code's registry.
    poll: super::externals::Poll,
}

impl Core {
    pub fn new(rules: Arc<RuleSet>) -> Self {
        Self {
            rules,
            sessions: HashMap::new(),
            slow_said: false,
            budget: BUDGET,
            streak: None,
            dropped: HashSet::new(),
            poll: super::externals::Poll::default(),
        }
    }

    /// The same, with the rules' `budget` over one look.
    #[cfg(test)]
    pub fn with_budget(rules: Arc<RuleSet>, budget: Duration) -> Self {
        Self {
            budget,
            ..Self::new(rules)
        }
    }

    /// When the worker must wake with no job: the soonest a session's new screen may be judged,
    /// or its tracker waits for. `None` while nothing waits.
    pub fn due(&self) -> Option<Instant> {
        let sessions = self
            .sessions
            .values()
            .filter_map(|session| {
                let screen = session.fresh.then(|| {
                    session
                        .judged
                        .map_or_else(Instant::now, |at| at + session.every())
                });
                match (screen, session.tracker.due()) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                }
            })
            .min();
        [sessions, self.poll.due()].into_iter().flatten().min()
    }

    /// Session `key` started, or was resumed, with `tracker`.
    fn started(&mut self, key: SessionKey, tracker: Tracker) {
        let session = Session {
            tracker,
            evidence: None,
            fresh: false,
            judged: None,
            last: None,
            late: 0,
            recap: String::new(),
            messages: Seen::default(),
            held: None,
        };
        self.sessions.insert(key, session);
    }

    /// Does `job` at `now`.
    pub fn handle(&mut self, job: Job, now: Instant) -> Vec<Out> {
        let (key, change) = match job {
            Job::Rules(rules) => {
                self.rules = rules;
                self.slow_said = false;
                self.streak = None;
                self.dropped.clear();
                for session in self.sessions.values_mut() {
                    session.fresh |= session.evidence.is_some();
                    session.judged = None;
                    session.late = 0;
                }
                return Vec::new();
            }
            Job::Start(key) => {
                self.started(key, Tracker::new(now));
                return Vec::new();
            }
            // Idle from its start: a first message's `Working` follows it. Or a turn carried over
            // `oso-restart` goes on (ADR 0281).
            Job::StartStream(key, working_for) => {
                self.started(key, Tracker::stream(now));
                (key, self.tracker(key, |t| t.begun_for(working_for, now)))
            }
            Job::Screen(key, evidence) => {
                // A look that found what the last one did changes nothing to judge.
                if let Some(session) = self.sessions.get_mut(&key)
                    && session.evidence.as_ref() != Some(&evidence)
                {
                    session.evidence = Some(evidence);
                    session.fresh = true;
                }
                return Vec::new();
            }
            // The thread takes the slot's screens itself.
            Job::Screens => return Vec::new(),
            Job::Forget(key) => {
                self.sessions.remove(&key);
                return Vec::new();
            }
            Job::ExplainFile(path, there) => return vec![self.explain_file(&path, there)],
            Job::Explain(key, there) => return vec![self.explain(key, there)],
            Job::Externals(on) => {
                self.poll.set(on.then(registry_directory).flatten(), now);
                return Vec::new();
            }
            Job::Watch(watched) => {
                self.poll.watch(watched);
                return Vec::new();
            }
            Job::Recall(directory) => return vec![recall(directory.as_deref())],
            // The jobs before it, in this batch and those before, are done.
            Job::Flush(done) => {
                let _ = done.send(());
                return Vec::new();
            }
            Job::Space(job) => return space_job(job),
            Job::Remember {
                directory,
                sessions,
                known,
            } => {
                if let Err(e) = super::super::record::write(&directory, &sessions, &known) {
                    log::warn!("could not remember the sessions: {e}");
                }
                return Vec::new();
            }
            Job::Exited(key, exit) => (key, self.tracker(key, |t| t.exited(exit, now))),
            Job::Stream(key, target) => (key, self.tracker(key, |t| t.verdict(target, now))),
            Job::Seen(key) => (key, self.tracker(key, |t| t.seen(now))),
            Job::Changes(key, unmerged) => (key, self.tracker(key, |t| t.changes(unmerged, now))),
            Job::ReviewOpened(key) => (key, self.tracker(key, |t| t.review_opened(now))),
            Job::WorkMerged(key, at) => (key, self.tracker(key, |t| t.work_merged(at, now))),
        };
        change
            .map(|change| Out::Changed(key, change))
            .into_iter()
            .collect()
    }

    /// Judges each session whose new screen is due, or whose tracker waits, at `now`.
    pub fn tick(&mut self, now: Instant) -> Vec<Out> {
        let mut found: Vec<Out> = self
            .poll
            .tick(now)
            .map(Out::Externals)
            .into_iter()
            .collect();
        let moved = self.poll.take_moved();
        if !moved.is_empty() {
            found.push(Out::WorktreesMoved(moved));
        }
        let Self {
            rules,
            sessions,
            slow_said,
            budget,
            streak,
            dropped,
            ..
        } = self;
        for (&key, session) in sessions {
            let screen_due =
                session.fresh && session.judged.is_none_or(|at| now >= at + session.every());
            let tracker_due = session.tracker.due().is_some_and(|due| now >= due);
            if !(screen_due || tracker_due) {
                continue;
            }
            let mut recapped = None;
            let mut sent_by = None;
            let mut judged = None;
            let target = if screen_due {
                let Some(evidence) = &session.evidence else {
                    continue;
                };
                // Marked first: a panic while judging must not leave it due at once.
                session.fresh = false;
                session.judged = Some(now);
                let verdict = evaluate_within(rules, evidence, *budget, dropped);
                session.judged = Some(Instant::now().max(now));
                if let Err(Fallback::TooSlow { slowest }) = &verdict.by {
                    session.late = session.late.saturating_add(1);
                    // Its state holds the last; a send waits for a look judged in time.
                    if session.held.take().is_some() {
                        judged = Some(None);
                    }
                    // Not judged after all: the same screen is judged again once the longer
                    // wait is over, so that a dialog that stays is not hidden until it changes.
                    session.fresh = true;
                    if session.late >= SLOW_AFTER && !*slow_said {
                        *slow_said = true;
                        found.push(Out::Slow(slowest.clone()));
                    }
                    if drops(streak, slowest, rules) && dropped.insert(slowest.clone()) {
                        *streak = None;
                        found.push(Out::Dropped(slowest.clone()));
                    }
                } else {
                    session.late = 0;
                    *streak = None;
                    // The recap and the message lines share one budget after the verdict.
                    let deadline = Deadline::after(*budget);
                    let found = recap(rules, &verdict, evidence, dropped, &deadline);
                    if let Some(found) = found.filter(|found| *found != session.recap) {
                        session.recap.clone_from(&found);
                        recapped = Some(found);
                    }
                    (sent_by, judged) = session.after_look(rules, verdict.target, &deadline);
                }
                session.last = Some(verdict.target);
                verdict.target
            } else {
                let Some(last) = session.last else {
                    continue;
                };
                last
            };
            if let Some(change) = session.tracker.verdict(target, now) {
                found.push(Out::Changed(key, change));
            }
            if let Some(recap) = recapped {
                found.push(Out::Recap(key, recap));
            }
            found.extend(sent_by.map(|from| Out::Message(key, from)));
            found.extend(judged.map(|held| Out::Judged(key, held)));
        }
        found
    }

    fn tracker<R>(
        &mut self,
        key: SessionKey,
        work: impl FnOnce(&mut Tracker) -> Option<R>,
    ) -> Option<R> {
        self.sessions
            .get_mut(&key)
            .and_then(|session| work(&mut session.tracker))
    }

    /// Reads the saved screen at `path` and explains it with the rules in force.
    /// The explanation of session `key`'s last look, judged again with the rules in force.
    fn explain(&self, key: SessionKey, there: bool) -> Out {
        match self.sessions.get(&key).and_then(|s| s.evidence.as_ref()) {
            Some(evidence) => {
                let verdict = evaluate(&self.rules, evidence);
                let what = "the session's screen";
                Out::Explained(
                    Some(key),
                    explain::text(what, &self.rules, evidence, &verdict),
                    there,
                )
            }
            None => Out::Unexplained(
                Some(key),
                "Nothing of that session's screen was looked at yet".into(),
                there,
            ),
        }
    }

    fn explain_file(&self, path: &Path, there: bool) -> Out {
        match read_screen(path) {
            Ok(text) => {
                let shown = path.display().to_string();
                let evidence = Evidence::from_text(&text);
                let verdict = evaluate_within(&self.rules, &evidence, self.budget, &HashSet::new());
                Out::Explained(
                    None,
                    explain::text(&shown, &self.rules, &evidence, &verdict),
                    there,
                )
            }
            Err(why) => Out::Unexplained(
                None,
                format!("Cannot explain that screen file: {why}"),
                there,
            ),
        }
    }
}

/// Claude Code's registry, or none in tests, which must not read the person's.
fn registry_directory() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        None
    } else {
        crate::sessions::registry::directory()
    }
}

/// Counts a late look whose slowest rule was `slowest`, and whether that local rule has now
/// been the slowest of [`DROP_AFTER`] late looks in a row.
fn drops(streak: &mut Option<(String, u32)>, slowest: &str, rules: &RuleSet) -> bool {
    let count = match streak {
        Some((name, count)) if name == slowest => {
            *count = count.saturating_add(1);
            *count
        }
        _ => {
            *streak = Some((slowest.to_owned(), 1));
            1
        }
    };
    count >= DROP_AFTER
        && rules
            .rules()
            .iter()
            .any(|rule| rule.name == slowest && rule.source == Source::Local)
}

/// The text of the regular file at `path`, of at most [`MAX_EXPLAIN_BYTES`], invalid UTF-8
/// replaced.
fn read_screen(path: &Path) -> Result<String, String> {
    let (file, metadata) = match open_for_reading(path) {
        Ok(Some(opened)) => opened,
        Ok(None) => return Err("it is not a regular file".to_owned()),
        Err(e) => return Err(e.to_string()),
    };
    let too_large = || format!("it is larger than {} KiB", MAX_EXPLAIN_BYTES / 1024);
    if metadata.len() > MAX_EXPLAIN_BYTES {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(MAX_EXPLAIN_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_EXPLAIN_BYTES {
        return Err(too_large());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests;
