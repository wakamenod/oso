//! The variables and the threads in the debugger's window (ADR 0371): what is asked of the debugger for them,
//! and what `RET` does on their rows.
//!
//! Must not depend on: the messages an adapter sends, but as its client reads them.
//!
//! - At a stop, and as the person looks at another call, the call's scopes and the first one's values are
//!   asked for. All else is only once they open it, or ask for it by a key (`wanted`).
//! - No value of these is said in the echo area or logged.

use std::path::Path;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::window::WindowId;
use oso_dap::answer::Thread;
use oso_dap::ask::How;
use oso_dap::session::{Answer, Order, State, Told};

use super::{Calls, SLOW, STEP, showing};
use crate::app::App;
use crate::app::debug::stack::{Head, MARK, Reason, Row};
use crate::app::debug::values::{Ask, Way};

/// Said of a key on what is no longer so.
pub(super) const GONE: &str = "The program does not stand here any more";

/// What finds the row of a value again once the window is written anew.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    Value(Way),
    /// Of what a key asked for, by its number.
    Asked(u64, Way),
}

impl Calls {
    /// That of `row`, if it is a value's.
    pub(super) fn spot(&self, row: Row) -> Option<Spot> {
        match row {
            Row::Value(at) => Some(Spot::Value(self.values.way(at)?.clone())),
            Row::Asked(of, at) => {
                let (id, way) = self.wanted.key(of, at)?;
                Some(Spot::Asked(id, way))
            }
            _ => None,
        }
    }

    /// The windows whose cursor is on a value, with what finds it again.
    pub(super) fn on_values(&self, editor: &Editor) -> Vec<(WindowId, Spot)> {
        let on = |id: WindowId| {
            let window = editor.window_by_id(id)?;
            let text = editor.buffer(self.buffer)?.text();
            let row = text.offset_to_point(window.selections.primary().cursor).row;
            Some((id, self.spot(*self.rows.get(row)?)?))
        };
        (showing(editor, self.buffer).into_iter())
            .filter_map(on)
            .collect()
    }

    pub(super) fn stands(&self) -> bool {
        matches!(self.stack.head, Head::Stands(_))
    }
}

impl App {
    /// The program of `root` stands anew: what was known of its values is of the stop before.
    pub(in crate::app::debug) fn values_stopped(&mut self, root: &Path) {
        if let Some(calls) = self.calls_of(root) {
            calls.values.stopped();
            calls.wanted.stopped();
            calls.behind.stopped();
            (calls.asked, calls.working) = (None, None);
        }
    }

    /// Asks for the values of the call looked at. Those shown stay until the new ones are there.
    pub(super) fn look_at_values(&mut self, root: &Path) {
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        let Some(place) = calls.place() else {
            return self.change_window(root, |calls| {
                calls.values.none();
                calls.behind.show(None);
            });
        };
        let frame = place.frame;
        calls.values.look_at(place.of.clone(), frame);
        let looks = calls.wanted.look_at(&place);
        calls.asked = Some(Instant::now());
        self.ask_for(root, [Order::Scopes { frame }].into_iter().chain(looks));
        // With none before, it says that they are asked for.
        self.change_window(root, |_| {});
    }

    /// The program of `root` stands where it did, for `why`, as a step was refused: its calls and values are
    /// true again, and values that were still asked for are asked for again.
    pub(in crate::app::debug) fn calls_stay(&mut self, root: &Path, why: Reason) {
        let mut whole = true;
        self.change_window(root, |calls| {
            calls.stack.head = Head::Stands(why);
            whole = calls.values.stay() & calls.wanted.stay();
        });
        if whole {
            self.show_line_values(root);
        } else {
            self.look_at_values(root);
        }
    }

    /// Asks the debugger for `orders` at the stop shown.
    pub(super) fn ask_for(&self, root: &Path, orders: impl IntoIterator<Item = Order>) {
        let live = (self.debugger.live.iter()).find(|live| live.root() == root);
        if let Some(live) = live
            && let State::Standing(stand) = live.state()
        {
            for order in orders {
                live.order(stand.number, order);
            }
        }
    }

    /// The debugger told of scopes and values at the stop shown.
    pub(in crate::app::debug) fn values_told(&mut self, root: &Path, all: Vec<Told>) {
        if all.is_empty() {
            return;
        }
        let (one, all): (Vec<Told>, Vec<Told>) =
            (all.into_iter()).partition(|told| matches!(told.order, Order::Evaluate { .. }));
        let (places, all) = split_places(all);
        self.places_told(root, places);
        let mut asks: Vec<Order> = Vec::new();
        for told in one {
            asks.extend(self.value_told(root, told));
        }
        self.change_window_if(root, |calls| {
            for told in all {
                asks.extend(take(calls, told).into_iter().map(Ask::order));
            }
            asks.extend(calls.values.take_looks());
            // Until all of them are there, the window is left as it is.
            let there = !calls.values.wait() && !calls.wanted.wait();
            if there {
                calls.asked = None;
            }
            there
        });
        self.ask_for(root, asks);
        self.show_line_values(root);
    }

    /// The debugger answered a look or an expression: a list's that opens, or one that a key asked for. What to ask
    /// for next.
    fn value_told(&mut self, root: &Path, told: Told) -> Vec<Order> {
        if let Order::Evaluate { frame, text, how } = &told.order
            && *how == How::Look
            && let Some(calls) = self.calls_of(root)
            && calls.values.waits_for_look(*frame, text)
        {
            // One looks at the same value twice if a list and a look at it are open: a turn each.
            let holds = match &told.answer {
                Answer::Value(value) => value.holds,
                _ => None,
            };
            let ask = calls.values.looked(*frame, text, holds);
            return ask.map(Ask::order).into_iter().collect();
        }
        self.valued(root, told)
    }

    /// Has the windows show what came of the values that are asked for since longer than a step takes.
    /// Whether any did.
    pub(super) fn values_say_late(&mut self, now: Instant) -> bool {
        let long = |calls: &mut Calls| {
            let asked = (calls.asked).take_if(|at| now.saturating_duration_since(*at) >= STEP);
            asked.map(|_| calls.root.clone())
        };
        let roots: Vec<_> = (self.debugger.windows.iter_mut())
            .filter_map(long)
            .collect();
        for root in &roots {
            self.change_window(root, |calls| {
                calls.values.late();
                calls.wanted.late();
                calls.behind.show(None);
            });
        }
        let slow = |calls: &mut Calls| {
            let since = (calls.working).take_if(|at| now.saturating_duration_since(*at) >= SLOW);
            since.map(|_| calls.root.clone())
        };
        let works: Vec<_> = (self.debugger.windows.iter_mut())
            .filter_map(slow)
            .collect();
        for root in &works {
            self.change_window(root, |calls| calls.wanted.slow());
        }
        !roots.is_empty() || !works.is_empty()
    }

    /// `RET` on the value `at`: opens or closes it.
    pub(super) fn turn_value(&mut self, root: &Path, at: usize) {
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        if !calls.stands() {
            return self.editor.echo(GONE);
        }
        let turned = calls.values.turn(at);
        let looks = calls.values.take_looks();
        match turned {
            Ok(ask) => {
                self.ask_for(root, ask.map(Ask::order).into_iter().chain(looks));
                self.change_window(root, |_| {});
            }
            Err(why) => self.editor.echo(why),
        }
    }

    /// `RET` on the row for more parts of the value `at`.
    pub(super) fn more_values(&mut self, root: &Path, at: usize) {
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        if !calls.stands() {
            return self.editor.echo(GONE);
        }
        let ask = calls.values.more(at);
        self.ask_for(root, ask.map(Ask::order));
        self.change_window(root, |_| {});
    }

    /// `RET` on the value `node` of the item `of` that a key asked for, or with `more` on the row for more parts of
    /// it.
    pub(super) fn turn_asked(&mut self, root: &Path, (of, node): (usize, usize), more: bool) {
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        if !calls.stands() {
            return self.editor.echo(GONE);
        }
        let place = calls.place();
        let ask = if more {
            Ok(calls.wanted.more(of, node))
        } else {
            calls.wanted.turn(of, node, place.as_ref())
        };
        match ask {
            Ok(ask) => {
                self.ask_for(root, ask.map(Ask::order));
                self.change_window(root, |_| {});
            }
            Err(why) => self.editor.echo(why),
        }
    }

    /// The threads of the program of `root` are `threads`, and it shows the calls of the one numbered `of`.
    pub(in crate::app::debug) fn calls_threads(
        &mut self,
        root: &Path,
        of: Option<i64>,
        threads: Vec<Thread>,
    ) {
        self.change_calls(root, |stack| {
            stack.threads = (threads.into_iter())
                .map(|thread| {
                    // The arrow says which one is looked at, and a star that a value changed.
                    let name = thread.name.strip_prefix(MARK).unwrap_or(&thread.name);
                    (thread.id, name.to_owned())
                })
                .collect();
            stack.thread = of;
        });
    }

    /// `debug-toggle-threads`: a row for each thread, or none, in the window, which is selected.
    pub(in crate::app::debug) fn turn_threads(&mut self, buffer: BufferId) {
        let root = self.debug_root(buffer);
        let Some(calls) = self.calls_of(&root).filter(|calls| calls.stands()) else {
            return self.editor.echo("No program stands here");
        };
        if calls.stack.threads.len() < 2 {
            return (self.editor).echo_withheld_text("The debugger tells of no other thread");
        }
        self.change_calls(&root, |stack| stack.listed = !stack.listed);
        self.show_calls(buffer);
        let Some(calls) = self.calls_of(&root) else {
            return;
        };
        let (shown, thread) = (calls.buffer, calls.stack.thread);
        let is = |row: &Row| match row {
            Row::Thread(at) => calls.stack.threads.get(*at).map(|(id, _)| *id) == thread,
            _ => false,
        };
        let row = calls.rows.iter().position(is);
        let Some(window) = showing(&self.editor, shown).first().copied() else {
            return;
        };
        self.editor.select_window(window);
        if let Some(row) = row {
            self.editor.put_on_debug_row(window, row);
        }
    }

    /// `RET` on the thread `at`: its calls are asked for, and steps go by it until the program stands anew.
    pub(super) fn choose_thread(&mut self, root: &Path, at: usize) {
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        if !calls.stands() {
            return self.editor.echo(GONE);
        }
        let Some((thread, _)) = calls.stack.threads.get(at) else {
            return;
        };
        let thread = *thread;
        self.change_calls(root, |stack| {
            stack.listed = false;
            stack.thread = Some(thread);
        });
        if let Some(live) = (self.debugger.live.iter_mut()).find(|live| live.root() == root) {
            live.look_at_thread(thread);
        }
        self.hand_stop_over(root);
        self.ask_for(root, [Order::Frames { thread, from: 0 }]);
    }
}

/// Those of `all` that say where the variable of a number is declared, with it, and the others.
fn split_places(all: Vec<Told>) -> (Vec<(i64, Told)>, Vec<Told>) {
    let (mut places, mut others) = (Vec::new(), Vec::new());
    for told in all {
        match told.order {
            Order::Place { of } => places.push((of, told)),
            _ => others.push(told),
        }
    }
    (places, others)
}

/// Why `answer` is none.
pub(super) fn failed(answer: Answer) -> String {
    match answer {
        Answer::Failed(why) => oso_dap::limits::shown(&why, 256),
        _ => "the debugger answered something else".into(),
    }
}

/// Gives the values of `calls` what the debugger told. What to ask for next.
fn take(calls: &mut Calls, told: Told) -> Vec<Ask> {
    let Calls { values, wanted, .. } = calls;
    let mut parts = |ask, told| {
        // One asks for the same parts twice if a variable and a look at it are open: a turn each.
        if values.waits_for(ask) {
            values.parts(ask, told)
        } else {
            wanted.parts(ask, told)
        }
    };
    match (told.order, told.answer) {
        (Order::Scopes { frame }, Answer::Scopes(scopes)) => values.scopes(frame, Ok(scopes)),
        (Order::Scopes { frame }, answer) => values.scopes(frame, Err(failed(answer))),
        (Order::Variables { of, from }, Answer::Variables(all)) => parts(Ask { of, from }, Ok(all)),
        (Order::Variables { of, from }, answer) => parts(Ask { of, from }, Err(failed(answer))),
        _ => Vec::new(),
    }
}
