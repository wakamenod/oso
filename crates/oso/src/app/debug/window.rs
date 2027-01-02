//! `*debug: NAME*` in the app (ADR 0371): when it opens and where, the call that the person looks at, and
//! the output in its place.
//!
//! Must not depend on: the messages an adapter sends, but as its client reads them.
//!
//! - It opens by itself at the first stop of a start that the person looks at. Closed since, it opens
//!   again only when they ask, or at the next start.
//! - It takes no window with a session, a terminal or a page, and the selection stays in the code.
//! - A file outside the project opens only as the person goes to its call.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::{Editor, VisitColumn};
use oso_core::frame::Way;
use oso_core::window::{Window, WindowId};
use oso_dap::session::{Order, State};

use super::behind::Behind;
use super::sessions::Live;
use super::stack::{Head, Row, Stack};
use super::values::{Values, Wanted};
use crate::app::App;
use crate::app::other_window::{ACROSS, other_or_split};
use crate::app::shell_command::shows_output;

mod line_values;
mod variables;
mod wanted;

/// How long a program runs, or the values are asked for, before the window says so.
pub(super) const STEP: Duration = Duration::from_millis(300);
/// How long an expression is worked out before the window says how to end the program.
pub(super) const SLOW: Duration = Duration::from_secs(5);

/// The window of the programs of one root.
pub(super) struct Calls {
    pub(super) root: PathBuf,
    buffer: BufferId,
    stack: Stack,
    values: Values,
    behind: Behind,
    /// What a key asked for.
    wanted: Wanted,
    /// The one of them that the last key asked for, until it is known.
    unseen: Option<u64>,
    /// Since when an expression is worked out, if the window does not say yet that it takes long.
    working: Option<Instant>,
    /// Since when the values of the call looked at are asked for, if the window does not say so yet.
    asked: Option<Instant>,
    rows: Vec<Row>,
    /// The row of the call looked at.
    chosen: Option<usize>,
    /// Whether this start has shown the window by itself.
    offered: bool,
}

impl Calls {
    /// When the window is to say that something it asked for takes long.
    pub(super) fn due(&self) -> Option<Instant> {
        let asked = self.asked.map(|since| since + STEP);
        let working = self.working.map(|since| since + SLOW);
        asked.into_iter().chain(working).min()
    }

    pub(super) fn buffer(&self) -> BufferId {
        self.buffer
    }

    /// The calls and the values that it shows.
    pub(super) fn shows(&self) -> (&Stack, &Values, &Wanted) {
        (&self.stack, &self.values, &self.wanted)
    }

    /// The row to show as chosen.
    pub(super) fn chosen(&self) -> Option<usize> {
        self.chosen
    }

    /// The place of the caller that the person went up to, if to one other than where the program stands.
    pub(super) fn caller(&self) -> Option<&(PathBuf, usize)> {
        let stack = &self.stack;
        let away = matches!(stack.head, Head::Stands(_)) && stack.chosen != stack.stands;
        stack
            .calls
            .get(stack.chosen)
            .filter(|_| away)?
            .place
            .as_ref()
    }
}

impl App {
    fn calls_of(&mut self, root: &Path) -> Option<&mut Calls> {
        (self.debugger.windows.iter_mut()).find(|calls| calls.root == root)
    }

    /// A program of `root` is started: the window is for it from now on.
    pub(super) fn calls_begin(&mut self, root: &Path) {
        if self.calls_of(root).is_none() {
            let buffer = self.editor.add_debug_window(root);
            self.debugger.windows.push(Calls {
                root: root.to_owned(),
                buffer,
                stack: Stack::default(),
                values: Values::default(),
                behind: Behind::default(),
                wanted: Wanted::default(),
                unseen: None,
                working: None,
                asked: None,
                rows: Vec::new(),
                chosen: None,
                offered: false,
            });
        }
        self.calls_over(root, Head::Starts);
        if let Some(calls) = self.calls_of(root) {
            calls.offered = false;
        }
    }

    /// Nothing is known any more of the program of `root`, but how it does.
    pub(super) fn calls_over(&mut self, root: &Path, head: Head) {
        self.change_window(root, |calls| {
            calls.stack = Stack {
                head,
                ..Stack::default()
            };
            (calls.values, calls.wanted) = (Values::default(), Wanted::default());
            calls.behind.stopped();
            calls.behind.show(None);
            (calls.asked, calls.working, calls.unseen) = (None, None, None);
        });
    }

    /// Changes the calls that the window of `root` shows, and writes it.
    pub(super) fn change_calls(&mut self, root: &Path, change: impl FnOnce(&mut Stack)) {
        self.change_window(root, |calls| change(&mut calls.stack));
    }

    /// Changes what the window of `root` says, and writes it. A cursor on a value stays on it.
    fn change_window(&mut self, root: &Path, change: impl FnOnce(&mut Calls)) {
        self.change_window_if(root, |calls| {
            change(calls);
            true
        });
    }

    /// As [`App::change_window`], but it is written only if `change` says that something shown changed.
    fn change_window_if(&mut self, root: &Path, change: impl FnOnce(&mut Calls) -> bool) {
        let Some(at) = (self.debugger.windows.iter()).position(|calls| calls.root == root) else {
            return;
        };
        if self
            .editor
            .buffer(self.debugger.windows[at].buffer)
            .is_none()
        {
            self.debugger.windows[at].buffer = self.editor.add_debug_window(root);
        }
        let calls = &mut self.debugger.windows[at];
        let on = calls.on_values(&self.editor);
        if !change(calls) {
            return self.hand_stop_over(root);
        }
        let mut shown = calls.stack.shown();
        calls.values.rows(&mut shown);
        (calls.wanted).rows(&mut shown, calls.place().map(|place| place.frame));
        (calls.rows, calls.chosen) = (shown.rows, shown.chosen);
        let buffer = calls.buffer;
        (self.editor).write_debug_window(buffer, &shown.text, &shown.marks);
        for (window, spot) in on {
            let is = |row: &Row| calls.spot(*row).as_ref() == Some(&spot);
            if let Some(row) = calls.rows.iter().position(is) {
                self.editor.put_on_debug_row(window, row);
            }
        }
        self.hand_stop_over(root);
    }

    /// Has the windows say of each program that runs for longer than a step takes that it does, so that
    /// nothing flickers as one steps.
    pub(super) fn calls_say_running(&mut self, now: Instant) {
        let long = |live: &mut Live| {
            let goes = live
                .goes
                .take_if(|goes| now.saturating_duration_since(*goes) >= STEP);
            goes.map(|_| live.root().to_owned())
        };
        let roots: Vec<_> = self.debugger.live.iter_mut().filter_map(long).collect();
        for root in &roots {
            self.change_window(root, |calls| {
                calls.stack.head = Head::Runs;
                calls.values.fade();
                calls.wanted.fade();
                calls.behind.show(None);
            });
        }
        let waited = self.values_say_late(now);
        if waited || !roots.is_empty() {
            self.show_debug_rows();
            self.request_redraw();
        }
    }

    /// At a stop that the person looks at: opens the window if this start has not. Beside a terminal it does not open by itself,
    /// but for the debugger's own, which stands where the window would.
    pub(super) fn offer_calls(&mut self, root: &Path) {
        let terminal = (self.debugger.live.iter())
            .find(|live| live.root() == root)
            .and_then(|live| live.terminal);
        let in_its_place =
            terminal.is_some_and(|terminal| !showing(&self.editor, terminal).is_empty());
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        if !std::mem::replace(&mut calls.offered, true) {
            let buffer = calls.buffer;
            if open(&mut self.editor, buffer, in_its_place) {
                self.choose_row(root);
            }
        }
    }

    /// `debug-show-window`.
    pub(super) fn show_calls(&mut self, buffer: BufferId) {
        let root = self.debug_root(buffer);
        // One killed since is made again.
        self.change_calls(&root, |_| {});
        let Some(calls) = self.calls_of(&root) else {
            return self.editor.echo("No program was debugged here");
        };
        calls.offered = true;
        let buffer = calls.buffer;
        if open(&mut self.editor, buffer, true) {
            self.choose_row(&root);
        } else {
            self.editor
                .echo("There is no room for the debugger's window");
        }
    }

    /// `RET` on the row `row` of the window.
    pub(super) fn visit_call(&mut self, buffer: BufferId, row: usize) {
        let Some(calls) = (self.debugger.windows.iter()).find(|calls| calls.buffer == buffer)
        else {
            return;
        };
        let root = calls.root.clone();
        match calls.rows.get(row) {
            Some(Row::Call(at)) => {
                let at = *at;
                self.look_at_call(&root, at, true);
            }
            Some(Row::Outside(first)) => {
                let (first, was) = (*first, calls.stack.chosen);
                self.change_calls(&root, |stack| stack.turn(first));
                if (self.calls_of(&root)).is_some_and(|calls| calls.stack.chosen != was) {
                    self.look_at_values(&root);
                }
            }
            Some(Row::More) => {
                let from = u32::try_from(calls.stack.calls.len()).unwrap_or(u32::MAX);
                self.ask_for_calls(&root, from);
            }
            Some(Row::Value(at)) => {
                let at = *at;
                self.turn_value(&root, at);
            }
            Some(Row::MoreValues(at)) => {
                let at = *at;
                self.more_values(&root, at);
            }
            Some(Row::Asked(of, at)) => {
                let of = (*of, *at);
                self.turn_asked(&root, of, false);
            }
            Some(Row::MoreAsked(of, at)) => {
                let of = (*of, *at);
                self.turn_asked(&root, of, true);
            }
            Some(Row::Thread(at)) => {
                let at = *at;
                self.choose_thread(&root, at);
            }
            Some(Row::Words) | None => self.editor.echo("Nothing to go to or to open on this line"),
        }
    }

    /// Asks the debugger for the calls from `from` on, of the stop shown.
    fn ask_for_calls(&mut self, root: &Path, from: u32) {
        let live = (self.debugger.live.iter()).find(|live| live.root() == root);
        if let Some(live) = live
            && let State::Standing(stand) = live.state()
            && let Some(thread) = live.thread(stand)
        {
            live.order(stand.number, Order::Frames { thread, from });
        }
    }

    /// `debug-up` and `debug-down`.
    pub(super) fn climb(&mut self, buffer: BufferId, up: bool) {
        let root = self.debug_root(buffer);
        let calls = (self.debugger.windows.iter()).find(|calls| calls.root == root);
        let Some(calls) = calls.filter(|calls| matches!(calls.stack.head, Head::Stands(_))) else {
            return self.editor.echo("No program stands here");
        };
        match calls.stack.beside(up) {
            Some(at) => self.look_at_call(&root, at, false),
            None if up => self.editor.echo("No caller further up"),
            None => self.editor.echo("No call further down"),
        }
    }

    /// Goes to the call `at` in the code's window, which is selected if `select`.
    fn look_at_call(&mut self, root: &Path, at: usize, select: bool) {
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        if !matches!(calls.stack.head, Head::Stands(_)) {
            return self.editor.echo("The program does not stand here any more");
        }
        let other = calls.stack.chosen != at;
        self.change_calls(root, |stack| stack.chosen = at);
        self.choose_row(root);
        if other {
            self.look_at_values(root);
        }
        self.show_call(root, at, select);
    }

    /// Shows the line of the call `at` in the code's window, which is selected if `select`.
    pub(super) fn show_call(&mut self, root: &Path, at: usize, select: bool) {
        let calls = self.calls_of(root);
        let call = calls.and_then(|calls| calls.stack.calls.get(at));
        let Some((path, row)) = call.and_then(|call| call.place.clone()) else {
            return (self.editor).echo_withheld_text("The debugger names no file for this call");
        };
        let here = self.editor.tiled().0.id();
        let Some(code) = code_window(&mut self.editor) else {
            return self.editor.echo("There is no room to show the file");
        };
        self.editor.select_window(code);
        let (now, _) = self.editor.line_since_built(&path, row);
        (self.editor).request_visit_at_column(
            path,
            oso_core::load::UNASKED,
            now + 1,
            VisitColumn::Chars(0),
        );
        self.serve_files();
        if !select {
            self.editor.select_window(here);
        }
    }

    /// Puts the cursors of the window on the call looked at.
    fn choose_row(&mut self, root: &Path) {
        let Some((buffer, Some(row))) = self
            .calls_of(root)
            .map(|calls| (calls.buffer, calls.chosen))
        else {
            return;
        };
        for window in showing(&self.editor, buffer) {
            self.editor.put_on_debug_row(window, row);
        }
    }

    /// Once the calls of a stop are known: the cursors of the window are where the program stands, but one on
    /// a value, which stays there as one steps.
    pub(super) fn calls_stopped(&mut self, root: &Path) {
        let Some(calls) = self
            .debugger
            .windows
            .iter()
            .find(|calls| calls.root == root)
        else {
            return;
        };
        let on: Vec<_> = (calls.on_values(&self.editor).into_iter())
            .map(|(window, _)| window)
            .collect();
        let (buffer, chosen) = (calls.buffer, calls.chosen);
        for window in showing(&self.editor, buffer) {
            if let Some(row) = chosen.filter(|_| !on.contains(&window)) {
                self.editor.put_on_debug_row(window, row);
            }
        }
        self.look_at_values(root);
    }

    /// Whether the window of the calls of `root` is on the screen.
    pub(super) fn calls_show(&self, root: &Path) -> bool {
        let calls = (self.debugger.windows.iter()).find(|calls| calls.root == root);
        calls.is_some_and(|calls| !showing(&self.editor, calls.buffer).is_empty())
    }

    /// `debug-toggle-output`: the output in the window's place, or back.
    pub(super) fn turn_calls(&mut self, buffer: BufferId) {
        let root = self.debug_root(buffer);
        self.change_calls(&root, |_| {});
        let calls = self.calls_of(&root).map(|calls| calls.buffer);
        let output = self.debug_output(&root);
        let (Some(calls), Some(output)) = (calls, output) else {
            return self.editor.echo("No program was debugged here");
        };
        let to = if buffer == output { calls } else { output };
        // The person may have left the window since they pressed the key.
        let here = self.editor.window();
        let window = if here.buffer() == buffer {
            Some(here.id())
        } else {
            showing(&self.editor, buffer).first().copied()
        };
        if !window.is_some_and(|window| self.editor.turn_debug_window(window, to)) {
            self.show_debugged_output(output);
        }
    }

    /// Shows the output, in the place of the window of its calls if that shows.
    pub(super) fn show_debugged_output(&mut self, output: BufferId) {
        if self.turns_calls_to(output) {
            return;
        }
        // The window of the code stays the code's, also if it showed this terminal before.
        let terminal = (self.editor.buffer(output)).is_some_and(Buffer::is_terminal);
        if !terminal || (self.editor.display_buffer_beside(output, shows_output)).is_err() {
            self.show_output(output);
        }
    }

    /// Shows the output with why the debugger of the program in `terminal` failed, and never in the window of the code: if the
    /// person is in the terminal, the other window is most likely the code's, so it goes there.
    pub(super) fn show_failed_debugger(&mut self, output: BufferId, terminal: BufferId) {
        if self.turns_calls_to(output) {
            return;
        }
        if self.editor.tiled().0.buffer() == terminal {
            self.editor.show(output);
        } else if self
            .editor
            .display_buffer_beside(output, shows_output)
            .is_err()
        {
            self.show_output(output);
        }
    }

    /// Whether the window of the calls of `output`'s root shows, which now shows `output`.
    fn turns_calls_to(&mut self, output: BufferId) -> bool {
        let root = self.debug_root(output);
        let calls = self.calls_of(&root).map(|calls| calls.buffer);
        let window = calls.and_then(|calls| showing(&self.editor, calls).first().copied());
        window.is_some_and(|window| self.editor.turn_debug_window(window, output))
    }
}

/// The windows that show `buffer`.
fn showing(editor: &Editor, buffer: BufferId) -> Vec<WindowId> {
    (editor.frame().windows().iter())
        .map(|(id, _)| *id)
        .filter(|id| (editor.window_by_id(*id)).is_some_and(|window| window.buffer() == buffer))
        .collect()
}

/// Whether what `window` shows may give way to the debugger's window.
fn gives_way(editor: &Editor, window: &Window) -> bool {
    let keeps =
        |buffer: &Buffer| buffer.is_native_session() || buffer.is_terminal() || buffer.is_page();
    window.docked().is_none()
        && editor.side_window() != Some(window.id())
        && !editor.in_area(window.id())
        && !editor.buffer(window.buffer()).is_none_or(keeps)
}

/// Shows `buffer` beside the code, the selection staying: where the output or a run is, else in the first
/// window that gives way, else in a new one. If all the others keep what they show, one is made below the
/// code only if it was `asked` for. Whether it shows.
fn open(editor: &mut Editor, buffer: BufferId, asked: bool) -> bool {
    if !showing(editor, buffer).is_empty() {
        return true;
    }
    let ours = |editor: &Editor, window: &Window| {
        gives_way(editor, window) && shows_output(editor, window)
    };
    let taken = (editor.window_beside(ours)).or_else(|| editor.window_beside(gives_way));
    let window = if let Some(window) = taken {
        editor.note_display(window, false);
        window
    } else {
        let here = editor.tiled().0.id();
        let others = |editor: &Editor, window: &Window| {
            window.docked().is_none() && editor.side_window() != Some(window.id())
        };
        if editor.window_beside(others).is_none() {
            match other_or_split(editor, Some(ACROSS)) {
                Ok(window) => window,
                Err(_) => return false,
            }
        } else {
            if !asked {
                return false;
            }
            let Ok(window) = editor.split_window(Way::Down, false) else {
                return false;
            };
            // A split from a docked window selects its host.
            editor.select_window(here);
            editor.note_display(window, true);
            window
        }
    };
    editor.show_in(window, buffer);
    true
}

/// The window to show a call's file in: the selected one unless it shows something of oso's own, else one
/// that shows a file, else another.
fn code_window(editor: &mut Editor) -> Option<WindowId> {
    let has_file = |editor: &Editor, window: &Window| {
        gives_way(editor, window)
            && (editor.buffer(window.buffer())).is_some_and(|buffer| buffer.path().is_some())
    };
    let here = editor.tiled().0;
    if has_file(editor, here) {
        return Some(here.id());
    }
    let not_ours = |editor: &Editor, window: &Window| {
        gives_way(editor, window)
            && (editor.buffer(window.buffer())).is_some_and(|buffer| buffer.mode() != Mode::Debug)
    };
    (editor.window_beside(has_file))
        .or_else(|| editor.window_beside(not_ours))
        .or_else(|| editor.split_window(Way::Down, false).ok())
}

#[cfg(test)]
mod tests;
