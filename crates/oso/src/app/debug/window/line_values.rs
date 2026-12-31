//! The values behind the lines of the code while a program stands (ADR 0371): when the debugger is asked for the
//! lines that declare them, what comes of it, and the key that turns them off and on.
//!
//! Must not depend on: the messages an adapter sends, but as its client reads them.
//!
//! - They are those of the call looked at that its window has, so nothing more is asked of the program.
//! - None of them is said in the echo area or logged, and none stands in a file that may hold secrets.

use std::path::Path;

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;
use oso_core::syntax::Highlight;
use oso_dap::session::{Answer, Told};

use super::Calls;
use crate::app::App;
use crate::app::debug::behind::{At, Rows, names};
use crate::app::debug::stack::Call;

impl Calls {
    /// The call looked at, while the program stands.
    fn looked_at(&self) -> Option<&Call> {
        (self.stack.calls.get(self.stack.chosen)).filter(|_| self.stands())
    }

    /// What is shown behind lines, and how often that changed.
    pub(in crate::app::debug) fn behind(&self) -> (Option<&Rows>, u64) {
        self.behind.shown()
    }

    /// What stands behind the lines of the call looked at, once all of it is known. Nothing for one of no file, or of
    /// one that is not open or may hold secrets.
    fn values_behind(&self, editor: &Editor) -> Option<Rows> {
        let locals = self.values.locals()?;
        let call = self.looked_at()?;
        let (path, row) = call.place.clone()?;
        let source = call.source.as_deref()?;
        let line = line_of(editor, &path, row)?;
        let named = names(&line.0, |at| !line.1.get(at).is_some_and(|quiet| *quiet));
        let rows = self.behind.rows(&locals, At { source, row }, &named);
        Some(Rows { path, rows })
    }
}

/// The buffer of the open file at `path`.
fn buffer_of<'a>(editor: &'a Editor, path: &Path) -> Option<&'a Buffer> {
    let at = |buffer: &Buffer| (buffer.baseline()).is_some_and(|at| at.location == path);
    editor
        .buffers()
        .map(|(_, buffer)| buffer)
        .find(|buffer| at(buffer))
}

/// The text of the line that `row` of the text built from is now in the open file at `path`, and for each of
/// its bytes whether it is in a comment or a string. An empty one if it is another line by now, or a very long
/// one. None for a file that is not open or may hold secrets.
fn line_of(editor: &Editor, path: &Path, row: usize) -> Option<(String, Vec<bool>)> {
    let buffer = buffer_of(editor, path).filter(|buffer| !buffer.is_secret())?;
    let (now, guessed) = editor.line_since_built(path, row);
    let text = buffer.text();
    let (start, end) = (text.line_start(now), text.line_end(now));
    if guessed || end - start > MAX_LINE {
        return Some((String::new(), Vec::new()));
    }
    let line = text.slice(start..end).to_string();
    let highlights = buffer.highlights();
    let mut quiet = vec![false; line.len()];
    let mut offset = start;
    while let Some((run, highlight)) = highlights.and_then(|all| all.run_at(offset))
        && offset < end
    {
        if matches!(highlight, Some(Highlight::Comment | Highlight::String)) {
            quiet[offset - start..run.end.min(end) - start].fill(true);
        }
        offset = run.end.max(offset + 1);
    }
    Some((line, quiet))
}

/// The most bytes read of the line where a program stands.
const MAX_LINE: usize = 4096;

impl App {
    /// The debugger answered where variables are declared.
    pub(super) fn places_told(&mut self, root: &Path, all: Vec<(i64, Told)>) {
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        for (of, told) in all {
            let place = match told.answer {
                Answer::Place(place) => Some(place),
                _ => None,
            };
            calls.behind.told(of, place);
        }
    }

    /// Asks for the lines that declare the variables shown, and once all are known, shows the values behind them.
    /// Until then what was there stays.
    pub(super) fn show_line_values(&mut self, root: &Path) {
        if self.debugger.no_line_values {
            return;
        }
        let Some(at) = (self.debugger.windows.iter()).position(|calls| calls.root == root) else {
            return;
        };
        let calls = &mut self.debugger.windows[at];
        let Some(locals) = calls.values.locals() else {
            return;
        };
        let asks = calls.behind.ask(&locals);
        if !asks.is_empty() {
            return self.ask_for(root, asks);
        }
        if calls.behind.waits() {
            return;
        }
        let place = calls.looked_at().and_then(|call| call.place.as_ref());
        let closed = place.filter(|(path, _)| buffer_of(&self.editor, path).is_none());
        if let Some(path) = closed.map(|(path, _)| path.clone()) {
            calls.behind.wait_for_file(path);
        } else {
            let rows = calls.values_behind(&self.editor);
            calls.behind.show(rows);
        }
        self.show_debug_rows();
    }

    /// Shows the values of the calls whose files were not open as the values came, and are now.
    pub(in crate::app::debug) fn line_values_of_opened(&mut self) {
        let opened = |calls: &&Calls| {
            let path = calls.behind.opens();
            path.is_some_and(|path| buffer_of(&self.editor, path).is_some())
        };
        let roots: Vec<_> = (self.debugger.windows.iter().filter(opened))
            .map(|calls| calls.root.clone())
            .collect();
        for root in &roots {
            self.show_line_values(root);
        }
    }

    /// `debug-toggle-line-values`: the values behind lines, off or on, for as long as oso runs.
    pub(in crate::app::debug) fn turn_line_values(&mut self) {
        let off = !self.debugger.no_line_values;
        self.debugger.no_line_values = off;
        if off {
            for calls in &mut self.debugger.windows {
                calls.behind.show(None);
            }
            return self.editor.echo("Values behind lines are off");
        }
        let roots: Vec<_> = (self.debugger.windows.iter())
            .map(|calls| calls.root.clone())
            .collect();
        for root in &roots {
            self.show_line_values(root);
        }
        self.editor.echo("Values behind lines are on");
    }
}
