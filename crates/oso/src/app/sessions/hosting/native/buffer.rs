//! A native session's buffer (ADR 0165): made for a start, a resume or a fork, with its rows,
//! its composer docked under it and the start thread's order, or brought back at oso's start
//! with no process, saying so.
//!
//! Must not depend on: key presses or how a frame is drawn; the start thread starts the process.

use std::collections::HashMap;
use std::path::PathBuf;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::window::DockSlot;

use super::note::NativeState;
use super::widths::Widths;
use super::{Native, composer, draw, interrupting, markdown, status, todo};
use crate::app::{App, UserEvent};
use crate::sessions::driver::Driver;
use crate::sessions::hosted::Run;
use crate::sessions::native::choice::Choice;
use crate::sessions::native::control::Control;
use crate::sessions::native::interrupt::Interrupt;
use crate::sessions::native::mode::ModeState;
use crate::sessions::native::placed::Placed;
use crate::sessions::native::remote::Remote;
use crate::sessions::native::rows::Rows;
use crate::sessions::native::slash::SlashCommands;
use crate::sessions::native::tail::Tail;
use crate::sessions::report::record::Record;
use crate::sessions::report::reply::From;
use crate::sessions::start::NativeOrder;
use crate::sessions::start::connect::{self, Connect};
use crate::sessions::worker::SessionKey;

/// The note a native session brought back with no process shows; hidden once a process
/// carried over `oso-restart` is taken over (ADR 0281).
const STOPPED_NOTE: &str = "Stopped. Its conversation is kept by Claude Code.";

/// The same of a session on opencode, which its resume has opencode send again (ADR 0341, step 7.2).
pub(super) const STOPPED_ON_OPENCODE: &str =
    "Stopped. opencode keeps its conversation, which session-resume shows and goes on with.";

/// The notes that are not true of one whose process is taken over.
pub(super) const OF_A_STOPPED_ONE: [&str; 3] = [
    STOPPED_NOTE,
    STOPPED_ON_OPENCODE,
    super::stopped::HOW_TO_RESUME,
];

/// A new transcript buffer called `buffer`, whose long lines wrap until the person truncates
/// them there (ADR 0165).
fn new_transcript(editor: &mut Editor, buffer: String) -> BufferId {
    let id = editor.add_native_session_buffer(buffer);
    editor.set_wraps(id, true);
    id
}

/// A session's first message, as its start sends it.
#[derive(Clone, Copy)]
pub(in crate::app::sessions::hosting) struct First<'a> {
    text: &'a str,
    /// Whose it is, when an agent's tool started the session: `None` for the person's.
    from: Option<&'a str>,
}

impl App {
    /// A new native session `key`'s buffer, as [`App::native_session_buffer`] makes it, with
    /// `brief` as its first message, `from` whose it is, if an agent's: none when blank, as the
    /// person writes it in the composer, and none when it would clear the conversation (step
    /// 2d), which waits in the composer instead and is taken out of `brief`. The person's composer
    /// shows, and is selected if the session is `shown`; one an agent started comes with it hidden,
    /// but for a message that waits there (ADR 0308, "Called and put away, as amended").
    pub(in crate::app::sessions::hosting) fn native_start_buffer(
        &mut self,
        key: SessionKey,
        name: &str,
        directory: PathBuf,
        shown: bool,
        brief: &mut Option<String>,
        from: Option<&str>,
    ) -> NativeOrder {
        let first = brief.as_deref().filter(|brief| has_brief(Some(brief)));
        let held = first.filter(|first| SlashCommands::default().refused(first).is_some());
        let held = held.map(str::to_owned);
        if held.is_some() {
            *brief = None;
        }
        let first = brief.as_deref().filter(|brief| has_brief(Some(brief)));
        let first = first.map(|text| First { text, from });
        let order = self.native_session_buffer(key, name, directory, shown, first);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.rows.starts_new();
        }
        if from.is_none() || held.is_some() {
            (self.editor).set_dock_hidden(order.buffer, DockSlot::Composer, false);
        }
        if let Some(held) = held {
            self.hold_in_composer(key, &held);
        }
        if shown {
            self.composer_back(key);
        }
        order
    }

    /// The buffer a native session `key`, named `name`, in `directory`, is shown in: made now,
    /// and shown unless not `shown`, its composer hidden. Its start's order for the start thread, which writes
    /// `first` as its first message: its replay is the person's, or a brief.
    pub(in crate::app::sessions::hosting) fn native_session_buffer(
        &mut self,
        key: SessionKey,
        name: &str,
        directory: PathBuf,
        shown: bool,
        first: Option<First<'_>>,
    ) -> NativeOrder {
        // Its bridge asks the person's permission there (ADR 0165, step 2).
        self.start_sessions_socket();
        let buffer = self.add_native_buffer(key, name, directory, first);
        self.editor.set_running(buffer, true);
        self.set_native_state(key, NativeState::Starting);
        if shown {
            self.editor.show(buffer);
        }
        self.hosting.starting.insert(key, buffer);
        self.native_order(key, buffer, None)
    }

    /// The start thread's order for native session `key`, shown in `buffer`: its variables,
    /// and where its stream's batches go. Its control layer is there from now: the process's
    /// `initialize` may be answered before the start thread says it started (step 2c).
    pub(super) fn native_order(
        &mut self,
        key: SessionKey,
        buffer: BufferId,
        connect: Option<Connect>,
    ) -> NativeOrder {
        // A start given no other leave connects as Claude Code's settings say (ADR 0189).
        let at_startup = connect.is_none();
        let connect = connect.or_else(|| self.remote_at_startup(key));
        let at_startup = at_startup && connect.is_some();
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.control = Some(Control::ordered());
            native.interrupt = Interrupt::new(interrupting::SIGNALS);
            native.commands.new_process();
            native.cli_id = None;
            native.status.new_process();
            native.choice.new_process();
            // Blocked, but for a start given leave to connect: one value says both (ADR 0181).
            native.remote = match &connect {
                Some(connect) => Remote::coming_back(connect.back().cloned()),
                None => Remote::default(),
            };
            native.remote_control = super::remote::RemoteControl::default();
            native.remote_control.at_startup = at_startup;
        }
        // The mode it was in, as `--resume` keeps none (part 3b), and the model and effort
        // chosen (part 3c).
        let native = self.hosting.natives.map.get_mut(&key);
        let (permission_mode, (model, effort)) = native.map_or((None, (None, None)), |native| {
            (native.mode.for_start(), native.choice.for_start())
        });
        let waker = self.waker.clone();
        NativeOrder {
            buffer,
            trust: crate::sessions::start::trust::ByRecord::No,
            by_claim: false,
            gate: crate::sessions::start::space_gate::ByGate::No,
            remote: connect.map_or(connect::Leave::Blocked, connect::Leave::Connect),
            settings: self.terminal_settings(),
            env: self.configuration.session_env().to_vec(),
            out: Box::new(move |out| {
                waker.send(UserEvent::NativeSession(key, out));
            }),
            permission_mode,
            model,
            effort,
            past: None,
            tui_to_end: None,
            host: self.configuration.session_host(),
            opencode: None,
        }
    }

    /// Native session `key`'s process runs, as the start thread says: its `initialize` has its
    /// time from now, however long its host took to start it (ADR 0312).
    pub(super) fn native_process_started(&mut self, key: SessionKey) {
        self.set_native_state(key, NativeState::Running);
        let native = self.hosting.natives.map.get_mut(&key);
        if let Some(control) = native.and_then(|native| native.control.as_mut()) {
            control.process_started(std::time::Instant::now());
        }
    }

    /// A native session buffer for session `key`, named `name`, running in `directory`, with
    /// its rows, and `first` as the message oso sent.
    pub(super) fn add_native_buffer(
        &mut self,
        key: SessionKey,
        name: &str,
        directory: PathBuf,
        first: Option<First<'_>>,
    ) -> BufferId {
        // One that starts is not in the table yet, and gets the name of its own once it is on opencode.
        let driver = (self.hosting.table.get(key)).map_or(Driver::Claude, |s| s.driver);
        let called = self.session_buffer_name(key, driver, name);
        let buffer = new_transcript(&mut self.editor, called);
        self.mark_session_buffer(key, buffer);
        // Whole if it begins with its first message here: another reads its earlier turns, or never hears of them.
        let home = directory.to_string_lossy().into_owned();
        let ran = Record::new(From::Stream, home, first.is_some());
        let mut rows = Rows::new(directory);
        // The first that waits: it passes none over.
        let _ = match first {
            Some(First { text, from: None }) => rows.sent_first(text),
            Some(First {
                text,
                from: Some(from),
            }) => rows.sent_brief(text, from),
            None => None,
        };
        let native = Native {
            driver,
            opencode: None,
            buffer,
            rows,
            placed: Placed::default(),
            tail: Tail::default(),
            notice: None,
            sending: super::sending::Drawn::default(),
            widths: Widths::default(),
            room: self.transcripts_scale(),
            stream: None,
            state: NativeState::Starting,
            line: None,
            questions: None,
            first: first.is_some(),
            ended: None,
            result: None,
            result_of: None,
            calls: HashMap::new(),
            pictures: Default::default(),
            signs: super::signs::Signs::new(self.configuration.marks_as_images()),
            // Its first message's turn is under way once it runs.
            composing: composer::Composing::starting(first.is_some()),
            markdown: markdown::Marks::default(),
            told: super::told::Told::default(),
            unseen: false,
            spoke: first.is_some(),
            control: None,
            interrupt: Interrupt::new(interrupting::SIGNALS),
            commands: SlashCommands::default(),
            slash_rows: None,
            cli_id: None,
            moved: false,
            status: status::StatusState::default(),
            mode: ModeState::default(),
            choice: Choice::default(),
            remote: Remote::default(),
            remote_control: super::remote::RemoteControl::default(),
            todo: todo::TodoStrip::default(),
            notes_after_past: None,
            resuming_for: super::resumed::ResumeFor::default(),
            not_resumed: None,
            may_have_gone_on: false,
            cut: super::opencode::Cut::default(),
            stopped_past: super::stopped::StoppedPast::None,
            earlier: Default::default(),
            side: Default::default(),
            turn: Default::default(),
            ran,
        };
        self.hosting.natives.map.insert(key, native);
        // Its composer, docked under it (ADR 0170), hidden as a session with a conversation opens: a new
        // one's start shows it (ADR 0308, "Called and put away, as amended").
        self.dock_composer(key, buffer, name);
        (self.editor).set_dock_hidden(buffer, DockSlot::Composer, true);
        buffer
    }

    /// Brings native session `key` back as a buffer with no process, which says so. Nothing
    /// starts; its earlier turns are read once its buffer is shown (part 5c).
    pub(in crate::app::sessions::hosting) fn bring_back_native(&mut self, key: SessionKey) {
        let Some(session) = self.hosting.table.get(key) else {
            return;
        };
        let (name, directory) = (session.name.clone(), session.directory.clone());
        let driver = session.driver;
        let buffer = self.add_native_buffer(key, &name, directory, None);
        self.editor.set_running(buffer, false);
        self.set_native_state(key, NativeState::Stopped);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            // Kept in the record, so it had a conversation.
            native.spoke = true;
            native.driver = driver;
            native.rows.runs_on(driver.name());
            let change = native.rows.note(match driver {
                Driver::Claude => STOPPED_NOTE,
                Driver::Opencode => STOPPED_ON_OPENCODE,
            });
            draw(&mut self.editor, native, [change]);
        }
        // Its earlier turns are read from Claude Code's transcripts, which has none of opencode's.
        if driver == Driver::Claude {
            self.native_stopped_unread(key);
        }
        if let Some(session) = self.hosting.table.get_mut(key) {
            session.buffer = Some(buffer);
            session.run = Run::Stopped;
        }
    }
}

/// Whether `brief` says anything: a blank one is none, and starts nothing natively on its own.
pub(in crate::app::sessions::hosting) fn has_brief(brief: Option<&str>) -> bool {
    brief.is_some_and(|brief| !brief.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use super::new_transcript;
    use crate::sessions::driver::Driver;

    #[test]
    fn a_transcript_wraps() {
        let mut editor = Editor::default();
        let id = new_transcript(
            &mut editor,
            crate::app::sessions::hosting::buffer_name(Driver::Claude, "s"),
        );
        let buffer = editor.buffer(id).unwrap();
        assert!(buffer.is_native_session() && buffer.wraps());
    }
}
