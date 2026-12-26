//! Native sessions whose `claude -p` ran on over `oso-restart` (ADR 0281, section 4): the new
//! instance takes each over, its process and its pipes, where the instance before left it.
//!
//! Must not depend on: sockets or the restart's order; the state comes with `import-state`, and
//! the pipes with `import-pipes`, from the parent alone.
//!
//! - **Held.** What the state carries of each session, and the pipes that came for it, are held
//!   until the instance before has gone and the record is read, as the sessions it names to
//!   resume are. If it stays, or does not go, they are dropped: only this instance's copies
//!   close, and the instance going reads its streams again.
//! - **Checked.** The record has the id as a stopped native session with its buffer; its pipes
//!   came; the process with its id still started when the state says (`Carried`); and
//!   `Stream::adopt` finds three pipes. One that fails is not taken over: its pipes close, its
//!   process is sent `SIGTERM` if it is still the one carried, and it resumes with `--resume`
//!   as part 4c's do, saying why.
//! - **Taken over.** Its earlier rows are read again from the transcript first, on a thread of
//!   its own, then one note, "Carried over oso-restart.", then its stream from where the
//!   instance before stopped reading. Its control layer, mode, model, effort, turn, Remote
//!   Control, to-do strip and sent texts are as the state says, read again from the CLI's own
//!   lines where it carries them (PR 4's Q1 (a)); each open request is made again from the CLI's
//!   own line, by the reader a live one goes through, and answered to the same process.
//! - **Repeats.** What its stream says that the transcript drew already is dropped, until the
//!   first thing it did not draw (question 2 (a) of step 5a).

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use super::resumed::ResumeFor;
use super::{interrupting, note::NativeState};
use crate::app::App;
use crate::carry::native_carried::NativeCarried;
use crate::carry::natives::NativeResume;
use crate::carry::{Passed, Reply};
use crate::sessions::driver::Lines;
use crate::sessions::driver::claude::wire::remote::RemoteId;
use crate::sessions::driver::event::Event;
use crate::sessions::hosted::Run;
use crate::sessions::native::choice::Choice;
use crate::sessions::native::compacting::Compacting;
use crate::sessions::native::control::Control;
use crate::sessions::native::interrupt::Interrupt;
use crate::sessions::native::mode::ModeState;
use crate::sessions::native::remote::Remote;
use crate::sessions::start::connect::Place;
use crate::sessions::stream::{self, Pipes, Stream};
use crate::sessions::worker::SessionKey;

/// The note a session carried over a restart shows, after its earlier turns: with its pipes,
/// or attached from its host (ADR 0312, step 5).
pub(super) const CARRIED: &str = "Carried over oso-restart.";

/// What a session carried runs on: a state that names another driver is refused as it is imported
/// (`handover/import.rs`).
const LINES: Lines = Lines::Claude;

/// A native session the state carries running, with the CLI's own lines it carries.
#[derive(Debug)]
pub(in crate::app) struct CarriedNative {
    pub(in crate::app) entry: NativeCarried,
    /// Its last `system/init` line, and its answer to `initialize`.
    pub(in crate::app) init: Option<String>,
    pub(in crate::app) control: Option<String>,
    /// The lines of its last to-do call and its result, one a line (question 1 (a)).
    pub(in crate::app) todo: Option<String>,
    /// Each open `can_use_tool`'s line, the oldest first.
    pub(in crate::app) asks: Vec<String>,
    /// The texts sent it that it has not replayed, the oldest first.
    pub(in crate::app) sent: Vec<String>,
    /// What the instance before read past its last whole line.
    pub(in crate::app) rest: Vec<u8>,
}

/// What the new instance holds of the native sessions a restart carries running.
#[derive(Debug, Default)]
pub(in crate::app) struct Adopting {
    carried: Vec<CarriedNative>,
    /// Each one's pipes, once they came.
    pipes: Vec<Option<Pipes>>,
    /// Those being taken over, until their stream is here: what they resume as if it fails.
    under_way: HashMap<SessionKey, UnderWay>,
    /// Those taken over whose stream may say again what their transcript drew: the ids drawn,
    /// once their first events came.
    repeats: HashMap<SessionKey, Option<HashSet<String>>>,
}

impl Adopting {
    /// How many sessions are carried running, to be taken over.
    pub(in crate::app::sessions::hosting::native) fn carried_count(&self) -> usize {
        self.carried.len()
    }

    /// Whether session `id` is carried running, to be taken over once the instance before has
    /// gone, or is being taken over.
    pub(in crate::app::sessions::hosting::native) fn holds(&self, id: &str) -> bool {
        (self.carried.iter()).any(|carried| carried.entry.resume.id == id)
    }

    /// Whether session `key` is being taken over, until its stream is here or will not be.
    pub(in crate::app::sessions::hosting::native) fn takes(&self, key: SessionKey) -> bool {
        self.under_way.contains_key(&key)
    }

    /// Takes `fds`, the pipes of the carried sessions `first` to `first + count`, three each:
    /// refused, and they close, unless each of those sessions is carried and has none yet.
    fn take_pipes(
        &mut self,
        first: usize,
        count: usize,
        fds: Vec<crate::carry::fds::Fd>,
    ) -> Result<(), String> {
        let fits = (first.checked_add(count))
            .and_then(|end| self.pipes.get(first..end))
            .is_some_and(|slots| count > 0 && slots.iter().all(Option::is_none));
        if !fits || fds.len() != 3 * count {
            return Err("the pipes do not match the sessions carried".into());
        }
        let mut fds = fds.into_iter();
        for slot in &mut self.pipes[first..first + count] {
            let (Some(stdin), Some(stdout), Some(stderr)) = (fds.next(), fds.next(), fds.next())
            else {
                break;
            };
            *slot = pipes(stdin, stdout, stderr);
        }
        Ok(())
    }
}

#[derive(Debug)]
struct UnderWay {
    resume: NativeResume,
    process: oso_platform::process::Carried,
    asks: Vec<String>,
}

impl App {
    /// The new instance took over a state that carries `carried` running: held until the
    /// instance before has gone, with their pipes once they come.
    pub(in crate::app) fn natives_carried_running(&mut self, carried: Vec<CarriedNative>) {
        // A dev build's end-to-end flow has each process end in the gap: it has ended by the
        // time it would be taken over, once the instance before has gone.
        #[cfg(feature = "dev")]
        if std::env::var_os("OSO_DEV_CARRIED_ENDED").is_some() {
            for carried in &carried {
                let process = &carried.entry.process;
                terminate(&oso_platform::process::Carried::new(
                    process.pid,
                    process.started,
                ));
            }
        }
        let adopting = &mut self.hosting.natives.resuming.adopting;
        adopting.pipes = carried.iter().map(|_| None).collect();
        adopting.carried = carried;
    }

    /// `import-pipes`: the pipes of the carried sessions `first` to `first + count`, three each,
    /// from the parent alone, once.
    pub(in crate::app) fn native_pipes_imported(
        &mut self,
        first: usize,
        count: usize,
        passed: Passed,
    ) -> Reply {
        if !passed.parent {
            return Err(
                "a session's pipes go only to the process that started this instance".into(),
            );
        }
        (self.hosting.natives.resuming.adopting).take_pipes(first, count, passed.brought)?;
        Ok(serde_json::json!({ "holding": count }))
    }

    /// The instance before stays, or did not go: nothing carried running is taken over, and
    /// what came for it closes.
    pub(super) fn natives_carried_running_dropped(&mut self) {
        let adopting = &mut self.hosting.natives.resuming.adopting;
        adopting.carried.clear();
        adopting.pipes.clear();
    }

    /// The instance before has gone and the record is read: each session carried running is
    /// taken over, or resumed if it cannot be.
    pub(super) fn adopt_natives_carried(&mut self) {
        let adopting = &mut self.hosting.natives.resuming.adopting;
        let carried = std::mem::take(&mut adopting.carried);
        let pipes = std::mem::take(&mut adopting.pipes);
        for (carried, pipes) in carried.into_iter().zip(pipes) {
            self.adopt_native(carried, pipes);
        }
    }

    fn adopt_native(&mut self, carried: CarriedNative, pipes: Option<Pipes>) {
        let entry = &carried.entry;
        let process = oso_platform::process::Carried::new(entry.process.pid, entry.process.started);
        let key = (self.hosting.table.iter())
            .find(|session| session.id.as_str() == entry.resume.id)
            .filter(|session| session.native && session.run == Run::Stopped)
            .map(|session| session.key)
            .filter(|key| self.hosting.natives.has(*key));
        let Some(key) = key else {
            // No buffer shows it: nothing could read it, so nothing runs on unseen.
            log::debug!("oso-restart: no stopped native session named so to take over");
            terminate(&process);
            return;
        };
        let why = match (pipes, process.runs()) {
            (_, Ok(false)) => Err("claude ended during oso-restart"),
            (_, Err(_)) => Err("when its claude started could not be checked"),
            (None, Ok(true)) => Err("its pipes did not come"),
            (Some(pipes), Ok(true)) => Ok(pipes),
        };
        match why {
            Ok(pipes) => self.take_over(key, carried, process, pipes),
            Err(why) => self.not_taken_over(key, &carried.entry.resume, &process, why),
        }
    }

    /// Session `key`, carried as `carried`, is not taken over, as `why` says: its process ends,
    /// if it is still the one carried, and the session resumes as part 4c's do; what was sent
    /// it meanwhile waits for the person ("A send while a session is being attached").
    fn not_taken_over(
        &mut self,
        key: SessionKey,
        resume: &NativeResume,
        process: &oso_platform::process::Carried,
        why: &str,
    ) {
        terminate(process);
        let name = (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone());
        self.editor
            .message(format!("claude: {name}: {why}: resumed"));
        self.hosting.natives.resuming.asked.push(key);
        self.resume_native_carried(key, resume, ResumeFor::Restarted(resume.mode));
        self.composer_ended(key);
    }

    /// Takes session `key` over: its state as `carried` says, then its earlier rows and its
    /// stream on `oso-native-adopt`.
    fn take_over(
        &mut self,
        key: SessionKey,
        carried: CarriedNative,
        process: oso_platform::process::Carried,
        pipes: Pipes,
    ) {
        let CarriedNative {
            entry,
            init,
            control,
            todo,
            asks,
            sent,
            rest,
        } = carried;
        let Some(past) = self.taking_over(key, &entry, CARRIED, [init, control], asks) else {
            return;
        };
        self.carried_lines(key, todo.as_deref(), &sent);
        self.hosting
            .natives
            .resuming
            .adopting
            .repeats
            .insert(key, None);
        let directory = (self.hosting.table.get(key)).map(|session| session.directory.clone());
        let (waker, adopted) = (self.waker.clone(), self.waker.clone());
        let mut deliver: stream::Deliver = Box::new(move |out| {
            waker.send(crate::app::UserEvent::NativeSession(key, out));
        });
        let started = std::thread::Builder::new()
            .name("oso-native-adopt".into())
            .spawn(move || {
                if let (Some(ask), Some(directory)) = (&past, &directory) {
                    let past = crate::sessions::past::read(ask, directory);
                    deliver(stream::Out::Past(Box::new(past)));
                }
                let stream = adopt(process, pipes, rest, deliver);
                adopted.send(crate::app::UserEvent::NativeAdopted(key, Box::new(stream)));
            });
        if started.is_err() {
            self.native_adopted(key, Err("its thread did not start".into()));
        }
    }

    /// Takes session `key`'s state over as `entry` says, its `claude` running on, and says
    /// `note` where it begins, the CLI's `lines` (`system/init`, then its answer to
    /// `initialize`) read again first; its open `asks` are made again once its stream is here.
    /// What its earlier turns are to be read as, if they are; `None` if no buffer shows it.
    pub(super) fn taking_over(
        &mut self,
        key: SessionKey,
        entry: &NativeCarried,
        note: &str,
        lines: [Option<String>; 2],
        asks: Vec<String>,
    ) -> Option<Option<crate::sessions::native::past::PastAsk>> {
        let buffer = (self.hosting.natives.map.get(&key)).map(|native| native.buffer)?;
        // Its bridge asks the person's permission there (ADR 0165, step 2), and its oso tools
        // reach this instance through the channel, as a carried terminal session's do.
        self.start_sessions_socket();
        self.turn_agent_channel_on_for_a_session();
        // Its conversation went on in the instance before: what follows its rows is read, the
        // turn under way left open, as its process runs it on.
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.may_have_gone_on = true;
            native.rows.turn_goes_on(entry.turn.running);
            // It is not stopped: its process runs on here. How to resume it is said too, if
            // its earlier turns were read as a stopped one's before it was taken over.
            let hidden = super::buffer::OF_A_STOPPED_ONE.map(|note| native.rows.hide_note(note));
            super::draw(&mut self.editor, native, hidden.into_iter().flatten());
        }
        let id = (self.hosting.table.get(key)).map(|session| session.id.clone());
        let past = id.and_then(|id| self.native_wants_past(key, &id));
        self.native_note_row(key, note);
        self.carried_state(key, entry, lines);
        let pid = entry.process.pid;
        if let Some(session) = self.hosting.table.get_mut(key) {
            session.buffer = Some(buffer);
            session.run = Run::Running { child: Some(pid) };
            session.carried = true;
            session.started = Some(entry.process.started);
            session.bridge_bound =
                crate::app::sessions::hosting::carried::restored_bound(Some(pid), entry.bridge);
            // Its permission slot is the same bridge's (`Tie`): bound as the channel's, so that
            // that process, and no other, is let in again unasked on either.
            session.permission_bound = session.bridge_bound;
            session.archived = false;
            session.tui_process = None;
        }
        self.mark_session_buffer(key, buffer);
        self.editor.set_running(buffer, true);
        self.set_native_state(key, NativeState::Running);
        self.start_tracker(key, self.begun_before(key, &entry.turn));
        let under_way = UnderWay {
            resume: entry.resume.clone(),
            process: oso_platform::process::Carried::new(pid, entry.process.started),
            asks,
        };
        (self.hosting.natives.resuming.adopting.under_way).insert(key, under_way);
        Some(past)
    }

    /// Its control layer, mode, model, effort, Remote Control, turn and background work, as
    /// `entry` says, the CLI's `lines` (`system/init`, then its answer to `initialize`) read
    /// again first.
    fn carried_state(
        &mut self,
        key: SessionKey,
        entry: &NativeCarried,
        lines: [Option<String>; 2],
    ) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.first = false;
            native.ended = None;
            native.spoke = true;
            native.control = Some(Control::started(Instant::now()));
            native.interrupt = Interrupt::new(interrupting::SIGNALS);
            native.commands.new_process();
            native.cli_id = None;
            native.status.new_process();
            native.remote = Remote::default();
            native.remote_control = super::remote::RemoteControl::default();
        }
        let events = (lines.iter().flatten())
            .map(|line| LINES.parse(line.as_bytes()))
            .collect();
        self.native_events(key, events);
        let buffer = self
            .hosting
            .natives
            .map
            .get(&key)
            .map(|native| native.buffer);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let resume = &entry.resume;
        // The process's own, as its stream last said them: `system/init`'s may be older.
        native.mode = ModeState::adopted(resume.mode);
        native.choice = Choice::restarted(resume.model.as_deref(), resume.effort.as_deref());
        if let Some(control) = native.control.as_mut() {
            control.asked_before(entry.next_request);
        }
        if let Some(remote) = &resume.remote
            && let Some(id) = RemoteId::read(&remote.id)
        {
            native.remote.carried_on(id);
            native.remote_control.place = Some(Place {
                directory: remote.place,
                repository: remote.repository,
            });
        }
        if entry.turn.running {
            (native.composing).carried_turn(key, entry.turn.ran_ms.unwrap_or(0));
        }
        if entry.turn.compacting {
            native.status.compacting.state = Compacting::carried(Instant::now());
        }
        if let Some(buffer) = buffer {
            (self.editor).set_session_background(buffer, entry.background > 0);
        }
        self.remote_changed(key);
        self.native_note_changed(key);
    }

    /// Its to-do strip, from the CLI's own lines of its last to-do call, and the texts sent it
    /// that it has not replayed.
    fn carried_lines(&mut self, key: SessionKey, todo: Option<&str>, sent: &[String]) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let mut todo_changed = false;
        for line in todo.into_iter().flat_map(str::lines) {
            todo_changed |= native.todo.list.apply(&LINES.parse(line.as_bytes()));
        }
        let changes: Vec<_> = (sent.iter())
            .filter_map(|text| native.rows.sent(text))
            .collect();
        super::draw(&mut self.editor, native, changes);
        if todo_changed {
            self.draw_todo(key);
        }
    }

    /// Native session `key`'s stream was taken over, or why not.
    pub(in crate::app) fn native_adopted(
        &mut self,
        key: SessionKey,
        stream: Result<Stream, String>,
    ) {
        // Taken over from its host or not, it is awaited no longer.
        self.hosting.natives.resuming.attaching.awaited(key);
        let Some(under_way) = (self.hosting.natives.resuming.adopting.under_way).remove(&key)
        else {
            if let Ok(stream) = stream {
                stream.stop();
            }
            return;
        };
        let runs = (self.hosting.table.get(key)).is_some_and(|session| session.runs());
        match stream {
            Ok(stream) if runs && self.hosting.natives.map.contains_key(&key) => {
                let pid = stream.pid();
                if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                    native.stream = Some(stream);
                }
                // Each request that was open shows again, made as a live one is (ADR 0195).
                let asked = (under_way.asks.iter())
                    .filter_map(|line| stream::asked(LINES, line.as_bytes(), pid?));
                for requested in asked.collect::<Vec<_>>() {
                    self.native_asked(key, requested);
                }
                // A host keeps what the next oso needs again (ADR 0312, step 4b).
                self.keep_in_host(key);
                self.request_redraw();
            }
            // It ended meanwhile, and said so.
            Ok(stream) => stream.stop(),
            Err(why) => {
                self.hosting.natives.resuming.adopting.repeats.remove(&key);
                self.hosting.natives.resuming.attaching.ended(key);
                if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                    native.control_gone();
                }
                if let Some(buffer) = self.hosting.natives.map.get(&key).map(|n| n.buffer) {
                    self.editor.set_running(buffer, false);
                }
                self.hosting
                    .table
                    .ended(key, Some(0), super::super::now_ms());
                self.set_native_state(key, NativeState::Stopped);
                let why = format!("it could not be taken over: {why}");
                self.not_taken_over(key, &under_way.resume, &under_way.process, &why);
            }
        }
    }

    /// What native session `key`'s end, with `status`, is said as: a process carried over
    /// `oso-restart` is no child of this instance, so how it ended is not known, and that is
    /// no failure; it says so.
    pub(super) fn carried_end(&mut self, key: SessionKey, status: Option<i32>) -> Option<i32> {
        let carried = (self.hosting.table.get(key)).is_some_and(|session| session.carried);
        if let Some(native) = self.hosting.natives.map.get_mut(&key).filter(|_| carried) {
            native.rows.turn_goes_on(false);
        }
        // Its host said how it ended (ADR 0312, step 4b).
        let hosted = self.hosting.natives.resuming.attaching.ended(key);
        if !carried || hosted || status.is_some() {
            return status;
        }
        self.native_note_row(
            key,
            "claude ended: it came over oso-restart, so how is not known.",
        );
        Some(0)
    }

    /// Drops from `events` of native session `key`, taken over, what its transcript drew
    /// already, until the first event it did not draw: then nothing more is dropped.
    pub(super) fn drop_adopted_repeats(&mut self, key: SessionKey, events: &mut Vec<Event>) {
        let natives = &mut self.hosting.natives;
        let Some(seen) = natives.resuming.adopting.repeats.get_mut(&key) else {
            return;
        };
        let Some(native) = natives.map.get(&key) else {
            return;
        };
        // The past is drawn before the first events come: they share the stream's order.
        let seen = seen.get_or_insert_with(|| native.rows.kept_ids().into_iter().collect());
        let mut again = Vec::new();
        if drop_repeats(seen, events, &mut again) {
            natives.resuming.adopting.repeats.remove(&key);
        }
        self.run_again(key, &again);
    }
}

/// Drops from `events` those whose message `seen` holds, until the first that it does not,
/// adding to `again` the calls the dropped make: whether that one came, and nothing more is to
/// be dropped.
fn drop_repeats(seen: &HashSet<String>, events: &mut Vec<Event>, again: &mut Vec<String>) -> bool {
    let mut over = false;
    events.retain(|event| match uuid(event) {
        _ if over => true,
        Some(id) if seen.contains(id) => {
            super::attached::calls_of(event, again);
            false
        }
        Some(_) => {
            over = true;
            true
        }
        None => true,
    });
    over
}

/// The id of the message `event` is, if it is one the transcript holds.
pub(super) fn uuid(event: &Event) -> Option<&str> {
    match event {
        Event::Message(message) => message.uuid.as_deref(),
        Event::User { message, .. } => message.uuid.as_deref(),
        Event::Compacted(compacted) => compacted.uuid.as_deref(),
        _ => None,
    }
}

/// Ends `process` if it is still the one carried: nothing reads it any more.
fn terminate(process: &oso_platform::process::Carried) {
    if process.runs().unwrap_or(false) {
        let _ = process.signal(oso_platform::process::Signal::Terminate);
    }
}

/// The pipes three descriptors are, in the order the state's entry names them.
#[cfg(unix)]
fn pipes(
    stdin: crate::carry::fds::Fd,
    stdout: crate::carry::fds::Fd,
    stderr: crate::carry::fds::Fd,
) -> Option<Pipes> {
    Some(Pipes {
        stdin: stdin.into(),
        stdout: stdout.into(),
        stderr: stderr.into(),
    })
}

#[cfg(not(unix))]
fn pipes(
    stdin: crate::carry::fds::Fd,
    _: crate::carry::fds::Fd,
    _: crate::carry::fds::Fd,
) -> Option<Pipes> {
    match stdin {}
}

#[cfg(unix)]
fn adopt(
    process: oso_platform::process::Carried,
    pipes: Pipes,
    rest: Vec<u8>,
    deliver: stream::Deliver,
) -> Result<Stream, String> {
    Stream::adopt(LINES, process, pipes, rest, deliver).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn adopt(
    _: oso_platform::process::Carried,
    _: Pipes,
    _: Vec<u8>,
    _: stream::Deliver,
) -> Result<Stream, String> {
    Err("a running claude is not taken over on this system".into())
}

#[cfg(test)]
mod tests;
