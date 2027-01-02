//! How a native session ends (ADR 0165): stopped, failed with the end of its standard error
//! shown, archived when its buffer is killed, as a terminal's is (ADR 0121, Q3), and its
//! process group killed as oso exits.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - A session interrupted with a signal, or stopped while idle to change its mode (part 3b)
//!   or to be given a repository added to its space (ADR 0176, part O-2), ends as asked, and
//!   resumes at once, as a resume does (step 2c), in the mode it was in or
//!   is changed to; its queue waits as the interrupt left it.
//! - One stopped to turn Remote Control on or off resumes so too, with leave to connect if it is
//!   turned on (ADR 0181, `remote`).
//! - A session never given a message left Claude Code no conversation, and `--resume` of it
//!   fails ("No conversation found", a probe of 2026-11-22; step 2). It is forgotten, its line
//!   dropped from the record, when it ends cleanly with nothing in its composer or queue, when
//!   its buffer is killed, and at oso's exit. Ended any other way, or by oso for a reason it says,
//!   it stays, stopped or failed,
//!   with what it said and what the person wrote; its resume says it has no conversation.

use super::interrupting::SIGNALS;
use super::note::NativeState;
use super::{MAX_ERR_SHOWN, Native, draw, remote};
use crate::app::App;
use crate::app::sessions::hosting::now_ms;
use crate::app::sessions::hosting::resume::How;
use crate::app::sessions::hosting::unsent;
use crate::sessions::identity::SessionId;
use crate::sessions::native::interrupt::Interrupt;
use crate::sessions::native::remote::Remote;
use crate::sessions::start::connect::Connect;
use crate::sessions::state::Exit;
use crate::sessions::stream::Failed;
use crate::sessions::worker::{Job, SessionKey};

impl super::NativeSessions {
    /// Where the person may hold a draft of native session `key`'s: its composer, once made.
    /// None for a session that is not native.
    pub(in crate::app::sessions::hosting) fn draft_buffer(
        &self,
        key: SessionKey,
    ) -> Option<Option<oso_core::buffer::BufferId>> {
        Some(self.map.get(&key)?.composing.buffer)
    }

    /// What waits to be sent to native session `key`: its composer, once made, and its queue's text.
    pub(in crate::app::sessions::hosting) fn unsent(
        &self,
        key: SessionKey,
    ) -> (Option<oso_core::buffer::BufferId>, Option<String>) {
        let native = self.map.get(&key);
        let queue = native.map(|native| unsent::waiting(native.composing.queue()));
        (native.and_then(|native| native.composing.buffer), queue)
    }
}

impl App {
    /// Native session `key`'s process ended with `status`: it is stopped, or failed with the end
    /// of what it wrote on standard error shown; given no message, it may be forgotten.
    pub(super) fn native_ended(&mut self, key: SessionKey, status: Option<i32>, stderr: &str) {
        // Its bridge asks nothing any more.
        self.drop_permissions_of(key);
        let held = self.native_resume_held(key);
        let for_dir = self.stopped_for_dir(key);
        self.note_cut(key);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if self.hosting.table.get(key).is_none() {
            native.ended = Some((status, stderr.to_owned()));
            // No switch goes on for a session the table does not hold (part 4d).
            self.hosting.natives.switches.over(key);
            return;
        }
        // A stream that ended with its process not reaped, as when its reader failed, ends
        // that process's group now: no writer of the conversation goes on unseen (part 4d).
        let stream = native.stream.take();
        let failed = stream.as_ref().and_then(|stream| stream.failed());
        let unreaped = stream.is_some_and(|stream| stream.kill_unreaped());
        // Ended for a switch to the TUI (part 4d): stopped, as oso ended it, and resumes not.
        let switching = self.hosting.natives.switches.ending(key).is_some();
        // A stop made meanwhile, at the person's `k` or a space's close or a worktree's removal,
        // gives the switch up: no TUI starts where it was called off.
        let stopped = self.watch.take_hung_up(key);
        let hung_up = stopped || switching;
        // Interrupted with a signal, or stopped to resume in another mode (part 3b), it ended
        // as asked, and resumes (step 2c): unless the person stopped it, or a resume is held.
        native.control_gone();
        let by_oso = (native.opencode.as_ref()).is_some_and(|opencode| opencode.failed());
        let said = ended_rows(&mut self.editor, native, failed);
        self.hosting.natives.permissions.plugins.forget(key);
        // Only its process's end clears Remote Control's mark (ADR 0181), and what it was stopped
        // for holds for this end alone.
        let marked = native.remote.marked();
        native.remote = Remote::default();
        let off = native.remote_control.off();
        let respawns_for_remote = native.remote_control.respawns();
        let connect = native.remote_control.ended();
        let interrupted =
            std::mem::replace(&mut native.interrupt, Interrupt::new(SIGNALS)).resumes();
        let again = interrupted || native.mode.respawns() || for_dir || respawns_for_remote;
        let resumes = again && native.spoke && !hung_up && !held;
        // Ended other than to resume at once: its conversation may go on elsewhere (part 5b).
        native.may_have_gone_on = !resumes;
        // A switch it was stopped for that does not resume is over, and says so.
        if native.mode.ended(resumes) {
            let change = (native.rows).note("The mode did not change: claude did not resume.");
            draw(&mut self.editor, native, [change]);
        }
        let buffer = native.buffer;
        if !resumes {
            self.adding_over(key);
        }
        if marked {
            self.remote_ended(key, resumes, off);
        } else if connect.is_some() && !resumes {
            self.remote_stays_off(key, "claude did not resume");
        }
        // Before the composer is looked at: what was being sent goes back there.
        self.sending_ended(key);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let status = if hung_up || resumes { Some(0) } else { status };
        let unspoken = !native.spoke && !by_oso && native.composing.queued() == 0;
        // A clean end with nothing said or written: nothing is left to keep.
        if unspoken && status == Some(0) && self.composer_empty(key) {
            self.replaced_orchestrator_ended(key, true);
            return self.forget_unspoken_native(key);
        }
        // No turn runs any more, and what is queued waits for the person; or, as it resumes,
        // waits as the interrupt left it.
        match resumes {
            true => self.composer_idle(key),
            false => self.composer_ended(key),
        }
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if status != Some(0) && !said {
            failed_rows(&mut self.editor, native, status, stderr);
        }
        let working = self.runs_no_more(buffer);
        let Some(exit) = self.hosting.table.ended(key, status, now_ms()) else {
            return;
        };
        self.set_native_state(key, state_of(exit));
        self.native_exited(key, exit, status);
        self.remember_sessions();
        if switching {
            return self.native_ended_for_tui(key, unreaped || held || stopped);
        }
        if resumes {
            return self.resume_at_once(key, connect);
        }
        self.native_ended_short(key, working, hung_up || again);
        self.replaced_orchestrator_ended(key, status.is_some());
    }

    /// The process behind `buffer` is over: whether background work of its ran, as its stream listed it last.
    fn runs_no_more(&mut self, buffer: oso_core::buffer::BufferId) -> bool {
        let working = (self.editor.background_sessions()).any(|id| id == buffer);
        self.editor.set_running(buffer, false);
        working
    }

    /// Tells the sessions worker native session `key` exited as `exit`, with `status`: a
    /// worker's failure, not the person's stop nor a resume, wakes its orchestrator (ADR 0302).
    fn native_exited(&mut self, key: SessionKey, exit: Exit, status: Option<i32>) {
        let failed = matches!(exit, Exit::Failed);
        if let Some(worker) = &self.sessions {
            worker.send(Job::Exited(key, exit));
        }
        self.wake_on_process_end(key, failed, status);
    }

    /// Whether a resume of native session `key` that would start of itself is held now: the
    /// person is asked whether to stop it, oso waits to quit or a restart is under way, the
    /// replacement of an orchestrator waits for its end, or its conversation moved to an id oso
    /// does not follow. A restart that waits (part 4b) holds none: it waits for the resume, so
    /// that a session that ran is one the restart carries as running.
    pub(in crate::app::sessions::hosting) fn native_resume_held(&self, key: SessionKey) -> bool {
        self.watch.stop_asked(key)
            || self.editor.quit_when_idle()
            || self.restart_holds()
            || self.hosting.spaces.replacing.contains_key(&key)
            || self.hosting.natives.moved(key)
    }

    /// Native session `key`, interrupted with a signal or stopped to change its mode, ended: it
    /// resumes, in its buffer, as a resume does, under the trust judged now; or stays stopped,
    /// saying why.
    fn resume_at_once(&mut self, key: SessionKey, connect: Option<Connect>) {
        // Its turn goes on: its to-do list stays (part 3e).
        self.keep_todo(key, true);
        let connects = connect.is_some();
        let how = How {
            connect,
            ..How::BY_CLAIM
        };
        let resumed = self.resume_hosted_with(key, false, how);
        self.keep_todo(key, false);
        let Err(why) = resumed else {
            return;
        };
        self.composer_ended(key);
        self.adding_over(key);
        self.native_resume_failed(key, &why);
        if connects {
            self.remote_stays_off(key, "claude did not resume");
        }
        // A switch it was stopped for is over (part 3b).
        if let Some(native) = self.hosting.natives.map.get_mut(&key)
            && native.mode.respawns()
        {
            native.mode.gave_up();
            let change = native.rows.note("The mode did not change.");
            draw(&mut self.editor, native, [change]);
        }
    }

    /// Native session `key` ended cleanly before it was given a message: the session and its
    /// buffers go.
    fn forget_unspoken_native(&mut self, key: SessionKey) {
        let name = (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone());
        if let Some(native) = self.hosting.natives.map.remove(&key) {
            self.kill_native_buffers(&native);
        }
        // An orchestrator's place goes back to the one before it (ADR 0176).
        self.unspoken_orchestrator_forgotten(key);
        self.forget_started_session(key);
        self.editor.message(format!(
            "Session {name} ended before it was given a message: nothing is left to resume"
        ));
    }

    /// Kills `native`'s transcript and composer, as its session goes.
    pub(super) fn kill_native_buffers(&mut self, native: &Native) {
        if let Some(draft) = native.composing.buffer {
            self.editor.kill_buffer(draft);
        }
        // Their commands end with them (ADR 0374).
        for id in native.composing.command_buffers() {
            self.editor.remove_internal_buffer(id);
        }
        // An internal buffer no kill takes away.
        for id in [native.line, native.questions].into_iter().flatten() {
            self.editor.remove_internal_buffer(id);
        }
        if let Some(strip) = native.todo.buffer {
            self.editor.remove_internal_buffer(strip);
        }
        self.side_sweep();
        self.editor.kill_buffer(native.buffer);
    }

    /// After each event: a native session whose buffer was killed is stopped and archived, or
    /// forgotten given no message, a queue that may go does, an empty composer is not modified,
    /// the replies whole since are highlighted (part 2g), results in view are laid out again, a
    /// turn that ended out of sight is recapped (part 3f), and what a restart left stopped is said.
    pub(in crate::app) fn sync_native_sessions(&mut self) {
        self.sync_sessions_socket();
        self.sync_reports();
        self.sync_ran();
        self.sync_opencode();
        self.sweep_killed_natives();
        self.sweep_aside();
        // Before the queue: a resume with a repository added goes once its session is idle.
        self.sweep_adding_dirs();
        // Before the queue: one turned off ends once its turn is over.
        self.sweep_remote_off();
        // After the sweep: no message goes to a session whose buffer was just killed.
        self.send_waiting_queues();
        // After the person's: another agent's message to a worker (ADR 0370).
        self.send_waiting_letters();
        // After the person's: a worker's end wakes its orchestrator (ADR 0302).
        self.send_waiting_wakes();
        // After the wakes: an end whose wake went is told, and its host is told so.
        self.tell_told_ends();
        // After the queue: what it took leaves no composer modified that holds nothing.
        self.settle_empty_composers();
        self.sync_slash_commands();
        self.sync_remote_question();
        // Before the replies are asked for: those a slice of earlier turns drew wait last.
        self.sync_native_earlier();
        // After the sweep: nothing is opened for a session that is gone.
        self.sync_reply_markdown();
        self.sync_todo_strips();
        self.sync_native_signs();
        self.sync_native_widths();
        // After the widths: the queue's rows are cut to the width they are drawn for.
        self.sync_queue_looks();
        self.sync_composer_commands();
        self.sync_recaps();
        self.sync_restart_resumes();
    }

    /// Stops and archives each native session whose buffer was killed; one given no message is
    /// forgotten, as it has nothing to keep.
    fn sweep_killed_natives(&mut self) {
        let editor = &self.editor;
        let gone: Vec<SessionKey> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| editor.buffer(native.buffer).is_none())
            .map(|(key, _)| *key)
            .collect();
        if gone.is_empty() {
            return;
        }
        let mut buffers = Vec::new();
        for key in gone {
            self.drop_permissions_of(key);
            self.hosting.starting.remove(&key);
            // A switch to the TUI is over with it (part 4d).
            self.hosting.natives.switches.over(key);
            let Some(mut native) = self.hosting.natives.map.remove(&key) else {
                continue;
            };
            // Marked until its process ended (ADR 0181).
            if native.remote.marked() && native.stream.is_some() {
                self.hosting.natives.remotes.ending.insert(key);
            }
            remote::stop(&mut native);
            self.kill_native_buffers(&native);
            if native.spoke {
                buffers.push(native.buffer);
            } else {
                self.watch.take_hung_up(key);
                self.forget_started_session(key);
            }
        }
        self.archive_killed_sessions(&buffers);
    }

    /// Stops native session `key`'s process, as the session list's stop does. Whether it ran.
    pub(in crate::app) fn hang_up_native(&mut self, key: SessionKey) -> bool {
        let running = (self.hosting.natives.map.get_mut(&key)).filter(|n| n.stream.is_some());
        let Some(native) = running else {
            return false;
        };
        remote::stop(native);
        true
    }

    /// As oso exits: every native session's process group is killed, as nothing else would
    /// end it, but those a restart carries or lets their hosts keep; and the record keeps none
    /// given no message. A turn on opencode is stopped first, which waits at most 1 s
    /// (`stop_turns_for_exit`).
    pub(in crate::app) fn kill_native_sessions(&mut self) {
        let left_out = self.natives_left_out();
        // As a restart starts, the new instance is to read a record without them. As it exits,
        // the record has none of them, and this instance's spaces are not to bring one back.
        if !left_out.is_empty() {
            match self.restart_carries_natives() {
                false => self.write_natives_again(),
                true => self.watch.spaces_mut().drop_orchestrators(&left_out),
            }
        }
        self.stop_turns_for_exit();
        let mut unspoken = Vec::new();
        for (key, native) in &mut self.hosting.natives.map {
            // One handed over runs on in the new instance, which reads it, as does every one
            // while a restart that carries them starts (ADR 0281).
            if self.hosting.natives.going.lets_go(*key) {
                continue;
            }
            // One left to its host runs on there, for the new instance to attach (ADR 0312,
            // step 5).
            if self.hosting.natives.going.detaches(*key) {
                if let Some(stream) = &native.stream {
                    stream.detach();
                }
                continue;
            }
            // Nothing resumes as oso exits. Told as far as it is still read (ADR 0181).
            remote::tell_off(native);
            native.control_gone();
            native.interrupt = Interrupt::new(SIGNALS);
            if let Some(stream) = native.stream.take() {
                stream.kill();
            }
            if !native.spoke {
                unspoken.push(*key);
            }
        }
        for key in unspoken {
            // A space's place goes back to the orchestrator before it (ADR 0176); but the new
            // instance of a restart has the spaces now, with one whose draft it was given.
            if !self.restart_carries_natives() {
                self.unspoken_orchestrator_forgotten(key);
            }
            self.forget_started_session(key);
        }
    }

    /// The native sessions the record leaves out, as a restart starts and while it goes on: each
    /// was given no message and has nothing written for one, so this instance's exit forgets it,
    /// after the new one has read the record. They run on here, for a restart that stays.
    pub(in crate::app) fn natives_left_out(&self) -> Vec<SessionId> {
        let natives = &self.hosting.natives;
        (natives.map.iter())
            .filter(|(key, native)| {
                (self.restart_carries_natives() || natives.going.lets_go(**key))
                    && !native.spoke
                    && native.composing.queued() == 0
                    && self.composer_empty(**key)
            })
            .filter_map(|(key, _)| self.hosting.table.get(*key))
            .map(|session| session.id.clone())
            .collect()
    }

    /// Has the sessions and the spaces written with the next event, as who is left out changed.
    pub(super) fn write_natives_again(&mut self) {
        self.hosting.unsaved = true;
        self.watch.spaces_mut().write_again();
    }

    /// Whether native session `key` was given a message, or had its conversation already.
    pub(in crate::app::sessions::hosting) fn native_spoke(&self, key: SessionKey) -> bool {
        (self.hosting.natives.map.get(&key)).is_some_and(|native| native.spoke)
    }
}

/// Draws in `native`'s rows that its process is over: what it ran ends with it, which no result says,
/// and why its stream ended it, `failed`, if it did. Whether its transcript says why already, as oso
/// ended it on opencode.
fn ended_rows(
    editor: &mut oso_core::editor::Editor,
    native: &mut Native,
    failed: Option<Failed>,
) -> bool {
    let closed = native.rows.process_ended();
    draw(editor, native, closed);
    if let Some(why) = failed {
        let change = native.rows.note(super::opencode::failed(why));
        draw(editor, native, [change]);
    }
    let opencode = native.opencode.take();
    failed.is_some() || opencode.is_some_and(|opencode| opencode.ended())
}

/// What its buffer shows of a process that ended as `exit`.
fn state_of(exit: Exit) -> NativeState {
    match exit {
        Exit::Stopped => NativeState::Stopped,
        Exit::Failed => NativeState::Failed,
    }
}

/// Draws in `native`'s rows how its process failed, with `status`, and the end of what it wrote
/// on standard error, `stderr`.
fn failed_rows(
    editor: &mut oso_core::editor::Editor,
    native: &mut Native,
    status: Option<i32>,
    stderr: &str,
) {
    let end = stderr.trim();
    let end = &end[end.floor_char_boundary(end.len().saturating_sub(MAX_ERR_SHOWN))..];
    let program = native.driver.name();
    let said = match status {
        Some(code) => format!("{program} exited with status {code}"),
        None => format!("{program} ended by a signal"),
    };
    let mut changes = vec![native.rows.note(&said)];
    if !end.is_empty() {
        let said = format!("{program}'s standard error:\n{end}");
        changes.push(native.rows.note(&said));
    }
    draw(editor, native, changes);
}
