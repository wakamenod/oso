//! A terminal's snapshots in the app (ADR 0120): the next frame takes a ready one, a terminal
//! no window shows is looked at a few times a second, and each snapshot's rows, password
//! verdict and events go where they belong, and a copy it read for copy mode to `copy`.
//!
//! Must not depend on: how a frame is drawn.

use std::time::Instant;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::Editor;
use oso_term::Event;

use super::super::App;
use super::{HIDDEN_PACE, reads_a_password};
use crate::terminal::{directory, hosted, program_copy};

/// Whether a window shows the terminal `buffer`: a tiled one, or the floating terminal's float
/// while it shows (ADR 0202), which no tiled window's regions hold.
fn shown(editor: &Editor, buffer: BufferId) -> bool {
    let tiled = (editor.frame().windows().iter()).any(|(id, _)| {
        editor
            .window_by_id(*id)
            .is_some_and(|w| w.buffer() == buffer)
    });
    let float = editor.buffer_float_layout().is_some() && editor.buffer_float() == Some(buffer);
    tiled || float
}

impl App {
    /// A terminal's thread has a snapshot ready: the next frame takes it. A terminal no window
    /// shows asks for no frame of its own: it is looked at a few times a second instead,
    /// while its thread goes on parsing.
    pub(in crate::app) fn terminal_ready(&mut self, buffer: BufferId) {
        // A terminal's thread also wakes the loop when it answers a restart's export.
        self.carry_terminals();
        if let Some(hosted) = self.terminals.map.get_mut(buffer) {
            hosted.ready = true;
            self.take_terminal_soon(buffer);
        }
    }

    /// Has terminal `buffer`'s snapshot taken soon: by the next frame if a window shows it, the
    /// floating terminal's float while it shows included (ADR 0202), else within
    /// [`HIDDEN_PACE`].
    pub(in crate::app) fn take_terminal_soon(&mut self, buffer: BufferId) {
        if shown(&self.editor, buffer) {
            self.request_redraw();
        } else {
            // Its end, or its title, is taken within a moment though no frame comes.
            self.terminals
                .hidden_due
                .get_or_insert_with(|| Instant::now() + HIDDEN_PACE);
        }
    }

    /// Before the event loop waits: once the moment for terminals no window shows has come,
    /// takes what they sent, at most a few times a second (ADR 0120).
    pub(in crate::app) fn take_hidden_snapshots(&mut self) {
        if self
            .terminals
            .hidden_due
            .is_some_and(|due| Instant::now() >= due)
        {
            self.terminals.hidden_due = None;
            if self.take_terminal_snapshots() {
                self.terminals.hidden_due = Some(Instant::now() + HIDDEN_PACE);
            }
            // A session that ended out of sight is remembered before the loop waits.
            self.save_sessions();
        }
    }

    /// When the event loop wakes for terminals no window shows, if it does.
    pub(in crate::app) fn hidden_terminals_deadline(&self) -> Option<Instant> {
        self.terminals.hidden_due
    }

    /// Before a frame: takes each ready terminal's snapshot, one per terminal, merges its rows
    /// into what the UI keeps and gives its buffers back. Returns whether it took any, as
    /// another may wait already.
    pub(in crate::app) fn take_terminal_snapshots(&mut self) -> bool {
        let mut ended = Vec::new();
        let mut said = Vec::new();
        let mut secret = Vec::new();
        let mut reported = Vec::new();
        let mut moved = Vec::new();
        let mut copied = Vec::new();
        let mut written = Vec::new();
        let mut again = false;
        let host = self.terminals.host_name.as_deref();
        for (id, hosted) in self.terminals.map.iter_mut() {
            let Some(mut snapshot) = hosted.take_ready() else {
                continue;
            };
            // Another may wait already, as the end does behind one in flight: the next frame
            // looks again, so that this one takes one only.
            again = true;
            hosted.grid.merge(&mut snapshot);
            if let Some(read) = snapshot.copied.take() {
                copied.push((id, read));
            }
            let buffer = self.editor.buffer(id);
            let (echo_off, job) = flags(&snapshot, buffer);
            reported.push((id, echo_off, job));
            hosted.other_in_front = job == Some(true);
            if echo_off != buffer.is_some_and(reads_a_password) {
                hosted.note_stale = true;
                secret.push((id, echo_off));
            }
            for event in snapshot.events.drain(..) {
                match event {
                    Event::Title(title) => {
                        hosted.title = title;
                        hosted.note_stale = true;
                    }
                    Event::Ended(end) => {
                        hosted.ended = Some(hosted::ended(&end));
                        hosted.note_stale = true;
                        ended.push((id, end));
                    }
                    Event::PasteRefused { lines } => said.push(format!(
                        "{lines} lines not pasted: the program turned bracketed paste off"
                    )),
                    // Only the floating terminal's `cd` is sent unless its program is busy.
                    Event::NotSent(busy) => said.push(super::float::not_sent(busy)),
                    Event::Progress(progress) => hosted.progress = Some(progress),
                    Event::Directory(sent) => moved.extend(directory_of(id, buffer, &sent, host)),
                    // What the floating terminal's `cd` looks at (ADR 0202).
                    Event::Prompt(mark) => hosted.prompt.mark(&mark),
                    Event::ClipboardWrite { text, at } => written.push((id, text, at, echo_off)),
                    // Step 6 and after (ADR 0120).
                    Event::Bell | Event::Notification { .. } => {}
                }
            }
            if hosted.ended.is_some() {
                // Nothing follows the end; its handle goes.
                hosted.terminal = None;
            } else if let Some(terminal) = &hosted.terminal {
                terminal.recycle(snapshot);
            }
        }
        self.take_reported(moved, copied, written);
        self.terminals_ended(ended);
        // A password prompt is a secret from the snapshot on: secure input, the log and the
        // input method follow at once, between events (ADR 0120, Q17).
        for (id, echo_off) in &secret {
            self.editor.set_echo_off(*id, *echo_off);
        }
        for (id, echo_off, job) in reported {
            self.note_work(id, job);
            self.dispatcher
                .terminal_reported(&mut self.editor, id, echo_off);
        }
        if !secret.is_empty() {
            self.secret_changed();
        }
        for text in said {
            self.editor.message(text);
        }
        // The frame being drawn shows the notes; a program may have asked for every motion.
        self.note_terminals();
        self.want_pointer_motion();
        if again {
            self.feed_sessions();
        }
        again
    }

    /// The programs of the terminals `ended` ended, each as it says.
    fn terminals_ended(&mut self, ended: Vec<(BufferId, oso_term::End)>) {
        for (id, end) in ended {
            self.editor.set_running(id, false);
            // The floating terminal's buffer goes with its program (ADR 0202).
            if self.float_ended(id, &hosted::ended(&end)) {
                continue;
            }
            // A hosted session's end, which its modeline says differently (ADR 0121).
            self.session_terminal_ended(id, &end);
        }
    }

    /// Notes what a snapshot says of the work in terminal `id`: its job, and for a hosted
    /// session's (`None`), output, which holds an exit that waits for the terminals as long
    /// as a turn might still be under way, whatever its screen reads as (ADR 0133).
    /// What the snapshots just taken reported, once their terminals are let go: the directories
    /// their programs moved to, the copies read for copy mode, and the clipboard writes.
    fn take_reported(
        &mut self,
        moved: Vec<(BufferId, std::path::PathBuf)>,
        copied: Vec<(BufferId, Box<oso_term::Copied>)>,
        written: Vec<(BufferId, String, Instant, bool)>,
    ) {
        for (id, directory) in moved {
            self.editor.set_reported_directory(id, directory);
        }
        for (id, read) in copied {
            self.copy_read(id, *read);
        }
        for (id, text, at, echo_off) in written {
            self.program_copied(id, &text, at, echo_off);
        }
    }

    /// The program of terminal `id` wrote `text` to the clipboard, parsed `at`, judged by its
    /// terminal's rule (ADR 0120, Q8 as amended): into the kill ring, and the OS clipboard if the person's
    /// input came shortly before. It is secret only if it came while the program read a
    /// password (`echo_off`), as any text from a terminal is then; where it came from makes
    /// none secret (the author's choice, 2026-12-12). The echo area names the terminal and
    /// the length; a write that took the place of the program's last one is not kept in
    /// `*Messages*`, so a program that writes again and again fills nothing.
    fn program_copied(&mut self, id: BufferId, text: &str, at: Instant, echo_off: bool) {
        let Some(name) = self
            .editor
            .buffer(id)
            .map(|buffer| buffer.name().to_owned())
        else {
            return;
        };
        let Some(hosted) = self.terminals.map.get(id) else {
            return;
        };
        let verdict = hosted.program_copy.judge(at);
        let entry = self.editor.kill_new_from_program(
            text,
            verdict.to_clipboard,
            echo_off,
            verdict.replacing,
        );
        if let Some(hosted) = self.terminals.map.get_mut(id) {
            hosted.program_copy.wrote(verdict, entry);
        }
        if entry.is_none() {
            return;
        }
        let said = program_copy::said(&name, text.len(), verdict.to_clipboard);
        if verdict.replacing.is_some() {
            self.editor.echo(said);
        } else {
            self.editor.message(said);
        }
        if verdict.to_clipboard {
            self.write_clipboard();
        }
    }

    fn note_work(&mut self, id: BufferId, job: Option<bool>) {
        match job {
            Some(job) => self.editor.set_terminal_job(id, job),
            None => self.idle_quit.restart(),
        }
    }
}

/// The directory the program of terminal `id`, shown in `buffer`, says it is in with `sent`,
/// if local, which a prompt for a path then starts at: a hosted session's terminal keeps the
/// session's (ADR 0141). `host` is the machine's name.
fn directory_of(
    id: BufferId,
    buffer: Option<&Buffer>,
    sent: &str,
    host: Option<&str>,
) -> Option<(BufferId, std::path::PathBuf)> {
    if buffer.is_none_or(Buffer::hosts_session) {
        return None;
    }
    Some((id, directory::local(sent, host)?))
}

/// What `snapshot` says of the terminal in `buffer`: whether its program reads a password,
/// as the buffer's verdict is the one record of one (ADR 0120, Q17), and for a terminal that
/// hosts no session whether a job runs (ADR 0133); `None` for a session's, whose output is
/// noted instead. A program that ended does neither, whatever its last snapshot saw.
fn flags(snapshot: &oso_term::Snapshot, buffer: Option<&Buffer>) -> (bool, Option<bool>) {
    let ends = (snapshot.events.iter()).any(|event| matches!(event, Event::Ended(_)));
    let job =
        (!buffer.is_some_and(Buffer::hosts_session)).then_some(snapshot.foreground_job && !ends);
    (snapshot.echo_off && !ends, job)
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;
    use oso_core::frame::{Bound, FloatPlace, FrameSize, Percent};

    use super::shown;

    const CENTRE: FloatPlace = FloatPlace::Centred {
        columns: Bound {
            max: usize::MAX,
            share: Percent::new(62),
            least: 100,
        },
        rows: Bound {
            max: usize::MAX,
            share: Percent::new(62),
            least: 0,
        },
    };

    #[test]
    fn the_floating_terminal_counts_as_shown_while_its_float_shows() {
        let mut editor = Editor::with_buffer(Buffer::from_text("main.rs", ""));
        editor.set_frame_size(FrameSize {
            rows: 42,
            columns: 200,
        });
        let terminal = editor.add_terminal_buffer("*float-terminal*");
        assert!(!shown(&editor, terminal), "hidden");
        editor.open_terminal_float(terminal, CENTRE).unwrap();
        assert!(shown(&editor, terminal), "in the float");
        let file = editor.tiled().0.buffer();
        assert!(shown(&editor, file), "the window beneath");
        editor.close_buffer_float();
        assert!(!shown(&editor, terminal), "hidden again");
    }

    #[test]
    fn a_terminal_in_a_tiled_window_counts_as_shown() {
        let mut editor = Editor::default();
        let terminal = editor.add_terminal_buffer("*terminal*");
        assert!(!shown(&editor, terminal));
        editor.show(terminal);
        assert!(shown(&editor, terminal));
    }
}
