//! The debugging sessions that go on (ADR 0371), on the UI thread: started, stepped and ended through
//! `oso-dap`'s `Session`, what they print, and going to the line where a program stands.
//!
//! Must not depend on: the messages an adapter sends, but as its client reads them.
//!
//! - Just before the adapter starts, on the session's thread, the project's trust and the program's file
//!   are looked at again: one written since the build is not started.
//! - A breakpoint is sent as the row its line has in the text built from, never a guess. The output says of
//!   any other why it is not placed.
//! - At a stop the cursor goes to the innermost call whose file is a regular one under the root, and only
//!   while the person is in a file of that project with no prompt open.
//! - A key is dropped while the step before it goes on, until the adapter says that it did not do it.
//! - A session ends when its output's buffer is gone or its project is no longer trusted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::{DebugStep, VisitColumn};
use oso_dap::answer::{Frames, OutputKind, Thread, Why};
use oso_dap::ask::FileBreakpoints;
use oso_dap::session::{Answer, News, Order, Over, Report, Session, Stand, State, Waits};

use super::Done;
use super::look;
use super::program::{Named, Program};
use super::shown::Fates;
use super::stack::{Call, Head, Stack};
use crate::app::shell_command::text::Decoder;
use crate::app::{App, UserEvent};
use crate::git::TrustedRoot;

/// The most bytes of a program's name that are said.
const MAX_NAME: usize = 60;
/// How long oso's exit waits for the debuggers to end their programs, all together.
const QUIT_WAIT: Duration = Duration::from_secs(1);

/// A program under the debugger.
pub(super) struct Live {
    number: u64,
    trust: TrustedRoot,
    /// The program, as it is said.
    name: String,
    output: BufferId,
    session: Session,
    state: State,
    /// The stop that was told of last. A step that was refused comes back to it.
    told: Option<u64>,
    /// The stop that the program was told to go on from.
    left: Option<u64>,
    ending: bool,
    text: Decoder,
    /// The rows sent for each file.
    sent: HashMap<PathBuf, Vec<u32>>,
    /// What became of them.
    pub(super) fates: Fates,
    pub(super) started: Instant,
    /// The stop whose place is known, with the file and the row in the text built from, if in a file of the
    /// project.
    stands: Option<(u64, (PathBuf, usize))>,
    /// Since when it runs, if it does and the window of its calls does not say so yet.
    pub(super) goes: Option<Instant>,
}

impl Live {
    pub(super) fn root(&self) -> &Path {
        self.trust.path()
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn number(&self) -> u64 {
        self.number
    }

    pub(super) fn state(&self) -> &State {
        &self.state
    }

    /// The file and the row in the text built from where the program stands, once known, if in a file of the
    /// project.
    pub(super) fn stands(&self) -> Option<&(PathBuf, usize)> {
        let State::Standing(stand) = &self.state else {
            return None;
        };
        let (stop, at) = self.stands.as_ref()?;
        (*stop == stand.number).then_some(at)
    }

    /// Asks the debugger for `order` at the stop `stop`.
    pub(super) fn order(&self, stop: u64, order: Order) {
        self.session.order(stop, order);
    }

    /// Asks the program and its debugger to end, once.
    pub(super) fn end(&mut self) {
        if !std::mem::replace(&mut self.ending, true) {
            self.session.end();
        }
    }
}

/// Where the program of a session stands, and the calls that led there or a later part of them.
#[derive(Debug)]
pub struct StopPlace {
    session: u64,
    stop: u64,
    why: Why,
    /// The number of the first of `calls`.
    from: u32,
    calls: Vec<Call>,
    more: bool,
}

impl App {
    /// Starts a session for `program`, which the person named `named`, by the adapter that a look found
    /// at `adapter`.
    pub(super) fn start_debug_session(
        &mut self,
        trust: TrustedRoot,
        named: Named,
        program: Program,
        adapter: &Path,
    ) {
        let root = trust.path().to_owned();
        self.debugger.last += 1;
        let number = self.debugger.last;
        let name = oso_dap::limits::shown(&named.program, MAX_NAME);
        let gate = look::gate(trust.clone(), named, program, adapter.to_owned());
        let waker = self.waker.clone();
        let wake = Box::new(move || {
            let _ = waker.send(UserEvent::Debugger(Done::News(number)));
        });
        let thread = usize::try_from(number).unwrap_or_default();
        let session = match Session::start(thread, gate, wake, Waits::default()) {
            Ok(session) => session,
            Err(e) => {
                return self
                    .editor
                    .error(format!("The debugger did not start: {e}"));
            }
        };
        let output = self.debug_output(&root).unwrap_or_else(|| {
            let output = self.editor.add_debug_output(&root);
            self.debugger.outputs.retain(|(of, _)| *of != root);
            self.debugger.outputs.push((root, output));
            output
        });
        let head = format!(
            "Debugging {name} by {}\nThe variables of your shell are not passed to it.\n\n",
            oso_dap::limits::shown(&adapter.display().to_string(), 1024)
        );
        self.calls_begin(trust.path());
        self.editor.empty_debug_output(output);
        self.editor.append_debug_output(output, &head);
        self.editor.set_debugging(output, true);
        self.editor.echo_withheld_text(starts(&name));
        self.debugger.live.push(Live {
            number,
            trust,
            name,
            output,
            session,
            state: State::Starting,
            told: None,
            left: None,
            ending: false,
            text: Decoder::default(),
            sent: HashMap::new(),
            fates: Fates::default(),
            started: Instant::now(),
            stands: None,
            goes: None,
        });
        self.send_breakpoints_to(self.debugger.live.len() - 1);
    }

    /// Sends each session its breakpoints if any was set or taken away since.
    pub(super) fn send_breakpoints(&mut self) {
        let now = self.editor.breakpoints_changed();
        if std::mem::replace(&mut self.debugger.breakpoints, now) != now {
            for at in 0..self.debugger.live.len() {
                self.send_breakpoints_to(at);
            }
        }
    }

    /// Sends the session `at` the breakpoints of each file whose rows are not those sent last.
    fn send_breakpoints_to(&mut self, at: usize) {
        let live = &mut self.debugger.live[at];
        let mut files = self.editor.breakpoints_as_built(live.trust.path());
        for path in live.sent.keys() {
            if !files.iter().any(|(of, _)| of == path) {
                files.push((path.clone(), Vec::new()));
            }
        }
        let mut said = String::new();
        for (path, rows) in files {
            let mut known = Vec::new();
            for (row, built) in rows {
                match built.map(u32::try_from) {
                    Ok(Ok(row)) => known.push(row),
                    Ok(Err(_)) => {}
                    Err(why) => {
                        let place = path.strip_prefix(live.trust.path()).unwrap_or(&path);
                        let place = oso_dap::limits::shown(&place.display().to_string(), 1024);
                        let line = row + 1;
                        said +=
                            &format!("Breakpoint not placed: {place}:{line}: {}\n", why.words());
                    }
                }
            }
            if live.sent.get(&path).map_or(&[][..], Vec::as_slice) == known {
                continue;
            }
            if let Ok(file) = FileBreakpoints::new(&path, &known) {
                live.session.breakpoints(file);
                live.sent.insert(path, known);
            }
        }
        let output = live.output;
        self.editor.append_debug_output(output, &said);
    }

    /// The program of `buffer`'s root goes on `by`, or stops.
    pub(super) fn debug_goes(&mut self, buffer: BufferId, by: DebugStep) {
        let root = self.debug_root(buffer);
        let Some(live) = self
            .debugger
            .live
            .iter_mut()
            .find(|live| live.root() == root)
        else {
            return self.editor.echo("No program is debugged here");
        };
        let name = &live.name;
        let said = match (&live.state, by) {
            (State::Starting, _) => format!("{name} is starting"),
            (State::Ending(_) | State::Ended(_), _) => format!("{name} is ending"),
            (State::Running, DebugStep::Pause) => return live.session.order(0, Order::Pause),
            (State::Running, _) => format!("{name} runs: C-c b z stops it"),
            (State::Standing(_), DebugStep::Pause) => format!("{name} stands already"),
            (State::Standing(stand), _) if live.left == Some(stand.number) => return,
            (State::Standing(stand), by) => match stand.stopped.thread {
                Some(thread) => {
                    live.left = Some(stand.number);
                    return live.session.order(stand.number, order(by, thread));
                }
                None => "The debugger did not say which thread stopped".into(),
            },
        };
        self.editor.echo_withheld_text(said);
    }

    /// `debug-quit`: ends the program of `buffer`'s root, or gives its start up.
    pub(super) fn quit_debugging(&mut self, buffer: BufferId) {
        let root = self.debug_root(buffer);
        if self.no_start(&root) {
            return self.editor.echo("The program is not started");
        }
        match self
            .debugger
            .live
            .iter_mut()
            .find(|live| live.root() == root)
        {
            Some(live) => {
                live.end();
                let said = format!("Ending {}\u{2026}", live.name);
                self.editor.echo_withheld_text(said);
            }
            None => self.editor.echo("No program is debugged here"),
        }
    }

    /// `debug-show-output`.
    pub(super) fn show_debug_output(&mut self, buffer: BufferId) {
        match self.debug_output(&self.debug_root(buffer)) {
            Some(output) => self.show_debugged_output(output),
            None => self.editor.echo("No program was debugged here"),
        }
    }

    /// Ends the sessions whose output is gone or whose project is trusted no more.
    pub(super) fn end_sessions_not_wanted(&mut self) {
        for live in &mut self.debugger.live {
            let trusted = live.trust.project_trusted(&self.editor);
            if !trusted {
                live.trust.revoke();
            }
            if !trusted || self.editor.buffer(live.output).is_none() {
                live.end();
            }
        }
    }

    /// The programs under the debugger, by their sessions' numbers, with the output of each: what a restart
    /// refuses for, or was agreed to end.
    pub(in crate::app) fn programs_debugged(&self) -> Vec<(u64, BufferId)> {
        (self.debugger.live.iter())
            .map(|live| (live.number, live.output))
            .collect()
    }

    /// Ends every session as oso quits. With one, the exit waits for it, at most [`QUIT_WAIT`] for all.
    pub(in crate::app) fn leave_debugger(&mut self) {
        self.debugger.starting = None;
        let live = std::mem::take(&mut self.debugger.live);
        let sessions: Vec<&Session> = live.iter().map(|live| &live.session).collect();
        Session::quit(&sessions, QUIT_WAIT);
    }

    /// The session `number` has something to report.
    pub(super) fn debug_news(&mut self, number: u64) {
        let Some(at) = (self.debugger.live.iter()).position(|live| live.number == number) else {
            return;
        };
        let live = &mut self.debugger.live[at];
        let Some(report) = live.session.take_report() else {
            return;
        };
        let Report {
            state,
            news,
            lost,
            errors,
        } = report;
        let mut text = String::new();
        if lost > 0 {
            text += &format!("({lost} bytes of output are left out)\n");
        }
        let (mut frames, mut threads) = (None, None);
        let mut failed = None;
        for one in news {
            match one {
                News::Output(OutputKind::Telemetry, _) => {}
                News::Output(_, said) => text += &live.text.feed(said.as_bytes()),
                News::Refused(what) => {
                    let what = oso_dap::limits::shown(&what, MAX_NAME);
                    text += &format!("(oso refused what the debugger asked for: {what})\n");
                }
                News::Told(told) => match told.answer {
                    Answer::Frames(of) => frames = Some((told.stop, told.order, of)),
                    Answer::Threads(of) => threads = Some((told.stop, of)),
                    // The window does without them.
                    Answer::Failed(_) if told.order == Order::Threads => {}
                    Answer::Failed(why) => {
                        // The program stands where it did, so the next key counts.
                        live.left = live.left.filter(|left| *left != told.stop);
                        failed = Some(oso_dap::limits::shown(&why, 1024));
                    }
                    Answer::Scopes(_) | Answer::Variables(_) => {}
                },
                News::Placed(file, placed) => {
                    live.fates.placed(&file, &placed);
                    let Err(why) = placed else { continue };
                    let place = oso_dap::limits::shown(&file.path().display().to_string(), 1024);
                    let why = oso_dap::limits::shown(&why, 1024);
                    text += &format!("No breakpoint is placed in {place}: {why}\n");
                }
                News::Moved(placed) => live.fates.moved(&placed),
            }
        }
        let output = live.output;
        self.editor.append_debug_output(output, &text);
        let live = &mut self.debugger.live[at];
        let ran = matches!(live.state, State::Running);
        live.state = state.clone();
        match state {
            State::Ended(over) => self.debugging_ended(at, &over, &errors),
            State::Standing(stand) => {
                self.debug_stopped(at, &stand);
                self.debug_told(at, &stand, threads, frames);
            }
            State::Running if !ran => self.debugger.live[at].goes = Some(Instant::now()),
            State::Starting | State::Running | State::Ending(_) => {}
        }
        if let Some(why) = failed {
            self.editor
                .echo_withheld_text(format!("The debugger did not do it: {why}"));
        }
    }

    /// The debugger told of the threads or the calls of a stop: takes them if the session `at` stands at it
    /// still, at `stand`.
    fn debug_told(
        &mut self,
        at: usize,
        stand: &Stand,
        threads: Option<(u64, Vec<Thread>)>,
        frames: Option<(u64, Order, Frames)>,
    ) {
        let live = &self.debugger.live[at];
        let (number, root) = (live.number, live.root().to_owned());
        if let Some((_, of)) = threads.filter(|(stop, _)| *stop == stand.number) {
            self.calls_threads(&root, stand.stopped.thread, &of);
        }
        if let Some((stop, order, of)) = frames.filter(|(stop, ..)| *stop == stand.number) {
            let why = stand.stopped.why;
            let from = match order {
                Order::Frames { from, .. } => from,
                _ => 0,
            };
            self.debug_on_thread(move || {
                let more = look::has_more(from, &of);
                Done::Stands(StopPlace {
                    session: number,
                    stop,
                    why,
                    from,
                    calls: of
                        .frames
                        .into_iter()
                        .map(|of| look::call(&root, of))
                        .collect(),
                    more,
                })
            });
        }
    }

    /// The session `at` stands at `stand`: asks where, once a stop.
    fn debug_stopped(&mut self, at: usize, stand: &Stand) {
        let live = &mut self.debugger.live[at];
        live.goes = None;
        if live.told.replace(stand.number) == Some(stand.number) {
            return;
        }
        live.session.order(stand.number, Order::Threads);
        // Where it stands is told once that is known; the header says until then that it does.
        if let Some(thread) = stand.stopped.thread {
            return (live.session).order(stand.number, Order::Frames { thread, from: 0 });
        }
        let why = words(stand.stopped.why);
        let (said, root) = (
            format!("{} stopped: {why}", live.name),
            live.root().to_owned(),
        );
        self.change_calls(&root, |stack| stack.stopped(why, Vec::new(), false));
        self.editor.echo_withheld_text(said);
    }

    /// Goes to the line where a program stands, and shows its calls, if it stands there still.
    pub(super) fn debug_stands(&mut self, place: StopPlace) {
        let live = (self.debugger.live.iter_mut()).find(|live| {
            live.number == place.session
                && matches!(&live.state, State::Standing(at) if at.number == place.stop)
        });
        let Some(live) = live else {
            return;
        };
        let why = words(place.why);
        let (program, root) = (live.name.clone(), live.root().to_owned());
        let StopPlace { calls, more, .. } = place;
        if place.from > 0 {
            let from = place.from as usize;
            return self.change_calls(&root, |stack| stack.add(from, calls, more));
        }
        let at = (calls.iter().find(|call| call.inside)).and_then(|call| call.place.clone());
        live.stands = at.clone().map(|at| (place.stop, at));
        self.change_calls(&root, |stack| stack.stopped(why, calls, more));
        self.calls_stopped(&root);
        let (window, _) = self.editor.tiled();
        let here = window.buffer();
        let looks = (self.editor.buffer(here)).is_some_and(|buffer| buffer.path().is_some())
            && self.editor.prompt().is_none()
            && self.debug_root(here) == root;
        if looks {
            self.offer_calls(&root);
        }
        let Some((path, row)) = &at else {
            let said = format!("{program} stopped outside the project: {why}");
            return self.editor.echo_withheld_text(said);
        };
        let row = *row;
        let (now, moved) = self.editor.line_since_built(path, row);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = oso_dap::limits::shown(&name, MAX_NAME);
        let near = if moved {
            " or near it, as the file changed"
        } else {
            ""
        };
        let mut said = format!("{} stopped at {name}:{}{near}: {why}", program, now + 1);
        if looks {
            let column = VisitColumn::Chars(0);
            (self.editor).request_visit_at_column(
                path.clone(),
                oso_core::load::UNASKED,
                now + 1,
                column,
            );
            self.serve_files();
            if marks_tell(place.why, moved) {
                self.show_debug_rows();
                let starts = starts(&program);
                return self.editor.clear_echo_saying(&starts);
            }
        } else {
            said += " (C-c b has the debugger's keys)";
        }
        self.show_debug_rows();
        self.editor.echo_withheld_text(said);
    }

    /// The session `at` is over: says how, shows its output if it failed, and lets it go.
    fn debugging_ended(&mut self, at: usize, over: &Over, errors: &[String]) {
        let mut live = self.debugger.live.remove(at);
        let mut text = live.text.finish();
        let (said, failed) = match over {
            Over::Program(None) => (format!("{} ended", live.name), false),
            Over::Program(Some(0)) => (format!("{} ended with code 0", live.name), false),
            Over::Program(Some(code)) => (format!("{} ended with code {code}", live.name), true),
            Over::Asked => (format!("{} was ended", live.name), false),
            Over::Failed(why) => {
                for line in errors {
                    text += line;
                    text.push('\n');
                }
                let why = oso_dap::limits::shown(why, 1024);
                (format!("{} is no longer debugged: {why}", live.name), true)
            }
        };
        text += &format!("\n{said}\n");
        self.editor.append_debug_output(live.output, &text);
        self.editor.set_debugging(live.output, false);
        let over = Stack {
            head: Head::Over(said.clone()),
            ..Stack::default()
        };
        self.change_calls(live.root(), |stack| *stack = over);
        if failed && !live.ending {
            self.show_debugged_output(live.output);
        }
        self.editor.echo_withheld_text(said);
        self.debug_place_is_free();
    }
}

fn order(by: DebugStep, thread: i64) -> Order {
    match by {
        DebugStep::Continue => Order::Continue { thread },
        DebugStep::Over => Order::Next { thread },
        DebugStep::Into => Order::StepIn { thread },
        DebugStep::Out => Order::StepOut { thread },
        DebugStep::Pause => Order::Pause,
    }
}

/// What is said as the program `name` starts.
fn starts(name: &str) -> String {
    format!("Debugging {name}\u{2026}")
}

/// Whether the band, the arrow and the header say all there is of a stop the person looks at, so that no
/// message covers the code at each step (ADR 0371).
fn marks_tell(why: Why, moved: bool) -> bool {
    !moved && matches!(why, Why::Breakpoint | Why::Step | Why::Pause | Why::Entry)
}

/// Why a program stands, for a person.
fn words(why: Why) -> &'static str {
    match why {
        Why::Breakpoint => "breakpoint",
        Why::Step => "step",
        Why::Pause => "paused",
        Why::Entry => "start",
        Why::Exception => "it failed",
        Why::Other => "the debugger does not say why",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_in_view_is_said_only_if_the_marks_leave_something_out() {
        for why in [Why::Breakpoint, Why::Step, Why::Pause, Why::Entry] {
            assert!(marks_tell(why, false), "{why:?}");
            assert!(!marks_tell(why, true), "{why:?} on a line that moved");
        }
        for why in [Why::Exception, Why::Other] {
            assert!(!marks_tell(why, false), "{why:?}");
        }
    }
}
