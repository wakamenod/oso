//! What the sessions worker does with each job, apart from its thread and its clock: the
//! instants come from the caller, so the tests drive it with made-up ones.
//!
//! Must not depend on: `app` or `dispatch`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{DROP_AFTER, EVALUATE_EVERY, Job, Out, SLOW_AFTER, SessionKey, SpaceJob};
use crate::sessions::engine::{Fallback, Verdict, evaluate_within};
use crate::sessions::messages::{Seen, senders};
use crate::sessions::recap::{recap, spins};
use crate::sessions::rules::{BUDGET, Deadline, RuleSet, Source};
use crate::sessions::screen::{Evidence, Region};
use crate::sessions::spaces;
use crate::sessions::state::{Target, Tracker};

/// How many ids for new spaces come with the recalled sessions.
const FRESH_SPACE_IDS: usize = 8;

/// The sessions an earlier oso remembered in `directory`, oso's state directory, and the
/// spaces kept with them, or made from them once when no spaces were kept (ADR 0136). With no
/// state directory, nothing: the spaces are then this instance's alone.
fn recall(directory: Option<&Path>) -> Out {
    use spaces::record::Kept;
    let crate::sessions::record::Kept {
        mut sessions,
        foreign,
    } = directory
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
    // The home directory holds more than its repository's worktrees.
    let home = spaces::home::Home::look();
    let roots = (roots.map(|member| member.root.as_path())).filter(|root| !home.is_held_by(root));
    let candidates = crate::sessions::record::stranded_candidates(&sessions, roots);
    let stranded = super::stranded_apart(candidates);
    Out::Recalled(super::Recalled {
        sessions,
        foreign,
        spaces,
        deleted,
        migrated,
        home,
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
            | SpaceJob::MainCheckouts { .. }
            | SpaceJob::CheckRepository { .. }
            | SpaceJob::Instructions { .. }
            | SpaceJob::Summarize { .. }
            | SpaceJob::Handover { .. }
            | SpaceJob::LookAside { .. }
            | SpaceJob::MoveAside { .. }
    )
}

/// What the spaces asked of the worker (ADR 0136).
/// Whether `path` is a repository's main checkout, for the check `check`: an agent's path
/// `as_named` (ADR 0161), and whether it is one of the `known` repositories.
fn check_repository(
    check: spaces::probe::RepoCheck,
    path: PathBuf,
    as_named: bool,
    known: &[PathBuf],
) -> Out {
    use spaces::probe;
    let member = if as_named {
        probe::main_checkout_as_named(&path)
    } else {
        probe::main_checkout(&path)
    };
    let known = (member.as_ref()).is_ok_and(|member| probe::known(member, known));
    Out::RepositoryChecked {
        check,
        path,
        member,
        known,
    }
}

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
        SpaceJob::MainCheckouts { check, roots } => Out::MainCheckouts {
            check,
            roots: probe::main_checkouts(roots),
        },
        SpaceJob::CheckRepository {
            check,
            path,
            as_named,
            known,
        } => check_repository(check, path, as_named, &known),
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
    /// Whether no rule matched that verdict: a start's wait reads it again when it is due.
    last_unknown: bool,
    /// How many looks in a row ran out of time: each doubles the wait before the next.
    late: u32,
    /// The recap last told the app, and whether it was the dialog's question; none is told
    /// yet while it is empty.
    recap: String,
    asked: bool,
    /// The message lines of the last look judged in time.
    messages: Seen,
    /// Whether the last look matched a hold rule; `None` before the first look judged in
    /// time, and while the newest ran out of time.
    held: Option<bool>,
    /// Whether its title ever spun: that of Claude Code 2.1.322 never did, and rested in turns.
    spun: bool,
    /// Whether a rule held the last look, under a title at rest that spun before.
    at_rest: bool,
}

impl Session {
    /// Keeps the `verdict` of the newest look, and what its title says of the turn.
    fn keep(&mut self, verdict: &Verdict) {
        self.last = Some(verdict.target);
        self.last_unknown = matches!(verdict.by, Err(Fallback::NoRule));
        let held = verdict.target == Target::Hold && verdict.by.is_ok();
        let title = (self.evidence.as_ref()).map_or_else(String::new, |e| e.region(Region::Title));
        self.spun |= spins(&title);
        self.at_rest = held && self.spun && title.starts_with('✳');
    }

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

/// A look's recap `found`, kept in `recap` and `asked` and given back if either changed.
fn kept(
    recap: &mut String,
    asked: &mut bool,
    found: Option<(String, bool)>,
) -> Option<(String, bool)> {
    let (found, now_asked) = found.filter(|(found, now)| (found, *now) != (&*recap, *asked))?;
    recap.clone_from(&found);
    *asked = now_asked;
    Some((found, now_asked))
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
            last_unknown: false,
            late: 0,
            recap: String::new(),
            asked: false,
            messages: Seen::default(),
            held: None,
            spun: false,
            at_rest: false,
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
            Job::Start(key, fresh) => {
                let tracker = if fresh {
                    Tracker::fresh(now)
                } else {
                    Tracker::new(now)
                };
                self.started(key, tracker);
                return Vec::new();
            }
            // Idle from its start: a first message's `Working` follows it.
            Job::StartStream(key, begun) => {
                self.started(key, Tracker::stream(now));
                (key, self.tracker(key, |t| t.begun_as(begun, now)))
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
                    recapped = kept(&mut session.recap, &mut session.asked, found);
                    (sent_by, judged) = session.after_look(rules, verdict.target, &deadline);
                }
                session.keep(&verdict);
                Some(verdict.target)
            } else {
                // A start's wait with no look judged yet: nothing a rule knows was seen.
                session.last
            };
            // With no look judged yet, only a start's wait is due here.
            let change = match target {
                Some(Target::Hold) if session.at_rest => session.tracker.held_at_rest(now),
                Some(target) if !session.last_unknown => session.tracker.verdict(target, now),
                _ => session.tracker.unknown(now),
            };
            if let Some(change) = change {
                found.push(Out::Changed(key, change));
            }
            if let Some((recap, asked)) = recapped {
                found.push(Out::Recap(key, recap, asked));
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

mod explaining;

#[cfg(test)]
mod tests;
