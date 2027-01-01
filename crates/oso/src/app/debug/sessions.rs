//! The debugging sessions that go on (ADR 0371), on the UI thread: started, stepped and ended through
//! `oso-dap`'s `Session`, what they print, and what happens at a stop (`stops`).
//!
//! Must not depend on: the messages an adapter sends, but as its client reads them.
//!
//! - Just before the adapter starts, on the session's thread, the project's trust and the program's file
//!   are looked at again: one written since the build is not started.
//! - A breakpoint is sent as the row its line has in the text built from, never a guess. The output says of
//!   any other why it is not placed.
//! - A key is dropped while the step before it goes on, until the adapter says that it did not do it.
//! - A session ends when its output's buffer is gone or its project is no longer trusted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::{BuiltRow, DebugStep, DebugStop};
use oso_dap::answer::{OutputKind, Throw};
use oso_dap::ask::{Breakpoint, Expression, FileBreakpoints};
use oso_dap::session::{Answer, News, Order, Over, Report, Session, Stand, State, StopsAt, Waits};

use super::Done;
use super::chosen::Chosen;
use super::look::{self, By, Language};
use super::program::{Named, Program};
use super::shown::Fates;
use super::stack::Head;
use crate::app::runs::Tested;
use crate::app::shell_command::text::Decoder;
use crate::app::{App, UserEvent};
use crate::git::TrustedRoot;

mod conditions;
mod stops;

use conditions::StoodAt;
pub use stops::StopPlace;
use stops::{is_said, is_step};

/// Said of a test that nothing stops.
const NOWHERE: &str = " No breakpoint is set: C-c b b sets one";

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
    /// The stop whose calls the window shows, those of the thread looked at.
    known: Option<u64>,
    /// The thread that the person chose at this stop, if they did.
    chosen: Option<i64>,
    /// The one taken for the thread that stopped, where the debugger names none.
    taken: Option<i64>,
    ending: bool,
    language: Language,
    text: Decoder,
    /// What reads how its tests did, if it runs some.
    tested: Option<Tested>,
    /// What was sent for each file.
    sent: HashMap<PathBuf, Vec<Breakpoint>>,
    /// What became of them.
    pub(super) fates: Fates,
    pub(super) started: Instant,
    /// The stop whose place is known, with the file and the row in the text built from, if in a file of the
    /// project.
    stands: Option<(u64, (PathBuf, usize))>,
    /// The breakpoint with a condition that it stood at last.
    stood_at: Option<StoodAt>,
    /// The numbers of the breakpoints whose condition the adapter could not work out, as it said at this stop.
    wrong: Vec<i64>,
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

    pub(super) fn language(&self) -> Language {
        self.language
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

    /// The thread whose calls are shown at `stand`, and that a step is for.
    pub(super) fn thread(&self, stand: &Stand) -> Option<i64> {
        self.chosen.or(self.stopped_thread(stand))
    }

    /// The thread that stopped at `stand`, once known.
    fn stopped_thread(&self, stand: &Stand) -> Option<i64> {
        stand.stopped.thread.or(self.taken)
    }

    /// The stop whose calls of the thread looked at are known, and the one that a step was asked at.
    pub(super) fn known_and_left(&self) -> (Option<u64>, Option<u64>) {
        (self.known, self.left)
    }

    /// The person looks at `thread` until the program stands anew.
    pub(super) fn look_at_thread(&mut self, thread: i64) {
        self.chosen = Some(thread);
        self.known = None;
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

/// The line that says why a program does not stop at a panic or an exception.
fn no_stop(why: &str) -> String {
    let why = oso_dap::limits::shown(why, 1024);
    format!("The program does not stop at every failure: {why}\n")
}

/// Gives `tested` what a program of tests said, if that is the stream on which it tells how they did.
fn hear(tested: Option<&mut Tested>, kind: OutputKind, said: &str) {
    if let Some(tested) = tested {
        let told = if tested.is_told_as_errors() {
            OutputKind::ProgramErrors
        } else {
            OutputKind::Program
        };
        if kind == told {
            tested.read(said);
        }
    }
}

/// The line that says what oso refused the adapter.
fn not_done(what: &str) -> String {
    let what = oso_dap::limits::shown(what, MAX_NAME);
    format!("(oso refused what the debugger asked for: {what})\n")
}

/// Whether the adapter's words `said` are commands of a file that LLDB repeats as it carries them out: the
/// toolchain's formatters have some seventy. What a command answered is not one.
fn is_echo(said: &str) -> bool {
    !said.is_empty() && said.lines().all(|line| line.starts_with("(lldb) "))
}

impl App {
    /// Starts a session for `program`, which the person named `named`, by the adapter that a look found
    /// at `adapter`, as the person's settings have it `chosen`; `by` says which one it is. `unused` are lines on what is not used of
    /// the project's settings, and on why Rust's values are not shown well.
    pub(super) fn start_debug_session(
        &mut self,
        trust: TrustedRoot,
        named: Named,
        (program, adapter, chosen): (Program, &Path, Chosen),
        by: By,
        unused: &[String],
    ) {
        let root = trust.path().to_owned();
        self.debugger.last += 1;
        let number = self.debugger.last;
        let called = named.tests.as_ref().or(named.called.as_ref());
        let name = called.unwrap_or(&named.program);
        let name = oso_dap::limits::shown(name, MAX_NAME);
        let language = by.language();
        let tested = (named.tests.as_ref()).map(|_| Tested::new(by.tests()));
        let stops = tested.is_none() || self.editor.has_breakpoint(&root);
        let said = chosen.said(|name| std::env::var_os(name));
        let adapter_at = adapter.to_owned();
        let gate = look::gate(trust.clone(), named, program, (adapter_at, by), chosen);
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
        let unused: String = (said.iter().chain(unused))
            .map(|line| format!("{line}\n"))
            .collect();
        let head = format!(
            "Debugging {name} by {}\n{unused}\n",
            oso_dap::limits::shown(&adapter.display().to_string(), 1024)
        );
        self.calls_begin(trust.path());
        self.editor.empty_debug_output(output);
        self.editor.append_debug_output(output, &head);
        self.editor.set_debugging(output, true);
        let nowhere = if stops { "" } else { NOWHERE };
        self.editor.echo_withheld_text(starts(&name) + nowhere);
        self.debugger.live.push(Live {
            number,
            trust,
            name,
            output,
            session,
            state: State::Starting,
            told: None,
            left: None,
            known: None,
            chosen: None,
            taken: None,
            ending: false,
            language,
            text: Decoder::default(),
            tested,
            sent: HashMap::new(),
            fates: Fates::default(),
            started: Instant::now(),
            stands: None,
            stood_at: None,
            wrong: Vec::new(),
            goes: None,
        });
        self.send_stops_to(self.debugger.live.len() - 1);
        self.send_breakpoints_to(self.debugger.live.len() - 1);
    }

    /// Sends each session its breakpoints if any was set or taken away since.
    pub(super) fn send_breakpoints(&mut self) {
        let now = self.editor.breakpoints_changed();
        if std::mem::replace(&mut self.debugger.breakpoints, now) != now {
            for at in 0..self.debugger.live.len() {
                self.send_stops_to(at);
                self.send_breakpoints_to(at);
            }
        }
    }

    /// Tells the session `at` what its program is to stop at besides breakpoints. A panic is asked for in a Rust
    /// program alone, as its function is a name that another could have.
    fn send_stops_to(&mut self, at: usize) {
        let live = &self.debugger.live[at];
        let stops = self.editor.debug_stops();
        let throws = [
            (DebugStop::CppExceptions, Throw::Cpp),
            (DebugStop::ObjectiveCExceptions, Throw::ObjectiveC),
            (DebugStop::SwiftErrors, Throw::Swift),
        ];
        let throws = throws.into_iter().filter(|(kind, _)| stops.has(*kind));
        let python = live.language == Language::Python && stops.has(DebugStop::PythonExceptions);
        live.session.stops_at(StopsAt {
            rust_panics: live.language == Language::Rust && stops.has(DebugStop::RustPanics),
            throws: throws.map(|(_, throw)| throw).collect(),
            go_failures: live.language == Language::Go && stops.has(DebugStop::GoPanics),
            python_uncaught: python,
            python_escapes: python && live.tested.is_some(),
        });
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
            for BuiltRow {
                row,
                built,
                condition,
            } in rows
            {
                match built.map(u32::try_from) {
                    Ok(Ok(row)) => {
                        let typed = condition.as_ref().map(|typed| typed.as_str());
                        let condition = typed.and_then(Expression::new);
                        // Never without the condition it has.
                        if condition.is_some() == typed.is_some() {
                            known.push(Breakpoint { row, condition });
                        }
                    }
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
            (State::Standing(stand), by) => match live.thread(stand) {
                Some(thread) => {
                    live.left = Some(stand.number);
                    live.session.order(stand.number, order(by, thread));
                    return self.hand_stop_over(&root);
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
        let (mut heard, mut wrong) = (Vec::new(), Vec::new());
        let (mut failed, mut refused) = (None, false);
        for one in news {
            match one {
                News::Output(OutputKind::Telemetry, _) => {}
                News::Output(OutputKind::Adapter, said) if is_echo(&said) => {}
                News::Output(kind, said) => {
                    if kind == OutputKind::Adapter {
                        wrong.extend(conditions::wrong(&said));
                    }
                    let said = live.text.feed(said.as_bytes());
                    hear(live.tested.as_mut(), kind, &said);
                    text += &said;
                }
                News::Refused(what) => text += &not_done(&what),
                News::Told(told) => match &told.answer {
                    Answer::Failed(_) if !is_said(&told.order) => heard.push(told),
                    Answer::Failed(why) => {
                        // The program stands where it did, so the next key counts.
                        live.left = live.left.filter(|left| *left != told.stop);
                        refused |= is_step(&told.order);
                        failed = Some(oso_dap::limits::shown(why, 1024));
                        heard.push(told);
                    }
                    _ => heard.push(told),
                },
                News::Placed(file, placed) => {
                    live.fates.placed(&file, &placed);
                    let Err(why) = placed else { continue };
                    let place = oso_dap::limits::shown(&file.path().display().to_string(), 1024);
                    let why = oso_dap::limits::shown(&why, 1024);
                    text += &format!("No breakpoint is placed in {place}: {why}\n");
                }
                News::NoStop(why) => text += &no_stop(&why),
                News::Moved(placed) => live.fates.moved(&placed),
            }
        }
        let (output, root) = (live.output, live.root().to_owned());
        self.editor.append_debug_output(output, &text);
        let live = &mut self.debugger.live[at];
        let ran = matches!(live.state, State::Running);
        live.state = state.clone();
        match state {
            State::Ended(over) => self.debugging_ended(at, &over, &errors),
            State::Standing(stand) => {
                let stays = refused && live.told == Some(stand.number);
                self.debug_stopped(at, &stand);
                self.conditions_wrong(at, wrong);
                if stays {
                    self.debug_stays(at, &stand);
                }
                self.debug_told(at, &stand, heard);
            }
            State::Running if !ran => self.debugger.live[at].goes = Some(Instant::now()),
            State::Starting | State::Running | State::Ending(_) => {}
        }
        self.hand_stop_over(&root);
        if let Some(why) = failed {
            self.editor
                .echo_withheld_text(format!("The debugger did not do it: {why}"));
        }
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
        let told = match over {
            // One that the person ended tells nothing of its test.
            Over::Program(Some(code)) if !live.ending => {
                (live.tested.take()).and_then(|tested| tested.end(*code, &live.name))
            }
            _ => None,
        };
        let said = told.unwrap_or(said);
        text += &format!("\n{said}\n");
        self.editor.append_debug_output(live.output, &text);
        self.editor.set_debugging(live.output, false);
        self.calls_over(live.root(), Head::Over(said.clone()));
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

#[cfg(test)]
mod tests {
    use super::is_echo;

    #[test]
    fn only_commands_that_lldb_repeats_are_left_out() {
        assert!(is_echo("(lldb) type category enable Rust\n"));
        assert!(is_echo("(lldb) # Vec\n(lldb) # Rc\n"));
        assert!(!is_echo("(lldb) command source x\nerror: no such file\n"));
        assert!(!is_echo("oso: these Rust formatters are not known\n"));
        assert!(!is_echo(""));
    }
}
