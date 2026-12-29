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
use oso_dap::answer::Thread;
use oso_dap::session::{Order, State};

use super::sessions::Live;
use super::stack::{Head, Row, Stack};
use crate::app::App;
use crate::app::other_window::{ACROSS, other_or_split};
use crate::app::shell_command::shows_output;

/// How long a program runs before the window says that it does.
const STEP: Duration = Duration::from_millis(300);

/// The window of the programs of one root.
pub(super) struct Calls {
    pub(super) root: PathBuf,
    buffer: BufferId,
    stack: Stack,
    rows: Vec<Row>,
    /// The row of the call looked at.
    chosen: Option<usize>,
    /// Whether this start has shown the window by itself.
    offered: bool,
}

impl Calls {
    pub(super) fn buffer(&self) -> BufferId {
        self.buffer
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
                rows: Vec::new(),
                chosen: None,
                offered: false,
            });
        }
        self.change_calls(root, |stack| *stack = Stack::default());
        if let Some(calls) = self.calls_of(root) {
            calls.offered = false;
        }
    }

    /// Changes what the window of `root` says, and writes it.
    pub(super) fn change_calls(&mut self, root: &Path, change: impl FnOnce(&mut Stack)) {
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
        change(&mut calls.stack);
        let shown = calls.stack.shown();
        (calls.rows, calls.chosen) = (shown.rows, shown.chosen);
        let buffer = calls.buffer;
        (self.editor).write_debug_window(buffer, &shown.text, &shown.marks);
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
            self.change_calls(root, |stack| stack.head = Head::Runs);
        }
        if !roots.is_empty() {
            self.show_debug_rows();
            self.request_redraw();
        }
    }

    /// Says which of `threads` the one that stopped is.
    pub(super) fn calls_threads(&mut self, root: &Path, stopped: Option<i64>, threads: &[Thread]) {
        let at = (threads.iter()).position(|thread| Some(thread.id) == stopped);
        let thread = at.map(|at| (at + 1, threads.len()));
        self.change_calls(root, |stack| stack.thread = thread);
    }

    /// At a stop that the person looks at: opens the window if this start has not.
    pub(super) fn offer_calls(&mut self, root: &Path) {
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        if !std::mem::replace(&mut calls.offered, true) {
            let buffer = calls.buffer;
            if open(&mut self.editor, buffer, false) {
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
                let first = *first;
                self.change_calls(&root, |stack| stack.turn(first));
            }
            Some(Row::More) => {
                let from = u32::try_from(calls.stack.calls.len()).unwrap_or(u32::MAX);
                self.ask_for_calls(&root, from);
            }
            Some(Row::Words) | None => self.editor.echo("No call is on this line"),
        }
    }

    /// Asks the debugger for the calls from `from` on, of the stop shown.
    fn ask_for_calls(&mut self, root: &Path, from: u32) {
        let live = (self.debugger.live.iter()).find(|live| live.root() == root);
        if let Some(live) = live
            && let State::Standing(stand) = live.state()
            && let Some(thread) = stand.stopped.thread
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
        let place = calls
            .stack
            .calls
            .get(at)
            .and_then(|call| call.place.clone());
        self.change_calls(root, |stack| stack.chosen = at);
        self.choose_row(root);
        let Some((path, row)) = place else {
            return self.editor.echo("The debugger names no file for this call");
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

    /// Once the calls of a stop are known: the cursors of the window are where the program stands.
    pub(super) fn calls_stopped(&mut self, root: &Path) {
        self.choose_row(root);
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
        let root = self.debug_root(output);
        let calls = self.calls_of(&root).map(|calls| calls.buffer);
        let window = calls.and_then(|calls| showing(&self.editor, calls).first().copied());
        if !window.is_some_and(|window| self.editor.turn_debug_window(window, output)) {
            self.show_output(output);
        }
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
