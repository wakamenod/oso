//! When a session wants the person (ADR 0121 step 3): the notices of states, said in the echo
//! area and asked of the system as attention; the marks' blink; the person's look at a
//! session, held 2 s before it counts; and the look for changes after a turn ends, which makes
//! a session ready for review unless a worktree job finds those changes merged.
//!
//! Must not depend on: how a frame is drawn, key presses, or the worker's thread. Git runs
//! on a review's thread (ADR 0122) or a worktree job's, never here.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::project::ProjectId;

use crate::app::{App, UserEvent};
use crate::git::TrustedRoot;
use crate::review::{self, Reviewer};
use crate::sessions::attention::{Notice, Seen as Where};
use crate::sessions::state::{ChangesFound, State};
use crate::sessions::worker::{Job, SessionKey};
use crate::sessions::worktree::jobs::Trust;

/// How long a session must stay in front of the person before it counts as seen (ADR 0121).
pub(in crate::app) const SEEN_AFTER: Duration = Duration::from_secs(2);

/// The most looks for changes at once, each a review's thread running git.
const LOOKS_AT_MOST: usize = 2;

/// The session in front of the person, and when that counts as seen, until it is told.
#[derive(Debug, Default)]
pub(super) struct Seen {
    watched: Option<(SessionKey, Option<Instant>)>,
    /// The session the tree's window showed, as last looked at (ADR 0140).
    shown: Option<SessionKey>,
    /// Whether the pane had the person's keys, as last looked at (ADR 0140).
    held: bool,
}

impl Seen {
    pub(super) fn due(&self) -> Option<Instant> {
        self.watched.and_then(|(_, due)| due)
    }
}

/// A look for changes under way.
struct Look {
    key: SessionKey,
    project: ProjectId,
    root: TrustedRoot,
    _reviewer: Reviewer,
}

/// The looks for changes under way, and those waiting for one to end.
#[derive(Default)]
pub(super) struct Looks {
    /// Each look's session, project, root and thread: an untrusted project's root is revoked
    /// and its thread dropped.
    running: Vec<Look>,
    waiting: Vec<SessionKey>,
    /// The newest judgment asked of a worktree job, by session, until it answers: an older
    /// one's late answer is dropped, as a newer turn's look has judged since.
    judging: std::collections::HashMap<SessionKey, u64>,
    /// The last judgment's number.
    judged: u64,
}

impl std::fmt::Debug for Looks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Looks")
            .field("running", &self.running.len())
            .field("waiting", &self.waiting)
            .field("judging", &self.judging)
            .finish()
    }
}

impl App {
    /// The session in front of the person: its terminal in the selected window of a focused
    /// oso window, with no prompt open.
    pub(super) fn watched_session(&self) -> Option<SessionKey> {
        let buffer = self.buffer_in_front()?;
        self.hosting.table().by_buffer(buffer).map(|s| s.key)
    }

    /// The session the tree's window shows (ADR 0140): its terminal, or a native session's
    /// transcript, composer or request's line, whether oso is focused or a prompt is open. While the side
    /// window is selected, the tree's window selected last; while a docked window is, the one
    /// it is laid out in.
    pub(in crate::app) fn shown_session(&self) -> Option<SessionKey> {
        let window = self.editor.window_by_id(self.editor.tree_window())?;
        let table = self.hosting.table();
        (table.by_buffer(window.buffer()).map(|s| s.key)).or_else(|| self.native_shown_in(window))
    }

    /// The buffer in front of the person: the selected window's, in a focused oso window, with
    /// no prompt open.
    pub(in crate::app) fn buffer_in_front(&self) -> Option<oso_core::buffer::BufferId> {
        if !self.terminals.focused || self.editor.prompt().is_some() {
            return None;
        }
        Some(self.editor.window().buffer())
    }

    /// Whether session `key`'s terminal is in a window of oso's.
    fn session_shown(&self, key: SessionKey) -> bool {
        let Some(buffer) = self.hosting.table().get(key).and_then(|s| s.buffer) else {
            return false;
        };
        shown(&self.editor, buffer)
    }

    /// Session `key` became `state`: the attention's timers start, and a session in front of
    /// the person is looked at again.
    pub(super) fn attend(&mut self, key: SessionKey, state: State) {
        let Some(name) = self.hosting.table().get(key).map(|s| s.name.clone()) else {
            return;
        };
        let watched = self.watched_session() == Some(key);
        let shown = self.session_shown(key);
        let now = Instant::now();
        let told = watched || self.native_in_view(key);
        self.watch
            .attention
            .changed(key, &name, state, shown, told, now);
        if watched {
            self.watch.seen.watched = Some((key, Some(now + SEEN_AFTER)));
        }
    }

    /// After each event: the session in front of the person, whose look counts once it has
    /// stayed [`SEEN_AFTER`]. While a session needs input and the list could blink, it is drawn
    /// again at once, as the one in front does not blink (ADR 0140, as amended).
    pub(in crate::app) fn sync_seen(&mut self) {
        // The session shown has its own fill, and what hides its row opens (ADR 0140).
        let shown = self.shown_session();
        if self.watch.seen.shown != shown {
            self.watch.seen.shown = shown;
            self.watch.stale = true;
        }
        // With the person's keys gone from the pane, what it held open or folded may change; with
        // them there, nothing does (ADR 0140).
        let held = self.pane_holds_folds();
        if std::mem::replace(&mut self.watch.seen.held, held) != held && !self.watch.stale {
            self.watch.stale = true;
            self.watch.aging = true;
        }
        let watched = self.watched_session();
        if self.watch.seen.watched.map(|(key, _)| key) == watched {
            return;
        }
        self.watch.seen.watched = watched.map(|key| (key, Some(Instant::now() + SEEN_AFTER)));
        let waiting =
            || (self.watch.known.values()).any(|known| matches!(known.state, State::NeedsInput(_)));
        // A change due already makes the list again, with the new one in front. Else only the
        // list is made again, for its blink, as for its ages: no candidate changed, and no
        // change can come between, which would need them made.
        if !self.watch.stale && self.sessions_may_blink() && waiting() {
            self.watch.stale = true;
            self.watch.aging = true;
            self.refresh_sessions();
        }
    }

    /// The look counts: the worker is told, once.
    pub(super) fn session_seen(&mut self) {
        let Some((key, Some(_))) = self.watch.seen.watched else {
            return;
        };
        self.watch.seen.watched = Some((key, None));
        if self.watched_session() != Some(key) {
            return;
        }
        self.message_seen(key);
        if let Some(worker) = &self.sessions {
            worker.send(Job::Seen(key));
        }
    }

    /// What the attention has due at `now`: a notice, said in the echo area and asked of the
    /// system, each unless `[sessions.notify]` turns it off, and the marks' blink.
    pub(super) fn tell_attention(&mut self, now: Instant) {
        let watched = self.watched_session();
        let states: Vec<(SessionKey, State)> = self
            .watch
            .known
            .iter()
            .map(|(key, known)| (*key, known.state))
            .collect();
        let in_view = |key| watched == Some(key) || self.native_in_view(key);
        let seen: Vec<(SessionKey, Where)> = (states.into_iter())
            .map(|(key, state)| {
                let watched = in_view(key);
                (key, Where { state, watched })
            })
            .collect();
        let notice = self.watch.attention.tick(now, |key| {
            (seen.iter().find(|(k, _)| *k == key)).map(|(_, seen)| *seen)
        });
        if let Some(notice) = notice {
            self.watch.unanswered.hold(now);
            self.tell_notice(notice, true);
        }
        // The blink's phase may have turned.
        self.watch.stale = true;
    }

    /// Tells `notice`, in words, and by the system's own sign if `sign`, each unless
    /// `[sessions.notify]` turns it off.
    pub(super) fn tell_notice(&mut self, notice: Notice, sign: bool) {
        let (words, kind) = self.watch.attention.ways(notice);
        if let Some(words) = words {
            self.editor.notice(words);
        }
        #[cfg(feature = "dev")]
        {
            self.watch.asked += 1;
        }
        if let (Some(kind), Some(view)) = (kind.filter(|_| sign), &self.view) {
            view.window.request_session_attention(kind);
        }
    }

    /// Blinks `⚠ Agent asks` while an agent's question waits and oso is focused (ADR 0315, as
    /// amended): the editor is told as its phase turns, and the frame follows the status.
    pub(super) fn blink_asks(&mut self, now: Instant) {
        let waiting = self.editor.waiting_prompts().len();
        let asks = &mut self.watch.asks;
        asks.note(waiting, self.terminals.focused, now);
        asks.tick(now);
        self.editor.set_agent_asks_dark(asks.dark(now));
    }

    /// Session `key`'s turn ended: in a trusted project, with a baseline, a review's thread
    /// takes the tree as it is now, and the worker is told whether it differs (ADR 0122).
    pub(super) fn look_for_changes(&mut self, key: SessionKey) {
        if self.watch.looks.running.iter().any(|look| look.key == key) {
            if !self.watch.looks.waiting.contains(&key) {
                self.watch.looks.waiting.push(key);
            }
            return;
        }
        if self.watch.looks.running.len() >= LOOKS_AT_MOST {
            if !self.watch.looks.waiting.contains(&key) {
                self.watch.looks.waiting.push(key);
            }
            return;
        }
        let Some(session) = self.hosting.table().get(key) else {
            return;
        };
        let (Some(baseline), Some(root)) = (session.baseline.clone(), session.root.clone()) else {
            return;
        };
        let Some((project, trusted)) = self.trusted_root(&root) else {
            return;
        };
        let kept = trusted.clone();
        let waker = std::sync::Mutex::new(self.waker.clone());
        let started = Reviewer::start(trusted, self.hosting.state_directory(), move |report| {
            let changed = match report {
                review::Report::Baseline { tree, .. } if tree.as_str() == baseline => {
                    ChangesFound::None
                }
                review::Report::Baseline { tree, left_out } => ChangesFound::Some {
                    tree: tree.clone(),
                    whole: left_out == 0,
                },
                review::Report::Failed { .. } => ChangesFound::Failed,
                _ => return true,
            };
            waker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .send(UserEvent::SessionChanges(key, changed));
            false
        });
        match started {
            Ok(reviewer) if reviewer.ask(review::Request::Baseline) => {
                self.watch.looks.running.push(Look {
                    key,
                    project,
                    root: kept,
                    _reviewer: reviewer,
                });
            }
            Ok(_) => {}
            Err(e) => log::warn!("cannot look for a session's changes: {e}"),
        }
    }

    /// A look for session `key`'s changes ended: a failed one leaves its state as it is.
    /// Changes git read whole go to a worktree job first, which judges whether they are merged
    /// (ADR 0121, "Merged work is not ready for review, as amended").
    pub(in crate::app) fn session_changes(&mut self, key: SessionKey, changed: ChangesFound) {
        let at = self
            .watch
            .looks
            .running
            .iter()
            .position(|look| look.key == key);
        let look = at.map(|at| self.watch.looks.running.remove(at));
        // A look that judged is the newest: a worktree job's answer still to come is stale. A
        // failed one judged nothing, so an answer to come still counts.
        if changed != ChangesFound::Failed {
            self.watch.looks.judging.remove(&key);
        }
        match changed {
            ChangesFound::Failed => {}
            ChangesFound::None => self.session_changes_judged(key, false),
            ChangesFound::Some { tree, whole } => match look {
                Some(look) if whole => {
                    let trust = Trust {
                        root: look.root.clone(),
                        trusted: self.trusted_list(),
                    };
                    self.watch.looks.judged += 1;
                    let judgment = self.watch.looks.judged;
                    self.watch.looks.judging.insert(key, judgment);
                    self.worktree_jobs().work_merged(key, judgment, trust, tree);
                }
                _ => self.session_changes_judged(key, true),
            },
        }
        if let Some(next) =
            (!self.watch.looks.waiting.is_empty()).then(|| self.watch.looks.waiting.remove(0))
        {
            self.look_for_changes(next);
        }
    }

    /// A worktree job's answer to judgment `judgment` of session `key`: whether the changes
    /// its turn left are merged. Only the newest judgment's answer counts.
    pub(in crate::app) fn session_work_judged(
        &mut self,
        key: SessionKey,
        judgment: u64,
        merged: bool,
    ) {
        if self.watch.looks.judging.get(&key) != Some(&judgment) {
            return;
        }
        self.watch.looks.judging.remove(&key);
        self.session_changes_judged(key, !merged);
    }

    /// Session `key`'s turn ended with changes since its baseline that are not merged, if
    /// `unmerged`.
    fn session_changes_judged(&mut self, key: SessionKey, unmerged: bool) {
        if let Some(worker) = &self.sessions {
            worker.send(Job::Changes(key, unmerged));
        }
    }

    /// A listing found the worktree of the sessions `keys` clean and its branch merged, reading
    /// its changes at `looked_at`: those ready for review since before then need none (ADR
    /// 0121, "Merged work is not ready for review, as amended").
    pub(in crate::app) fn session_work_merged(&mut self, keys: &[SessionKey], looked_at: Instant) {
        if let Some(worker) = &self.sessions {
            for &key in keys {
                worker.send(Job::WorkMerged(key, looked_at));
            }
        }
    }

    /// The hosted sessions in the worktree at `path`.
    pub(in crate::app) fn sessions_at(&self, path: &std::path::Path) -> Vec<SessionKey> {
        (self.hosting.table().iter())
            .filter(|session| session.directory.starts_with(path))
            .map(|session| session.key)
            .collect()
    }

    /// A review of the session scope opened in the project at `root`: its sessions have been
    /// reviewed (ADR 0122).
    pub(in crate::app) fn session_review_opened(&mut self, root: &std::path::Path) {
        let Some(worker) = &self.sessions else {
            return;
        };
        for session in self.hosting.table().iter() {
            if session.root.as_deref() == Some(root) {
                worker.send(Job::ReviewOpened(session.key));
            }
        }
    }

    /// The trusted root of the project at `root`, if a buffer of that project is open and
    /// the project is trusted.
    fn trusted_root(&self, root: &std::path::Path) -> Option<(ProjectId, TrustedRoot)> {
        let id = self.open_project_at(root)?;
        Some((id, TrustedRoot::of(&self.editor, id)?))
    }

    /// Stops the looks of projects no longer trusted: git runs no more for them (ADR 0122).
    pub(in crate::app) fn revoke_untrusted_looks(&mut self) {
        let editor = &self.editor;
        self.watch.looks.running.retain(|look| {
            let kept = editor.project_trusted(look.project);
            if !kept {
                look.root.revoke();
            }
            kept
        });
    }
}

/// Whether a tiled window of `editor` shows `buffer`.
fn shown(editor: &oso_core::editor::Editor, buffer: BufferId) -> bool {
    // A prompt's window shows the minibuffer, never a terminal.
    editor.windows().any(|window| window.buffer() == buffer)
}
