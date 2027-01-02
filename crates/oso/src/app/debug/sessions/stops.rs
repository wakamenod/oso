//! What happens as a program under the debugger stands (ADR 0371): its threads, its calls and its values are
//! asked for, and the cursor goes to the line.
//!
//! Must not depend on: the messages an adapter sends, but as its client reads them.
//!
//! - The cursor goes to the innermost call whose file is a regular one under the root, and only while the
//!   person is in a file of that project with no prompt open. In the debugger's window they stay there, and the
//!   code beside it goes to the line.
//! - A step that is refused leaves the program where it stood. What was asked before it, and told while the
//!   program seemed to run, was let go and is asked for again.
//! - What is told of an earlier stop, or of a thread no longer looked at, is let go.
//! - An adapter need not say which thread stopped, and delve does not at a fatal error. Then it is the one that the
//!   adapter marks in its list, else the first. Where no calls are to be had, the window says all the same that the
//!   program stands, and why.

use std::path::Path;

use oso_core::editor::VisitColumn;
use oso_dap::answer::{Thread, Why};
use oso_dap::session::{Answer, Order, Stand, State, Told};

use super::{Done, MAX_NAME, look, starts};
use crate::app::App;
use crate::app::debug::stack::{Call, MARK, Reason};

/// The one of `threads` that stands for the one that stopped, where the adapter names none.
fn current(threads: &[Thread]) -> Option<i64> {
    let marked = threads.iter().find(|thread| thread.name.starts_with(MARK));
    marked.or(threads.first()).map(|thread| thread.id)
}

/// Whether it is said in the echo area that `order` was not done. Of the others the window says it, or does
/// without them.
pub(super) fn is_said(order: &Order) -> bool {
    !matches!(
        order,
        Order::Threads
            | Order::Scopes { .. }
            | Order::Variables { .. }
            | Order::Place { .. }
            | Order::Evaluate { .. }
    )
}

/// Whether the program goes on by `order`.
pub(super) fn is_step(order: &Order) -> bool {
    matches!(
        order,
        Order::Continue { .. } | Order::Next { .. } | Order::StepIn { .. } | Order::StepOut { .. }
    )
}

/// Where the program of a session stands, and the calls that led there or a later part of them.
#[derive(Debug)]
pub struct StopPlace {
    pub(in crate::app::debug) session: u64,
    pub(in crate::app::debug) stop: u64,
    why: Why,
    thread: i64,
    /// The number of the first of `calls`.
    from: u32,
    calls: Vec<Call>,
    more: bool,
}

impl App {
    /// Takes what the debugger told of a stop, if the session `at` stands at it still, at `stand`.
    pub(super) fn debug_told(&mut self, at: usize, stand: &Stand, heard: Vec<Told>) {
        let live = &self.debugger.live[at];
        let (number, root) = (live.number, live.root().to_owned());
        let mut values = Vec::new();
        for told in heard {
            if told.stop != stand.number {
                continue;
            }
            match (told.order, told.answer) {
                (_, Answer::Threads(of)) => {
                    self.take_thread(at, stand, current(&of));
                    let thread = self.debugger.live[at].thread(stand);
                    self.calls_threads(&root, thread, of);
                }
                (Order::Threads, _) => self.take_thread(at, stand, None),
                (Order::Frames { from: 0, .. }, Answer::Failed(_)) => {
                    self.stands_with_no_calls(at, stand);
                }
                (Order::Frames { thread, from }, Answer::Frames(of)) => {
                    let (root, why) = (root.clone(), stand.stopped.why);
                    self.debug_on_thread(move || {
                        let more = look::has_more(from, &of);
                        let calls = (of.frames.into_iter())
                            .map(|of| look::call(&root, of))
                            .collect();
                        Done::Stands(StopPlace {
                            session: number,
                            stop: told.stop,
                            why,
                            thread,
                            from,
                            calls,
                            more,
                        })
                    });
                }
                (order, answer) if !is_said(&order) => {
                    values.push(Told {
                        stop: told.stop,
                        order,
                        answer,
                    });
                }
                _ => {}
            }
        }
        self.values_told(&root, values);
    }

    /// The threads of the session `at` were told: where the debugger did not say which one stopped at `stand`, it is
    /// `of`, and its calls are asked for. With none the program stands all the same.
    fn take_thread(&mut self, at: usize, stand: &Stand, of: Option<i64>) {
        let live = &mut self.debugger.live[at];
        if live.stopped_thread(stand).is_some() || live.known == Some(stand.number) {
            return;
        }
        live.taken = of;
        match of {
            Some(thread) => (live.session).order(stand.number, Order::Frames { thread, from: 0 }),
            None => self.stands_with_no_calls(at, stand),
        }
    }

    /// The session `at` stands at `stand`, and no calls are to be had: the window says that it does and why, and is
    /// opened as at any stop.
    fn stands_with_no_calls(&mut self, at: usize, stand: &Stand) {
        let live = &mut self.debugger.live[at];
        // Of a thread that the person chose the window keeps what it had.
        if live.known == Some(stand.number) || live.chosen.is_some() {
            return;
        }
        live.known = Some(stand.number);
        let (why, root) = (live.reason(stand), live.root().to_owned());
        let said = format!("{} stopped: {}", live.name, why.text());
        self.change_calls(&root, |stack| stack.stopped(why, Vec::new(), false));
        self.calls_stopped(&root);
        if self.is_in_code(&root) {
            self.offer_calls(&root);
        }
        self.show_debug_rows();
        self.editor.echo_withheld_text(said);
    }

    /// Whether the person is in a file of the project at `root`, with no prompt open.
    fn is_in_code(&self, root: &Path) -> bool {
        let here = self.editor.tiled().0.buffer();
        self.editor.prompt().is_none()
            && self.debug_root(here) == root
            && (self.editor.buffer(here)).is_some_and(|buffer| buffer.path().is_some())
    }

    /// The session `at` stands at `stand`: asks where, once a stop.
    pub(super) fn debug_stopped(&mut self, at: usize, stand: &Stand) {
        let live = &mut self.debugger.live[at];
        live.goes = None;
        if live.told.replace(stand.number) == Some(stand.number) {
            return;
        }
        live.chosen = None;
        live.taken = None;
        live.wrong.clear();
        live.note_condition(stand, None);
        live.session.order(stand.number, Order::Threads);
        let root = live.root().to_owned();
        self.values_stopped(&root);
        let live = &self.debugger.live[at];
        // Where it stands is told once that is known; the header says until then that it does. Without a thread the
        // list of them says which.
        if let Some(thread) = stand.stopped.thread {
            (live.session).order(stand.number, Order::Frames { thread, from: 0 });
        }
    }

    /// A step was refused, and the session `at` stands at `stand` as before: the window says so again.
    pub(super) fn debug_stays(&mut self, at: usize, stand: &Stand) {
        let live = &self.debugger.live[at];
        let (root, thread) = (live.root().to_owned(), live.thread(stand));
        if live.known == Some(stand.number) {
            let stopped = thread == live.stopped_thread(stand);
            let why = if stopped {
                live.reason(stand)
            } else {
                "".into()
            };
            self.calls_stay(&root, why);
            return self.show_debug_rows();
        }
        live.session.order(stand.number, Order::Threads);
        if let Some(thread) = thread {
            (live.session).order(stand.number, Order::Frames { thread, from: 0 });
        }
    }

    /// The calls of the thread that the person chose are known: shows them, and its line if it is in the
    /// project. The selection stays in the window.
    fn thread_chosen(
        &mut self,
        root: &Path,
        why: Reason,
        thread: i64,
        calls: Vec<Call>,
        more: bool,
    ) {
        let stopped = (self.debugger.live.iter()).any(|live| {
            live.root() == root
                && matches!(&live.state, State::Standing(at)
                    if live.stopped_thread(at) == Some(thread))
        });
        let inside = calls.iter().position(|call| call.inside);
        let why = if stopped { why } else { "".into() };
        self.change_calls(root, |stack| stack.stopped(why, calls, more));
        self.calls_stopped(root);
        match inside {
            Some(at) => self.show_call(root, at, false),
            None => (self.editor).echo_withheld_text("This thread is in no call of the project"),
        }
        self.show_debug_rows();
    }

    /// Goes to the line where a program stands, and shows its calls, if it stands there still.
    pub(in crate::app::debug) fn debug_stands(&mut self, place: StopPlace) {
        self.leave_debug_terminal(&place);
        let live = (self.debugger.live.iter_mut()).find(|live| {
            live.number == place.session
                && matches!(&live.state, State::Standing(at)
                    if at.number == place.stop && live.thread(at) == Some(place.thread))
        });
        let Some(live) = live else {
            return;
        };
        let why = live.reason_at(&place);
        let wrong = why == Reason::WrongCondition;
        let said_why = why.text();
        let (program, root) = (live.name.clone(), live.root().to_owned());
        let StopPlace { calls, more, .. } = place;
        if place.from > 0 {
            let from = place.from as usize;
            return self.change_calls(&root, |stack| stack.add(from, calls, more));
        }
        let inside = calls.iter().position(|call| call.inside);
        let at = inside.and_then(|at| calls[at].place.clone());
        live.stands = at.clone().map(|at| (place.stop, at));
        live.known = Some(place.stop);
        if live.chosen.is_some() {
            return self.thread_chosen(&root, why, place.thread, calls, more);
        }
        self.change_calls(&root, |stack| {
            stack.stopped(why, calls, more);
            stack.thread = Some(place.thread);
        });
        self.calls_stopped(&root);
        let looks = self.is_in_code(&root);
        let here = self.editor.tiled().0.buffer();
        let free = self.editor.prompt().is_none() && self.debug_root(here) == root;
        let steps = free && (self.debugger.windows.iter()).any(|calls| calls.buffer() == here);
        if looks {
            self.offer_calls(&root);
        }
        let Some((path, row)) = &at else {
            let said = format!("{program} stopped outside the project: {said_why}");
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
        let mut said = format!(
            "{} stopped at {name}:{}{near}: {said_why}",
            program,
            now + 1
        );
        if looks {
            let column = VisitColumn::Chars(0);
            (self.editor).request_visit_at_column(
                path.clone(),
                oso_core::load::UNASKED,
                now + 1,
                column,
            );
            self.serve_files();
        } else if let Some(at) = inside.filter(|_| steps) {
            self.show_call(&root, at, false);
        } else {
            said += " (C-c b has the debugger's keys)";
        }
        self.show_debug_rows();
        let told = !wrong || self.calls_show(&root);
        if (looks || steps) && told && marks_tell(place.why, moved) {
            return self.editor.clear_echo_saying(&starts(&program));
        }
        self.editor.echo_withheld_text(said);
    }
}

impl super::Live {
    /// Why the program stands at `place`, whose calls are known now.
    fn reason_at(&mut self, place: &StopPlace) -> Reason {
        let State::Standing(stand) = self.state.clone() else {
            return words(place.why).into();
        };
        let first = place.calls.first().filter(|_| place.from == 0);
        let at = first.and_then(|call| call.place.as_ref());
        self.note_condition(&stand, at.map(|(path, row)| (&**path, *row)));
        self.reason(&stand)
    }
}

/// Whether the band, the arrow and the header say all there is of a stop the person looks at, so that no
/// message covers the code at each step (ADR 0371).
fn marks_tell(why: Why, moved: bool) -> bool {
    let told = [
        Why::Breakpoint,
        Why::Step,
        Why::Pause,
        Why::Interrupt,
        Why::Entry,
    ];
    !moved && told.contains(&why)
}

/// Why a program stands, for a person.
pub(super) fn words(why: Why) -> &'static str {
    match why {
        Why::Breakpoint => "breakpoint",
        Why::Step => "step",
        Why::Pause => "paused",
        Why::Interrupt => "interrupted",
        Why::Entry => "start",
        Why::Exception => "it failed",
        Why::Panic => "a panic",
        Why::Fatal => "a fatal error",
        Why::Thrown => "an exception is thrown",
        Why::Uncaught => "an exception that nothing catches",
        Why::Other => "the debugger does not say why",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_with_no_thread_is_the_marked_one_s_else_the_first_one_s() {
        let threads = |names: &[&str]| -> Vec<Thread> {
            (names.iter().zip(1..))
                .map(|(name, id)| Thread {
                    id,
                    name: (*name).into(),
                })
                .collect()
        };
        let marked = threads(&["[Go 1] main.main", "* [Go 7] main.worker"]);
        assert_eq!(current(&marked), Some(2));
        assert_eq!(current(&threads(&["[Go 1] main.main", "x"])), Some(1));
        assert_eq!(current(&[]), None);
    }

    #[test]
    fn a_stop_in_view_is_said_only_if_the_marks_leave_something_out() {
        for why in [
            Why::Breakpoint,
            Why::Step,
            Why::Pause,
            Why::Interrupt,
            Why::Entry,
        ] {
            assert!(marks_tell(why, false), "{why:?}");
            assert!(!marks_tell(why, true), "{why:?} on a line that moved");
        }
        for why in [Why::Exception, Why::Other] {
            assert!(!marks_tell(why, false), "{why:?}");
        }
    }
}
