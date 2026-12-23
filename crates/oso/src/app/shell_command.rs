//! Shell commands in the app (ADR 0261): carrying out what `M-!`, `M-&` and their keys ask,
//! each command on a thread of its own (`run`), and showing what it wrote.
//!
//! Must not depend on: how a frame is drawn.
//!
//! - `M-!` runs one at a time. Its output fills `*Shell Command Output*` as it ends: one short
//!   line is said in the echo area instead of shown, more is shown in another window, and a
//!   `C-u M-!`'s goes in at the places it held. Meanwhile the echo area counts the seconds, and
//!   `C-g` with nothing else to quit stops it, a second `C-g` at once.
//! - `M-&` streams into `*Async Shell Command*`, shown at once; a second one while that runs
//!   asks to use a new buffer. At most [`MAX_ASYNC`] run.
//! - An output buffer killed while its command runs ends it, as `C-g` does; quitting oso ends
//!   every command's group at once.
//! - When a command ends, each listing of the directory it ran in is listed again.
//! - What a command wrote, and the command, is said with `echo_withheld_text`: never to agents,
//!   nor into `*Messages*`.

mod run;
pub(super) mod text;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{ListingRequest, PlacesLost, ShellCommandRequest, ShellPlaces};
use oso_core::minibuffer::PromptId;

pub(crate) use run::ShellEvent;
use run::{Control, Shared, Start};
use text::End;

use super::App;
use crate::commands::shell_command::{ASYNC_NAME, OUTPUT_NAME};

/// The most `M-&` commands that run at once.
const MAX_ASYNC: usize = 8;
/// What `M-&` asks while a command runs in `*Async Shell Command*`, as Emacs does.
const NEW_BUFFER: &str = "A command is running in the default buffer.  Use a new buffer?";

/// Shell commands' state in the app.
#[derive(Default)]
pub(super) struct Shells {
    runs: Vec<Run>,
    next: u64,
    /// The `M-&` that waits for its question's answer: from where, what, and the question.
    waiting: Option<(BufferId, String, PromptId)>,
}

/// A command that runs.
struct Run {
    id: u64,
    controls: Sender<Control>,
    shared: Arc<Shared>,
    /// The buffer it writes in.
    buffer: BufferId,
    command: String,
    directory: PathBuf,
    /// `M-!`'s: what it says in the echo area, its places, and whether it was asked to stop.
    sync: Option<Sync>,
}

struct Sync {
    echoed: String,
    places: Option<ShellPlaces>,
    stopping: bool,
}

impl Run {
    fn send(&self, control: Control) {
        let _ = self.controls.send(control);
    }
}

impl App {
    /// Carries out what commands asked of shell commands, and stops those whose buffer went.
    pub(super) fn sync_shell_commands(&mut self) {
        let requests = self.editor.take_shell_command_requests();
        let answered = requests.contains(&ShellCommandRequest::NewBuffer);
        for request in requests {
            match request {
                ShellCommandRequest::Run {
                    buffer,
                    command,
                    places,
                } => self.start_shell_command(buffer, command, places),
                ShellCommandRequest::Async { buffer, command } => {
                    self.start_async_shell_command(buffer, command, false);
                }
                ShellCommandRequest::NewBuffer => {
                    if let Some((buffer, command, _)) = self.shells.waiting.take() {
                        self.start_async_shell_command(buffer, command, true);
                    }
                }
                ShellCommandRequest::Stop => self.stop_shell_command(),
                ShellCommandRequest::Interrupt { buffer } => self.interrupt_shell_command(buffer),
            }
        }
        // `n`, or `C-g`, closed the question with no answer.
        if !answered
            && let Some((_, _, question)) = &self.shells.waiting
            && !self.editor.prompts().iter().any(|p| p.id() == *question)
        {
            self.shells.waiting = None;
        }
        for run in &mut self.shells.runs {
            if self.editor.buffer(run.buffer).is_some() {
                continue;
            }
            match &mut run.sync {
                Some(sync) if sync.stopping => {}
                Some(sync) => {
                    sync.stopping = true;
                    run.send(Control::Stop);
                }
                None => run.send(Control::Stop),
            }
        }
    }

    /// `M-!`: starts `command` from `buffer`, its output for `places` if any.
    fn start_shell_command(
        &mut self,
        buffer: BufferId,
        command: String,
        places: Option<ShellPlaces>,
    ) {
        if self.shells.runs.iter().any(|run| run.sync.is_some()) {
            if let Some(places) = &places {
                self.editor.drop_shell_places(places);
            }
            self.editor.echo("A shell command is running: C-g stops it");
            return;
        }
        let output = self.output_buffer(OUTPUT_NAME);
        let sync = Sync {
            echoed: String::new(),
            places,
            stopping: false,
        };
        if !self.start_run(buffer, command, output, Some(sync)) {
            return;
        }
        self.request_redraw();
    }

    /// `M-&`: starts `command` from `buffer` in `*Async Shell Command*`, or with `new_buffer`
    /// in a buffer of its own if a command runs there; else asks.
    fn start_async_shell_command(&mut self, buffer: BufferId, command: String, new_buffer: bool) {
        let running = self.shells.runs.iter().filter(|run| run.sync.is_none());
        if running.count() >= MAX_ASYNC {
            self.editor
                .echo(format!("{MAX_ASYNC} shell commands are running"));
            return;
        }
        let busy = |app: &App, name: &str| {
            (app.editor.shell_output_named(name))
                .is_some_and(|id| app.shells.runs.iter().any(|run| run.buffer == id))
        };
        let name = if !busy(self, ASYNC_NAME) {
            ASYNC_NAME.to_owned()
        } else if new_buffer {
            (2..)
                .map(|n| format!("{ASYNC_NAME}<{n}>"))
                .find(|name| !busy(self, name))
                .unwrap_or_default()
        } else {
            match self
                .editor
                .ask(NEW_BUFFER, "async-shell-command-new-buffer")
            {
                Ok(question) => self.shells.waiting = Some((buffer, command, question)),
                Err(e) => self.editor.echo(e.to_string()),
            }
            self.request_redraw();
            return;
        };
        let output = self.output_buffer(&name);
        if !self.start_run(buffer, command, output, None) {
            return;
        }
        // Shown at once in another window, as `*Help*` is, the selection staying.
        let shown = self.editor.display_buffer(output, shows_output, false);
        if shown.is_err() {
            self.editor.show(output);
        }
        self.request_redraw();
    }

    /// The output buffer named `name`, emptied: the one there, else a new one.
    fn output_buffer(&mut self, name: &str) -> BufferId {
        let there = self.editor.shell_output_named(name);
        let id = there.unwrap_or_else(|| self.editor.add_shell_output_buffer(name));
        self.editor.set_internal_text(id, "");
        id
    }

    /// Starts `command`'s thread from `from`, writing in `output`; whether it started.
    fn start_run(
        &mut self,
        from: BufferId,
        command: String,
        output: BufferId,
        sync: Option<Sync>,
    ) -> bool {
        let directory = self.editor.process_directory(from);
        let project = (self.editor.buffer(from))
            .and_then(|buffer| buffer.project())
            .and_then(|project| self.editor.project(project))
            .map(|project| project.root().to_path_buf());
        let id = self.shells.next;
        self.shells.next += 1;
        let start = Start {
            run: id,
            command: command.clone(),
            directory: directory.clone(),
            project,
            settings: self.terminal_settings(),
            streamed: sync.is_none(),
        };
        match run::start(start, self.waker.clone()) {
            Ok((controls, shared)) => {
                self.editor.set_shell_running(output, true);
                self.shells.runs.push(Run {
                    id,
                    controls,
                    shared,
                    buffer: output,
                    command,
                    directory,
                    sync,
                });
                true
            }
            Err(e) => {
                if let Some(places) = sync.as_ref().and_then(|sync| sync.places.as_ref()) {
                    self.editor.drop_shell_places(places);
                }
                self.editor
                    .echo(format!("The shell command could not start: {e}"));
                false
            }
        }
    }

    /// `C-g` with nothing else to quit: stops the `M-!` that runs, and at a second, kills it.
    fn stop_shell_command(&mut self) {
        let Some(run) = self.shells.runs.iter_mut().find(|run| run.sync.is_some()) else {
            return;
        };
        let Some(sync) = run.sync.as_mut() else {
            return;
        };
        let control = if sync.stopping {
            Control::Kill
        } else {
            Control::Stop
        };
        sync.stopping = true;
        run.send(control);
    }

    /// `C-c C-c` in an output buffer: `SIGINT` to the command that runs there.
    fn interrupt_shell_command(&mut self, buffer: BufferId) {
        match self.shells.runs.iter().find(|run| run.buffer == buffer) {
            Some(run) => run.send(Control::Interrupt),
            None => self.editor.echo("No shell command runs here"),
        }
    }

    /// A command's thread told something.
    pub(super) fn shell_event(&mut self, event: ShellEvent) {
        match event {
            ShellEvent::Output { run, text } => {
                let Some(run) = self.shells.runs.iter().find(|r| r.id == run) else {
                    return;
                };
                run.shared.in_flight.fetch_sub(1, Ordering::SeqCst);
                self.editor.append_shell_output(run.buffer, &text);
                self.request_redraw();
            }
            ShellEvent::Tick { run, seconds } => {
                let Some(sync) = (self.shells.runs.iter_mut())
                    .find(|r| r.id == run)
                    .and_then(|run| run.sync.as_mut())
                else {
                    return;
                };
                let now = format!("Shell command… {seconds} s  (C-g stops it)");
                self.editor.echo_unless_news(&sync.echoed, now.clone());
                sync.echoed = now;
                self.request_redraw();
            }
            ShellEvent::Ended { run, end, text } => {
                let Some(at) = self.shells.runs.iter().position(|r| r.id == run) else {
                    return;
                };
                let mut run = self.shells.runs.remove(at);
                self.editor.set_shell_running(run.buffer, false);
                match run.sync.take() {
                    Some(sync) => self.shell_command_ended(&run, sync, &end, &text),
                    None => self.async_shell_command_ended(&run, &end, &text),
                }
                self.revert_listings_of(&run.directory);
                self.request_redraw();
            }
        }
    }

    /// `M-!` ended as `end`, having written `text`.
    fn shell_command_ended(&mut self, run: &Run, sync: Sync, end: &End, text: &str) {
        self.editor.clear_echo_saying(&sync.echoed);
        let output = run.buffer;
        match end {
            End::Failed(why) => {
                if let Some(places) = &sync.places {
                    self.editor.drop_shell_places(places);
                }
                return self
                    .editor
                    .echo(format!("The shell command could not start: {why}"));
            }
            End::Stopped => {
                if let Some(places) = &sync.places {
                    self.editor.drop_shell_places(places);
                }
                return self.editor.echo("Shell command stopped");
            }
            End::Code(_) | End::Signal(_) | End::Cut => {}
        }
        if let Some(places) = &sync.places {
            match self.editor.insert_shell_output(places, text) {
                Ok(()) => {
                    let said = text::exit_said(end);
                    if !said.is_empty() {
                        self.editor.echo(said.trim_start().to_owned());
                    }
                    return;
                }
                Err(lost) => {
                    self.editor.set_internal_text(output, text);
                    self.show_output(output);
                    let why = match lost {
                        PlacesLost::Gone => "The buffer went",
                        PlacesLost::ReadOnly => "The buffer became read-only",
                    };
                    return self
                        .editor
                        .echo(format!("{why}: the output is in {OUTPUT_NAME}"));
                }
            }
        }
        if self.editor.buffer(output).is_none() {
            return;
        }
        self.editor.set_internal_text(output, text);
        if *end == End::Cut {
            self.show_output(output);
            return self
                .editor
                .echo("Shell command output passed 32 MiB: stopped");
        }
        if text.is_empty() {
            if let Some(said) = text::no_output(end) {
                self.editor.message(said);
            }
            return;
        }
        if let Some(line) = text::one_line(text) {
            let said = format!("{line}{}", text::exit_said(end));
            return self.editor.echo_withheld_text(said);
        }
        self.show_output(output);
        if let End::Code(code) = end
            && *code != 0
        {
            self.editor
                .message(format!("(Shell command failed with code {code})"));
        }
    }

    /// Shows `output` in another window, at its start, as its text was just set.
    fn show_output(&mut self, output: BufferId) {
        if self.editor.buffer(output).is_none() {
            return;
        }
        if self
            .editor
            .display_buffer(output, shows_output, false)
            .is_err()
        {
            self.editor.show(output);
        }
    }

    /// `M-&` ended as `end`, having written `text` since its last piece.
    fn async_shell_command_ended(&mut self, run: &Run, end: &End, text: &str) {
        let mut rest = text.to_owned();
        if !rest.is_empty() && !rest.ends_with('\n') {
            rest.push('\n');
        }
        rest.push_str(&text::async_end_line(end));
        self.editor.append_shell_output(run.buffer, &rest);
        self.editor
            .echo_withheld_text(text::async_end_said(&run.command, end));
    }

    /// Lists again each listing of `directory`, as a command run there may have changed it.
    fn revert_listings_of(&mut self, directory: &std::path::Path) {
        let listings: Vec<BufferId> = (self.editor.listings())
            .filter(|(_, listing)| listing.directory == directory)
            .map(|(id, _)| id)
            .collect();
        for buffer in listings {
            self.editor
                .request_listing(ListingRequest::Revert { buffer });
        }
    }

    /// As oso ends: each command's group gets `SIGTERM`, then `SIGKILL`, with no wait.
    pub(super) fn end_shell_commands(&self) {
        for run in &self.shells.runs {
            run.shared.end();
        }
    }

    /// The output buffers a command runs in, for `check-handover`'s refusal.
    pub(super) fn shell_commands_running(&self) -> Vec<BufferId> {
        self.shells.runs.iter().map(|run| run.buffer).collect()
    }
}

/// Whether an output buffer may go in `window` in place of what it shows: one that shows an
/// output buffer, or help.
fn shows_output(editor: &oso_core::editor::Editor, window: &oso_core::window::Window) -> bool {
    (editor.buffer(window.buffer()))
        .is_some_and(|buffer| matches!(buffer.mode(), Mode::ShellOutput | Mode::Help))
}
