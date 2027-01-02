//! Saving files and leaving: starting the saves commands asked for, taking in how they
//! ended, the window's close button, the OS's requests to end (ADR 0084), and ending the
//! event loop once saves have finished. An end nobody here agreed to is the OS's, and writes
//! emergency copies (ADR 0062).
//!
//! Must not depend on: key presses or how a frame is drawn. Files are written on the
//! saver's threads, never here; a restart's exit record on its own (ADR 0296).

use std::time::{Duration, Instant};

use oso_core::buffer::{Acted, BufferId};

use super::shell::Loop;
use super::{App, UserEvent};
use crate::carry::exit_record::{Recorder, Step};
use crate::saver::{self, AfterSave, SaveReport};
use oso_platform::window::Held;
#[cfg(target_os = "macos")]
use oso_platform::window::{Event, QuitAnswer, QuitReason};

/// How long an exit waits for its record's last write (ADR 0296).
const EXIT_RECORD_WAIT: Duration = Duration::from_millis(100);

impl App {
    /// Starts a thread for each save a command queued. Each ends in a [`UserEvent::Save`].
    /// What the person's `y` to a question the agent caused queued is the agent's.
    pub(super) fn start_saves(&mut self) {
        let for_agent = self.dispatcher.take_ran_for_agent();
        let _ = self.spawn_saves(for_agent);
        // A save the person's `y` let go waits for no agent's reply.
        drop(self.editor.take_agent_trim_saves());
    }

    /// Starts the saves a command run for the agent channel queued. Each is checked on its
    /// thread before it writes, and never goes into oso's configuration directory (ADR 0108).
    /// Returns the buffers whose saves started, and what the agent hears of one that could not.
    /// A save that waits for a whitespace scan counts as started: its reply waits for the
    /// scan and then for the save's end (ADR 0113).
    pub(super) fn start_agent_saves(&mut self) -> (Vec<BufferId>, Option<&'static str>) {
        let (mut started, failed) = self.spawn_saves(true);
        started.extend(self.editor.take_agent_trim_saves());
        (started, failed)
    }

    /// Starts the saves a whitespace scan let go on, as the agent's if its command was
    /// (ADR 0113). Returns what the agent hears of one that could not start.
    pub(super) fn start_saves_after_trim(&mut self, for_agent: bool) -> Option<&'static str> {
        self.spawn_saves(for_agent).1
    }

    pub(super) fn spawn_saves(&mut self, for_agent: bool) -> (Vec<BufferId>, Option<&'static str>) {
        let mut started_saves = Vec::new();
        let mut failed = None;
        let configuration = self.configuration_directories();
        let kept = super::agent::sites::files_agents_never_save();
        for job in self.editor.take_save_jobs() {
            let started = Instant::now();
            let (buffer, path) = (job.buffer, job.path.clone());
            // An Org file the person saves tangles after it (ADR 0228, step 7).
            let saving = (!for_agent).then(|| self.tangle_saving(buffer, &job.text));
            let waker = self.waker.clone();
            // It fails only once the event loop is gone, past the time limit.
            let report = move |report| {
                let _ = waker.send(UserEvent::Save(report));
            };
            let spawned = if for_agent {
                saver::spawn_for_agent(job, configuration.clone(), kept.clone(), report)
            } else {
                // The folder of a snippet of the person's own (ADR 0383).
                let folders = self.folders_of_a_snippet(&job.path);
                saver::spawn(job, folders, report)
            };
            log::trace!("save started in {:?}", started.elapsed());
            match spawned {
                Ok(()) => {
                    let by = if for_agent {
                        Acted::Agent
                    } else {
                        Acted::Person
                    };
                    self.starting.save_started(buffer, by);
                    if let Some(saving) = saving.flatten() {
                        self.tangle_save_started(buffer, saving);
                    }
                    started_saves.push(buffer);
                }
                Err(e) => {
                    let report = SaveReport::not_started(buffer, path, e);
                    failed = failed.or_else(|| report.agent_failure());
                    saver::apply(&mut self.editor, report);
                    self.dispatcher.publish_for_emergency(&self.editor);
                }
            }
        }
        (started_saves, failed)
    }

    /// A saving thread has ended: takes in how it went. If an exit is under way, that may
    /// mean going, or coming back.
    pub(super) fn save_ended(&mut self, event_loop: &Loop<'_>, report: SaveReport) {
        let failed = report.failed();
        let (buffer, confirmed, wrote) =
            (report.buffer(), report.reached_the_disk(), report.wrote());
        let plainly = report.went_plainly();
        let elsewhere = report.elsewhere();
        // What the save starts is settled first, so that the agent's reply says what waits.
        let by = self.save_starts(buffer, (failed, wrote), elsewhere);
        self.agent_save_ended(&report);
        self.apply_save_ended(buffer, report.why());
        saver::apply(&mut self.editor, report);
        super::agent::withhold_saved(&mut self.editor, buffer);
        // A program may wait for the file (ADR 0394).
        self.waited_saved(buffer, failed);
        // The new file is the buffer's only now (ADR 0346).
        if elsewhere && !failed && by == oso_core::buffer::Acted::Person {
            self.tell_a_file_saved(buffer, true);
        }
        self.say_not_formatted(buffer, by, (wrote, plainly));
        // The person's save puts its file first in the recent files: a new file's first, and
        // one `C-x C-w` named (ADR 0148). A file changed from a list, which no window showed, is none.
        let shown = !self.unshown_since_an_apply(buffer);
        if by == oso_core::buffer::Acted::Person && !failed && shown {
            self.editor.note_recent_visit(buffer);
        }
        // After the saver's own message, which a review's revert says more than (ADR 0122).
        self.review_save_ended(buffer, !failed);
        // An Org file the person saved tangles, its message after the save's (ADR 0228).
        self.tangle_after_save(buffer, by, wrote);
        // A review of the file's project is stale (ADR 0122, step 4).
        if !failed && let Some(path) = self.editor.buffer(buffer).and_then(|shown| shown.path()) {
            let path = path.to_path_buf();
            self.reviews_touched(&path);
        }
        self.look_again_after_save(buffer);
        // A shown git status of the file's repository is read again, or only marked stale if
        // the person did not start the save (ADR 0127, ADR 0118).
        if confirmed {
            self.git_saved(buffer, by);
            self.code_saved(buffer, by);
        }
        // The save may have been of the configuration file, which is read again at once.
        self.look_at_configuration_again();
        self.dispatcher.publish_for_emergency(&self.editor);
        self.copies_after_a_save(buffer, confirmed);
        self.answer_session_end(event_loop);
        match self.leaving.save_ended(&self.editor, failed) {
            None | Some(AfterSave::KeepWaiting) => {}
            Some(AfterSave::Exit) => self.go(event_loop),
            Some(AfterSave::StayOpen) => {
                self.editor
                    .message("The exit was taken back, as a buffer differs from what is on disk");
                self.stay_open(event_loop);
            }
        }
    }

    /// The window's close button, guarded as `C-x C-c` is, through the same command
    /// (ADR 0059, ADR 0072).
    pub(super) fn close_requested(&mut self, event_loop: &Loop<'_>) {
        let effects = self.dispatcher.close_requested(&mut self.editor);
        if effects.exit {
            self.leave(event_loop, false);
        } else {
            self.request_redraw();
        }
    }

    /// The OS asks to end oso (ADR 0070, ADR 0084). A person's request, from the Dock or with
    /// no reason, is guarded as `C-x C-c` is: it becomes oso's own close request, which may
    /// ask about modified buffers or wait for saves, and the OS is told no. The end of the
    /// session is never refused: it waits a few seconds for running saves, then the answer
    /// is yes, and [`App::ending`] writes copies of what is at risk.
    #[cfg(target_os = "macos")]
    pub(super) fn quit_requested(
        &mut self,
        event_loop: &Loop<'_>,
        reason: QuitReason,
    ) -> QuitAnswer {
        let _busy = self.emergency.busy(crate::emergency::Phase::Quit);
        match reason {
            // As the window's close button: through the same path, which takes nothing once
            // an exit is under way.
            QuitReason::Person => {
                self.handle_window_event(event_loop, Event::CloseRequested);
                // With nothing to ask about or wait for, the close request has ended oso: yes.
                if event_loop.exiting() {
                    QuitAnswer::Now
                } else {
                    QuitAnswer::Cancel
                }
            }
            QuitReason::SessionEnd => {
                self.end_save_formats();
                match self.leaving.begin_session_end(&self.editor, Instant::now()) {
                    Some(_) => {
                        self.set_wake(event_loop);
                        QuitAnswer::Later
                    }
                    None => QuitAnswer::Now,
                }
            }
        }
    }

    /// Lets the end of the session go once its saves have ended or its time is up. On winit
    /// none waits, as winit never asks, so this does nothing there.
    fn answer_session_end(&mut self, event_loop: &Loop<'_>) {
        if self
            .leaving
            .take_session_end_if_ready(&self.editor, Instant::now())
        {
            event_loop.answer_quit(true);
            self.set_wake(event_loop);
        }
    }

    /// Exits: at once, or if a save is running, once it has ended. A save the user asked
    /// for should not depend on how fast they leave, and a process that ends mid-write
    /// would leave its temporary file behind. The event loop keeps running until then, so
    /// that the window really goes and the process keeps answering the window system.
    ///
    /// `anyway` is for the socket's `exit`, which means to go whatever the buffers hold.
    pub(super) fn leave(&mut self, event_loop: &Loop<'_>, anyway: bool) {
        // A save that waits for its formatting is written now, as it is (ADR 0343).
        self.end_save_formats();
        if self
            .leaving
            .begin(&self.editor, anyway, Instant::now())
            .is_none()
        {
            self.go(event_loop);
            return;
        }
        self.set_wake(event_loop);
        self.end_flash();
        if let Some(view) = &self.view {
            view.window.set_visible(false);
        }
    }

    /// Ends the event loop, as this instance has agreed to, so that nothing is written: once
    /// the tangles the person's saves started have ended (ADR 0228, step 7), and a secret copy
    /// on the clipboard has been cleared or a moment has passed (ADR 0283).
    pub(super) fn go(&mut self, event_loop: &Loop<'_>) {
        if self.tangles_hold_exit() || self.clipboard_holds_exit() {
            if let Some(view) = &self.view {
                view.window.set_visible(false);
            }
            self.set_wake(event_loop);
            return;
        }
        // An end of the session the OS holds for an answer goes with this one.
        if self.leaving.take_session_end() {
            event_loop.answer_quit(true);
        }
        self.leaving.go();
        self.finish_trust();
        event_loop.exit();
    }

    /// The event loop is ending. Unless this instance agreed to that, it is the OS's doing,
    /// and the process goes with this call, so what is at risk is written here. A save
    /// running now may or may not finish, and nobody can tell, so its buffer gets a copy too.
    pub(super) fn ending(&mut self) {
        // A restart's exit times each step, in a record the new instance reads (ADR 0296).
        let mut exit = self.exit_recorder();
        exit.step(Step::Emergency, || self.emergency.on_exit());
        // A secret copy on the clipboard, if no agreed exit cleared it, as the OS ends oso
        // (ADR 0283).
        exit.step(Step::Clipboard, || self.clear_secret_copy_now());
        // The sessions, spaces and recent files changed last are written before the process goes
        // (ADR 0121, ADR 0148).
        exit.step(Step::Records, || self.flush_records());
        // Servers end with oso, with no wait (ADR 0138), and so does the program that binds an
        // Xcode project (ADR 0346).
        exit.step(Step::Servers, || {
            self.quit_servers();
            self.leave_xcode();
        });
        // git's runs end with oso, a hook and what it started too (ADR 0127, Q7).
        exit.step(Step::Git, || self.end_git_runs());
        // So do shell commands, and what they started (ADR 0261).
        exit.step(Step::Shell, || self.end_shell_commands());
        // A dictation that records gets a stop, waiting at most 300 ms for it to have gone
        // (ADR 0175).
        exit.step(Step::Dictation, || self.leave_dictation());
        // A test under way ends with its group, waiting at most 300 ms (ADR 0191).
        exit.step(Step::Jejeje, || self.leave_jejeje());
        // Flutter's daemon is asked to end, with no wait (ADR 0343), and so are a preview's drawing
        // and the tools that wait for the next (ADR 0360). A debugger is asked to end its program,
        // waiting at most 1 s if there is one (ADR 0371). The devices the person agreed
        // to shut down begin to, and their thread ends, waiting at most 300 ms (ADR 0357).
        exit.step(Step::Flutter, || {
            self.leave_flutter();
            self.leave_debugger();
            self.leave_previews();
            #[cfg(target_os = "macos")]
            self.leave_devices();
        });
        // The browser's pages close, at most 1 s, and CEF ends (ADR 0206).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.end_browser(&mut exit);
        // A dist's trial this instance holds and never settled, as its browser never started,
        // is tried again at the next start, not taken for a failure (ADR 0212). Never a test's:
        // it must not touch the person's state directory.
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        if !cfg!(test)
            && let Some(state) = oso_platform::privacy::state_dir()
        {
            exit.step(Step::Trial, || {
                oso_browser::update::release_trial(&state.join("browser"));
            });
        }
        exit.finish(EXIT_RECORD_WAIT);
    }

    /// What times this exit's steps: one that writes the record if this is an `oso-restart`'s
    /// exit, never a test's, as it must not touch the person's state directory; one that is off
    /// otherwise.
    fn exit_recorder(&self) -> Recorder {
        match oso_platform::privacy::state_dir() {
            Some(state) if !cfg!(test) && self.restart_going() => Recorder::start(state),
            _ => Recorder::off(),
        }
    }

    /// Whether this instance has agreed to go. Nothing that could still be lost with the
    /// process may be accepted from then on.
    pub(super) fn is_leaving(&self, event_loop: &Loop<'_>) -> bool {
        event_loop.exiting()
            || self.leaving.is_under_way()
            || self.tangle_exit_deadline().is_some()
            || self.clipboard_exit_deadline().is_some()
    }

    /// Acts on a save that has held an exit for too long.
    pub(super) fn check_leaving(&mut self, event_loop: &Loop<'_>) {
        self.answer_session_end(event_loop);
        self.exit_after_tangles(event_loop);
        self.exit_after_clipboard(event_loop);
        match self.leaving.check_deadline(&self.editor, Instant::now()) {
            None | Some(AfterSave::KeepWaiting) => {}
            Some(AfterSave::Exit) => {
                log::error!(
                    "leaving with a save that has not finished. Its file may or may not be replaced, and a .oso-save-*.tmp may remain"
                );
                self.go(event_loop);
            }
            Some(AfterSave::StayOpen) => {
                self.editor.reset_exit_guard();
                self.editor.message(
                    "A save has not finished after 10 minutes. The buffer may not be on disk. Exiting again will not wait for it",
                );
                self.stay_open(event_loop);
            }
        }
    }

    /// Takes a leave back: the window returns, with the message that says why.
    fn stay_open(&mut self, event_loop: &Loop<'_>) {
        self.set_wake(event_loop);
        // The next exit asks about the devices again (ADR 0357).
        #[cfg(target_os = "macos")]
        self.devices_stay();
        // The key that confirmed the exit may have held Control. Its release, if it reached
        // the hidden window at all, may be gone, and the system says again when one is held.
        self.modifiers = Held::NONE;
        if let Some(view) = &self.view {
            // It may be minutes later, with the person typing elsewhere, perhaps a password.
            // So this asks for attention, and does not take the keyboard from another app.
            view.window.set_visible(true);
            view.window.request_attention();
        }
        self.request_redraw();
    }
}
