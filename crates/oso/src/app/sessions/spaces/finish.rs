//! `space-finish` (ADR 0275, section 4): the plan of a space's finish, read on the worktree
//! jobs' threads, each of the space's repositories listed as the person's `*Worktrees*` is,
//! with its fetch, and judged by `sessions::spaces::finish` with what the UI thread holds; shown
//! in `*finish: SPACE*`, withheld from the agent channel; and its one question. `run` carries
//! it out once the person says `y`.
//!
//! Must not depend on: key presses or how a frame is drawn.

mod agent;
mod run;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use oso_core::buffer::{BufferId, Mode};
use oso_core::project::ProjectId;

use super::printable;
use crate::app::App;
use crate::app::sessions::worktrees::settled;
use crate::sessions::list::NO_SPACE;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::finish::{self, Plan, Running, Sessions};
use crate::sessions::spaces::stored::same;
use crate::sessions::worker::SessionKey;
use crate::sessions::worktree::checks::Looked;
use crate::sessions::worktree::jobs::Report;

/// A finish under way: its plan being read, shown, asked about or carried out.
#[derive(Debug)]
pub(in crate::app) struct Finishing {
    space: SpaceId,
    buffer: BufferId,
    /// The listings of the space's repositories, each with its stop, and whether it ended.
    listings: Vec<Listing>,
    /// What the listings found of the worktrees the space's record holds.
    looked: Vec<(Looked, ProjectId)>,
    /// Why a repository of the space could not be listed, for each that could not.
    unread: Vec<String>,
    plan: Option<Plan>,
    /// The busy sessions the plan stops, as the question names them.
    busy: Vec<SessionKey>,
    /// The worktrees whose row the person's `m` turned, kept as the plan is read again.
    marks: Vec<PathBuf>,
    phase: run::Phase,
    /// The agent's `space_finish` this plan is the request of, while it waits (`agent`).
    agent: Option<agent::AgentAsk>,
}

/// A listing of one of the space's repositories.
#[derive(Debug)]
struct Listing {
    token: u64,
    stop: Arc<AtomicBool>,
    project: ProjectId,
    ended: bool,
}

/// The plan's buffer's name for space `name`.
fn plan_name(name: &str) -> String {
    format!("*finish: {}*", printable(name))
}

impl Finishing {
    /// The space this finish is of.
    pub(in crate::app) fn space(&self) -> &SpaceId {
        &self.space
    }
}

impl App {
    /// `space-finish`: the plan of the open space of this name, else of the space in front, is
    /// read and shown. A permanent space is not finished; a finish that runs is not read again.
    pub(super) fn space_finish(&mut self, name: Option<&str>) {
        let spaces = self.watch.spaces();
        let at = match name {
            Some(name) => spaces.open_named(name).ok(),
            None => spaces.current(),
        };
        match at {
            Some(at) => self.space_finish_at(at),
            None => self.editor.message("No open space to finish".to_owned()),
        }
    }

    /// The plan of open space `at`'s finish is read and shown, `F` on its row of `*Spaces*`
    /// (ADR 0275). The marks of its last plan are kept.
    pub(in crate::app) fn space_finish_at(&mut self, at: usize) {
        let Some(space) = self.watch.spaces().get(at).filter(|s| s.is_open()) else {
            return self.editor.message("No open space to finish".to_owned());
        };
        let (id, permanent) = (space.id().clone(), space.stored.permanent);
        let label = self.space_label(at);
        if permanent {
            return self.editor.message(format!(
                "Space {} is permanent: it is not finished; sessions-tidy (C-c a T) tidies its sessions",
                printable(&label)
            ));
        }
        if self.finish_runs() {
            return self
                .editor
                .message("A finish is under way: wait for it to end".to_owned());
        }
        let last = (self.hosting.spaces.finish.take()).filter(|finishing| finishing.space == id);
        if let Some(last) = &last {
            stop_listings(&last.listings);
        }
        let marks = last
            .as_ref()
            .map(|last| last.marks.clone())
            .unwrap_or_default();
        let kept = (last.map(|last| last.buffer))
            .filter(|&buffer| self.editor.buffer(buffer).is_some_and(|b| b.is_internal()));
        let buffer = kept.unwrap_or_else(|| {
            let buffer = (self.editor).add_internal_buffer(plan_name(&label), Mode::SpaceFinish);
            self.editor.set_wraps(buffer, false);
            buffer
        });
        if let Some(plan) = self.editor.buffer_mut(buffer) {
            plan.withhold_from_agents();
        }
        self.hosting.spaces.finish = Some(Finishing {
            space: id,
            buffer,
            listings: Vec::new(),
            looked: Vec::new(),
            unread: Vec::new(),
            plan: None,
            busy: Vec::new(),
            marks,
            phase: run::Phase::Reading,
            agent: None,
        });
        self.read_finish(at, &label);
        self.editor.show(buffer);
    }

    /// `g` in the plan: it is read again, unless it is being carried out.
    pub(super) fn refresh_finish(&mut self) {
        let Some(finishing) = &self.hosting.spaces.finish else {
            return self.editor.message("No finish to read again".to_owned());
        };
        let Some(at) = self.watch.spaces().find(&finishing.space) else {
            return self.editor.message("That space is gone".to_owned());
        };
        let name = self.space_label(at);
        self.space_finish(Some(&name));
    }

    /// `m` in the plan: the worktree on line `line` is marked removed, or kept, if its row may
    /// be marked; the plan is shown again, point on the same line.
    pub(super) fn mark_finish(&mut self, line: usize) {
        let Some(finishing) = self.hosting.spaces.finish.as_mut() else {
            return self.editor.message("No finish to mark".to_owned());
        };
        if !matches!(finishing.phase, run::Phase::Ready) {
            return self
                .editor
                .message("The plan is being read or carried out".to_owned());
        }
        let Some(plan) = finishing.plan.as_mut() else {
            return;
        };
        let Some(row) = plan.row_at(line).and_then(|at| plan.rows.get_mut(at)) else {
            return self.editor.message("m marks a worktree's row".to_owned());
        };
        if !row.mark() {
            return self
                .editor
                .message("That worktree is kept whatever is marked".to_owned());
        }
        let said = if row.removes() {
            "Marked: it is removed, its branch kept"
        } else {
            "Unmarked: it is kept"
        };
        let path = row.path.clone();
        match finishing.marks.iter().position(|marked| *marked == path) {
            Some(at) => {
                finishing.marks.remove(at);
            }
            None => finishing.marks.push(path),
        }
        let (buffer, text) = (finishing.buffer, plan.text());
        self.editor.set_internal_text(buffer, &text);
        if self.editor.window().buffer() == buffer {
            let (window, shown) = self.editor.current_mut();
            let rows = shown.text().line_count();
            let offset = shown.text().line_start(line.min(rows.saturating_sub(1)));
            window.selections = oso_core::selection::SelectionSet::new(offset);
            self.editor.follow_cursor();
        }
        self.editor.message(said.to_owned());
        self.request_redraw();
    }

    /// Whether a finish is being carried out.
    pub(in crate::app) fn finish_runs(&self) -> bool {
        (self.hosting.spaces.finish.as_ref()).is_some_and(|f| f.phase.runs())
    }

    /// Starts a listing of each repository of space `at`, labelled `label`: those not trusted
    /// leave their worktrees unread, with why.
    fn read_finish(&mut self, at: usize, label: &str) {
        let Some(stored) = self.watch.spaces().stored(at) else {
            return;
        };
        let roots: Vec<PathBuf> = (stored.members.iter()).map(|m| m.root.clone()).collect();
        let mut listings = Vec::new();
        let mut unread = Vec::new();
        for root in roots {
            let trust = (self.trusted_project_of(&root))
                .ok_or_else(|| "its repository is not trusted: trust-project first".to_owned())
                .and_then(|project| Ok((project, self.trust_for(project)?)));
            match trust {
                Ok((project, trust)) => {
                    let token = self.worktree_token();
                    let stop = Arc::new(AtomicBool::new(false));
                    let snapshot = self.worktree_snapshot();
                    (self.worktree_jobs()).list_for_finish(
                        token,
                        trust,
                        snapshot,
                        Arc::clone(&stop),
                    );
                    listings.push(Listing {
                        token,
                        stop,
                        project,
                        ended: false,
                    });
                }
                Err(why) => {
                    unread.push(format!("{}: {why}", printable(&root.display().to_string())))
                }
            }
        }
        let Some(finishing) = self.hosting.spaces.finish.as_mut() else {
            return;
        };
        finishing.listings = listings;
        finishing.unread = unread;
        let buffer = finishing.buffer;
        let reading = format!(
            "Finish space {}\n\nReading its worktrees, fetching the main lines if that is due\u{2026}\n",
            printable(label)
        );
        self.editor.set_internal_text(buffer, &reading);
        self.finish_read_if_ended();
    }

    /// Takes the reports of the finish's listings and removals; gives back any other.
    pub(in crate::app) fn finish_report(&mut self, report: Report) -> Option<Report> {
        let Some(finishing) = self.hosting.spaces.finish.as_mut() else {
            return Some(report);
        };
        let listing = |token: &u64| (finishing.listings.iter()).position(|l| l.token == *token);
        match report {
            Report::Listed {
                token,
                result: Err(why),
            } if listing(&token).is_some() => {
                let at = listing(&token).unwrap_or_default();
                finishing.listings[at].ended = true;
                log::info!("space finish: a listing failed: {why}");
                self.finish_read_if_ended();
            }
            Report::Listed { token, .. } if listing(&token).is_some() => {}
            Report::Row { token, looked } if listing(&token).is_some() => {
                let at = listing(&token).unwrap_or_default();
                let project = finishing.listings[at].project;
                finishing.looked.push((*looked, project));
            }
            Report::Merged {
                token,
                path,
                merged,
                ..
            } if listing(&token).is_some() => {
                let row = (finishing.looked.iter_mut()).find(|(l, _)| l.listed.path == path);
                if let Some((looked, _)) = row {
                    looked.merged = Some(merged);
                    looked.gh_pending = None;
                }
            }
            Report::ListEnded { token } if listing(&token).is_some() => {
                let at = listing(&token).unwrap_or_default();
                finishing.listings[at].ended = true;
                self.finish_read_if_ended();
            }
            report => return self.finish_removal_report(report),
        }
        None
    }

    /// Once every listing ended, the plan is judged and shown.
    fn finish_read_if_ended(&mut self) {
        let Some(finishing) = &self.hosting.spaces.finish else {
            return;
        };
        if !matches!(finishing.phase, run::Phase::Reading)
            || finishing.listings.iter().any(|l| !l.ended)
        {
            return;
        }
        let Some(at) = self.watch.spaces().find(&finishing.space) else {
            return;
        };
        let (plan, busy) = self.finish_plan(at);
        let text = plan.text();
        let Some(finishing) = self.hosting.spaces.finish.as_mut() else {
            return;
        };
        finishing.plan = Some(plan);
        finishing.busy = busy;
        finishing.phase = run::Phase::Ready;
        let buffer = finishing.buffer;
        self.editor.set_internal_text(buffer, &text);
        self.request_redraw();
    }

    /// The plan of space `at` from what the listings found and what the UI thread holds now,
    /// with the busy sessions it stops.
    pub(super) fn finish_plan(&self, at: usize) -> (Plan, Vec<SessionKey>) {
        let (mut sessions, busy, shell) = self.finish_sessions(at);
        // Its floating terminals are kept, as ordinary terminals (ADR 0297, Q11).
        sessions.kept_buffers.extend(self.space_floats_kept(at));
        let stopping: Vec<String> = (sessions.busy.iter()).map(|r| r.name.clone()).collect();
        let mut rows = Vec::new();
        let finishing = self.hosting.spaces.finish.as_ref();
        let worktrees = (self.watch.spaces().stored(at)).map_or(&[][..], |s| &s.worktrees[..]);
        for path in worktrees {
            let looked =
                finishing.and_then(|f| f.looked.iter().find(|(l, _)| same(&l.listed.path, path)));
            let unread = finishing.and_then(|f| f.unread.first());
            let row = match (looked, unread) {
                (Some((looked, _)), _) => {
                    let drafts = self.drafts_in(&looked.listed.path);
                    let mut row = finish::row(
                        looked,
                        &self.held_at(&looked.listed.path),
                        &drafts,
                        &stopping,
                    );
                    row.others = self.finish_others(at, path);
                    // A session in it that runs a background shell keeps it, as a removal's
                    // check 4 does, whatever the screen says.
                    if row.removes() && shell.iter().any(|name| looked.shell.contains(name)) {
                        row.verdict = finish::Verdict::Kept {
                            why: "a session in it runs a background shell".to_owned(),
                            markable: false,
                        };
                    }
                    // The person's marks hold while the row may still be marked.
                    if finishing.is_some_and(|f| f.marks.contains(path)) {
                        row.mark();
                    }
                    row
                }
                (None, Some(why)) => finish::unread(path.clone(), why),
                (None, None) => finish::unread(
                    path.clone(),
                    "git does not list it among its repository's worktrees",
                ),
            };
            rows.push(row);
        }
        let plan = Plan {
            name: self.space_label(at),
            rows,
            sessions,
        };
        (plan, busy)
    }

    /// The sessions of space `at` not archived: what the plan says of them, the busy ones it
    /// stops, and those a listing found running a background shell.
    fn finish_sessions(&self, at: usize) -> (Sessions, Vec<SessionKey>, Vec<String>) {
        let shell: Vec<String> = (self.hosting.spaces.finish.iter())
            .flat_map(|f| f.looked.iter())
            .flat_map(|(looked, _)| looked.shell.iter().cloned())
            .collect();
        let mut sessions = Sessions::default();
        let mut busy = Vec::new();
        let ours = (self.hosting.table().iter())
            .filter(|s| !s.archived && self.space_of_session(s) == Some(at));
        for session in ours {
            let name = session.name.clone();
            let drafted = self.holds_draft(session.key);
            if session.runs() {
                let state = self.shown_state(session);
                let kept = if drafted && !settled(Some(state)) {
                    Some("holds a draft")
                } else if shell.contains(&name) {
                    Some("runs a background shell")
                } else {
                    None
                };
                if let Some(kept) = kept {
                    sessions.kept.push(Running {
                        name,
                        state: state.to_string(),
                        kept: Some(kept.to_owned()),
                    });
                    continue;
                }
                if settled(Some(state)) {
                    sessions.idle += 1;
                } else {
                    busy.push(session.key);
                    sessions.busy.push(Running {
                        name: name.clone(),
                        state: state.to_string(),
                        kept: None,
                    });
                }
            } else {
                sessions.stopped += 1;
            }
            sessions.archived.push(name);
            let buffer = session.buffer.and_then(|id| self.editor.buffer(id));
            if let Some(buffer) = buffer {
                if drafted {
                    let why = "draft".to_owned();
                    sessions.kept_buffers.push((buffer.name().to_owned(), why));
                } else {
                    sessions.buffers += 1;
                }
            }
        }
        (sessions, busy, shell)
    }

    /// The sessions in the worktree at `path` that are not of space `at`, each with its space or
    /// `no space`: a finish that removes the worktree ends them too.
    fn finish_others(&self, at: usize, path: &Path) -> Vec<String> {
        (self.hosting.table().iter())
            .filter(|s| !s.archived && s.directory.starts_with(path))
            .filter_map(|s| {
                let of = self.space_of_session(s);
                let place = match of {
                    Some(of) if of == at => return None,
                    Some(of) => format!("space {}", self.space_label(of)),
                    None => NO_SPACE.to_owned(),
                };
                Some(format!("{} ({place})", s.name))
            })
            .collect()
    }

    /// The sessions in the worktree at `path`, of any space, that hold the person's draft.
    fn drafts_in(&self, path: &Path) -> Vec<String> {
        (self.hosting.table().iter())
            .filter(|s| !s.archived && s.directory.starts_with(path))
            .filter(|s| self.holds_draft(s.key))
            .map(|s| s.name.clone())
            .collect()
    }
}

/// Stops `listings` that still run.
fn stop_listings(listings: &[Listing]) {
    for listing in listings.iter().filter(|l| !l.ended) {
        listing.stop.store(true, Ordering::SeqCst);
    }
}
