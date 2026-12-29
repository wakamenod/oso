//! `space-delete` and `spaces-delete-closed` (ADR 0275, section 7, steps 8a and 8b): the plan of
//! deleting closed spaces, read on a thread apart and shown in `*delete: spaces*`, withheld from
//! the agent channel; its one question; then the move of each directory aside, on a thread
//! apart, and only once it is done, the forgetting of the space's record, its pull requests and
//! its archived sessions.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::time::SystemTime;

use oso_core::buffer::{BufferId, Mode};
use oso_core::minibuffer::PromptId;

use super::printable;
use crate::app::App;
use crate::sessions::driver::opencode::orders;
use crate::sessions::spaces::delete::disk::{self, Look, Looked, Moved};
use crate::sessions::spaces::delete::{self, Row};
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::spaces::{SpaceId, probe};
use crate::sessions::worker::{Job, SessionKey, SpaceJob};

/// The plan's buffer's name.
const PLAN: &str = "*delete: spaces*";
/// How many days a space has been closed for `spaces-delete-closed` with no prefix argument.
const DEFAULT_DAYS: u32 = 30;
/// A day, in ms.
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// A deletion under way: its plan being read, shown, asked about or carried out.
#[derive(Debug)]
pub(in crate::app) struct Deleting {
    buffer: BufferId,
    rows: Vec<Row>,
    /// What each row's directory is checked against, as the plan read it.
    looks: Vec<Look>,
    /// The day the plan names in `.deleted`, which the move takes.
    today: String,
    /// The question, while it is open.
    asked: Option<PromptId>,
    /// The moves were started.
    running: bool,
}

impl App {
    /// `space-delete`: the plan of deleting the closed space called `name`.
    pub(super) fn space_delete(&mut self, name: &str) {
        match self.watch.spaces().archived_named(name) {
            Some(at) => self.space_delete_at(at),
            None => self
                .editor
                .message(format!("No closed space {}", printable(name))),
        }
    }

    /// `D` on a closed space's row of `*Spaces*`, and `space-delete`: the plan of deleting
    /// space `at`, unless it is refused.
    pub(in crate::app) fn space_delete_at(&mut self, at: usize) {
        if let Some(why) = self.delete_refusal(at) {
            return self.editor.message(why);
        }
        self.show_delete_plan_of(&[at]);
    }

    /// `spaces-delete-closed`: the plan of deleting every closed space closed `days` or more
    /// ago, 30 by default, but the permanent ones. One refused is listed as kept, with why.
    pub(super) fn spaces_delete_closed(&mut self, days: Option<u32>) {
        let days = days.unwrap_or(DEFAULT_DAYS);
        let before = now_ms().saturating_sub(u64::from(days).saturating_mul(DAY_MS));
        let spaces = self.watch.spaces();
        let old: Vec<usize> = (0..spaces.iter().count())
            .filter(|&at| {
                spaces
                    .get(at)
                    .is_some_and(|s| !s.is_open() && !s.stored.permanent)
            })
            .filter(|&at| spaces.stored(at).is_some_and(|s| s.changed <= before))
            .collect();
        if old.is_empty() {
            let days = if days == 1 {
                "1 day".to_owned()
            } else {
                format!("{days} days")
            };
            return self.editor.message(format!(
                "No space has been closed {days} or more, but permanent ones"
            ));
        }
        self.show_delete_plan_of(&old);
    }

    /// Shows the plan of deleting spaces `ats`, closed, each one's disk read on a thread apart;
    /// one refused is listed as kept, with why.
    fn show_delete_plan_of(&mut self, ats: &[usize]) {
        if (self.hosting.spaces.delete.as_ref()).is_some_and(|d| d.running) {
            return (self.editor).message("A deletion is under way: wait for it to end".to_owned());
        }
        let today = disk::today(SystemTime::now());
        let state = self.hosting.directory.clone();
        let (mut rows, mut looks) = (Vec::new(), Vec::new());
        for &at in ats {
            let Some(stored) = self.watch.spaces().stored(at) else {
                continue;
            };
            let refused = self.delete_refusal(at).map(|why| Looked {
                place: disk::Place::Kept(why),
                handoff: false,
                instructions: Ok(0),
            });
            let look = Look {
                directory: stored.directory.clone(),
                identity: stored.directory_identity,
                instructions: (state.as_deref())
                    .map(|state| probe::instructions_path(state, stored.id.as_str())),
                orders: (state.as_deref())
                    .map(|state| orders::directory(state, stored.id.as_str())),
            };
            if refused.is_none() {
                self.send_space_job(SpaceJob::LookAside {
                    id: stored.id.clone(),
                    look: look.clone(),
                    today: today.clone(),
                });
            }
            rows.push(Row {
                id: stored.id.clone(),
                label: self.space_label(at),
                issue: stored.issue.clone(),
                changed: stored.changed,
                looked: refused,
                done: None,
            });
            looks.push(look);
        }
        let last = self.hosting.spaces.delete.take().map(|last| last.buffer);
        let kept = last.filter(|&b| self.editor.buffer(b).is_some_and(|b| b.is_internal()));
        let buffer = kept.unwrap_or_else(|| {
            let buffer = self.editor.add_internal_buffer(PLAN, Mode::SpaceDelete);
            self.editor.set_wraps(buffer, false);
            buffer
        });
        if let Some(plan) = self.editor.buffer_mut(buffer) {
            plan.withhold_from_agents();
        }
        self.hosting.spaces.delete = Some(Deleting {
            buffer,
            rows,
            looks,
            today,
            asked: None,
            running: false,
        });
        self.show_delete_plan();
        self.editor.show(buffer);
    }

    /// Why space `at` may not be deleted: open, holding a worktree, or with a session not
    /// archived or still open.
    fn delete_refusal(&self, at: usize) -> Option<String> {
        let space = self.watch.spaces().get(at)?;
        let unsettled = (self.hosting.table().iter())
            .filter(|s| self.space_of_session(s) == Some(at))
            .filter(|s| !s.archived || s.runs() || s.buffer.is_some())
            .count();
        let worktrees = space.stored.worktrees.len();
        delete::refusal(&self.space_label(at), space.is_open(), worktrees, unsettled)
    }

    /// `x` or `y` in the plan: its one question, once every row was read.
    pub(super) fn delete_go(&mut self) {
        let Some(deleting) = &self.hosting.spaces.delete else {
            return self.editor.message("No deletion to carry out".to_owned());
        };
        if deleting.running {
            return self.editor.message("It is under way".to_owned());
        }
        if deleting.rows.iter().any(|row| row.looked.is_none()) {
            return self
                .editor
                .message("The plan is still being read".to_owned());
        }
        let Some(question) = delete::question(&deleting.rows) else {
            return self
                .editor
                .message("Nothing here can be deleted".to_owned());
        };
        match self.ask_confirm(question) {
            Ok(prompt) => {
                if let Some(deleting) = self.hosting.spaces.delete.as_mut() {
                    deleting.asked = Some(prompt);
                }
            }
            Err(e) => self.editor.error(e.to_string()),
        }
    }

    /// `y` to the question: each space the plan deletes is checked again, and its directory
    /// moved aside on a thread apart. Whether it was asked.
    pub(super) fn delete_confirmed(&mut self) -> bool {
        let Some(deleting) = self.hosting.spaces.delete.as_mut() else {
            return false;
        };
        if deleting.asked.take().is_none() {
            return false;
        }
        deleting.running = true;
        let moves: Vec<(SpaceId, Look)> = (deleting.rows.iter().zip(&deleting.looks))
            .filter(|(row, _)| row.deletes())
            .map(|(row, look)| (row.id.clone(), look.clone()))
            .collect();
        let today = deleting.today.clone();
        for (id, look) in moves {
            let refused = match self.watch.spaces().find(&id) {
                Some(at) => self.delete_refusal(at),
                None => Some("the space is gone".to_owned()),
            };
            match refused {
                Some(why) => self.aside_moved(&id, Err(why)),
                None => self.send_space_job(SpaceJob::MoveAside {
                    id,
                    look,
                    today: today.clone(),
                }),
            }
        }
        self.show_delete_plan();
        true
    }

    /// What the disk showed of space `id`'s deletion, for its row of the plan.
    pub(in crate::app) fn aside_looked(&mut self, id: &SpaceId, looked: Looked) {
        let Some(deleting) = self.hosting.spaces.delete.as_mut() else {
            return;
        };
        if let Some(row) = deleting.rows.iter_mut().find(|row| row.id == *id) {
            row.looked = Some(looked);
        }
        self.show_delete_plan();
    }

    /// What the move of space `id`'s directory did: once it is aside, or was gone, the space,
    /// its pull requests and its archived sessions are forgotten.
    pub(in crate::app) fn aside_moved(&mut self, id: &SpaceId, moved: Result<Moved, String>) {
        let at = self.watch.spaces().find(id);
        let mut moved = moved;
        if let (Ok(_), Some(at)) = (&moved, at) {
            let sessions: Vec<SessionKey> = (self.hosting.table().iter())
                .filter(|s| self.space_of_session(s) == Some(at))
                .map(|s| s.key)
                .collect();
            if self.watch.spaces_mut().delete(at, now_ms()).is_none() {
                moved = Err("it is open or in front again".to_owned());
            } else {
                self.watch.pulls_mut().forget_space(id);
                for key in sessions {
                    self.forget_started_session(key);
                }
                self.sessions_touched();
            }
        }
        let Some(deleting) = self.hosting.spaces.delete.as_mut() else {
            return;
        };
        if let Some(row) = deleting.rows.iter_mut().find(|row| row.id == *id) {
            row.done = Some(moved);
        }
        let moving = deleting.rows.iter().filter(|row| row.deletes());
        if moving.clone().all(|row| row.done.is_some()) {
            deleting.running = false;
            let deleted = moving.filter(|row| matches!(row.done, Some(Ok(_)))).count();
            let said = match deleted {
                1 => "1 space deleted: its directory is in .deleted".to_owned(),
                n => format!("{n} spaces deleted: their directories are in .deleted"),
            };
            self.editor.message(said);
        }
        self.show_delete_plan();
    }

    /// After the space requests of an event: a question that closed with no answer, by `C-g`
    /// or `n`, is forgotten.
    pub(super) fn forget_unanswered_delete(&mut self) {
        let prompts = self.editor.prompts();
        if let Some(deleting) = self.hosting.spaces.delete.as_mut()
            && let Some(prompt) = deleting.asked
            && !prompts.iter().any(|p| p.id() == prompt)
        {
            deleting.asked = None;
        }
    }

    /// Drops the question of the plan, as another `space-confirm` question is asked.
    pub(super) fn forget_delete_asked(&mut self) {
        if let Some(deleting) = self.hosting.spaces.delete.as_mut() {
            deleting.asked = None;
        }
    }

    /// Writes the plan into its buffer.
    fn show_delete_plan(&mut self) {
        let Some(deleting) = &self.hosting.spaces.delete else {
            return;
        };
        let text = delete::text(&deleting.rows, now_ms());
        let buffer = deleting.buffer;
        self.editor.set_internal_text(buffer, &text);
        self.request_redraw();
    }

    /// Hands `job` to the sessions worker.
    fn send_space_job(&self, job: SpaceJob) {
        if let Some(worker) = &self.sessions {
            worker.send(Job::Space(job));
        }
    }
}
