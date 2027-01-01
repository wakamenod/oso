//! The values that a key asks for in a program that stands (ADR 0371): a look at the name under the cursor, and
//! an expression that is worked out.
//!
//! Must not depend on: the messages an adapter sends, but as its client reads them.
//!
//! - **No expression is worked out but by a key**, at the stop and in the call that the window shows. A look
//!   is made again by itself, as it runs nothing of the program.
//! - An expression can change what the program holds, so all that the window shows is asked for anew after it.
//! - A value is said in the echo area only while no window has its row, and is withheld there from agents.
//!   Neither it nor the text is logged.

use std::path::Path;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::sum_tree::Bias;
use oso_dap::ask::{Expression, How};
use oso_dap::session::{Answer, Order, State, Told};

use super::variables::{GONE, failed};
use super::{Calls, showing};
use crate::app::App;
use crate::app::debug::at_point::{NO_NAME, name_at};
use crate::app::debug::look::Language;
use crate::app::debug::sessions::Live;
use crate::app::debug::stack::Row;
use crate::app::debug::values::{Of, Place};

/// How far around the cursor a line is read for a name.
const NEAR: usize = oso_dap::limits::EXPRESSION_BYTES_MAX;
/// Said of a text that is no expression.
const NO_TEXT: &str = "An expression is one line of at most 1024 bytes";
/// Said in the window where no value was asked for by a key.
const NOT_ASKED: &str = "Not on a value that C-c b e or C-c b x asked for";
/// Said of a look at the row of an expression.
const WORKED_OUT: &str = "This is an expression: g works it out again";
/// Said of a name in a buffer that may hold secrets.
const SECRET: &str = "What may be secret is not given to a debugger";

impl Calls {
    /// The call looked at, once it is known.
    pub(super) fn place(&self) -> Option<Place> {
        let stack = &self.stack;
        let call = stack.calls.get(stack.chosen)?;
        let of = Of {
            name: call.name.clone(),
            thread: stack.thread,
            depth: (!stack.more).then(|| stack.calls.len() - stack.chosen),
        };
        let file = call.place.as_ref().map(|(path, _)| path);
        Some(Place {
            of,
            frame: call.frame,
            rust: file.is_some_and(|path| path.extension().is_some_and(|end| end == "rs")),
        })
    }

    /// The value on the row `row` that a key asked for.
    fn asked_on(&self, row: usize) -> Option<usize> {
        match self.rows.get(row)? {
            Row::Asked(at, _) | Row::MoreAsked(at, _) => Some(*at),
            _ => None,
        }
    }

    /// The name of the value on the row `row`, with the way to it from its call. If the adapter
    /// names the parts of its `language` itself it is that name: in Go what an interface holds is `shape.(data)`, and what
    /// a pointer leads to has no name of its own; in Python an index is `prices['tea']`.
    fn name_on(&self, row: usize, language: Language) -> Result<String, &'static str> {
        let Some(Row::Value(at)) = self.rows.get(row) else {
            return Err(NO_NAME);
        };
        if matches!(language, Language::Go | Language::Python) {
            return self.values.path(*at).map(str::to_owned).ok_or(NO_NAME);
        }
        // The first is its scope.
        let way = self.values.way(*at).and_then(|way| way.get(1..));
        let way = way.filter(|way| !way.is_empty()).ok_or(NO_NAME)?;
        let mut text = String::new();
        for (name, ..) in way {
            if !text.is_empty() && !name.starts_with('[') {
                text.push('.');
            }
            text += name;
        }
        Ok(text)
    }
}

impl App {
    /// `debug-look`: the value of what is selected, or of the name under the cursor.
    pub(in crate::app::debug) fn look_at_name(&mut self, buffer: BufferId) {
        let root = self.debug_root(buffer);
        if let Some(row) = self.row_in_calls(buffer)
            && let Some(calls) = self.calls_of(&root)
            && let Some(at) = calls.asked_on(row)
        {
            // This key runs nothing of the program, so it asks for no expression again.
            return match calls.wanted.how(at) {
                Some(How::Look) => self.ask_again(buffer, row),
                _ => self.editor.echo(WORKED_OUT),
            };
        }
        match self.name_here(buffer) {
            Ok(text) => self.want(&root, &text, How::Look),
            Err(why) => self.editor.echo(why),
        }
    }

    /// `debug-work-out`: the value of `text`, which can run code of the program.
    pub(in crate::app::debug) fn work_out(&mut self, buffer: BufferId, text: &str) {
        let root = self.debug_root(buffer);
        self.want(&root, text, How::WorkOut);
    }

    /// The row of the cursor, if `buffer` is a window of calls and is selected.
    fn row_in_calls(&self, buffer: BufferId) -> Option<usize> {
        let ours = (self.debugger.windows.iter()).any(|calls| calls.buffer == buffer);
        let window = self.editor.window();
        if !ours || window.buffer() != buffer {
            return None;
        }
        let text = self.editor.buffer(buffer)?.text();
        Some(text.offset_to_point(window.selections.primary().cursor).row)
    }

    /// What a look is for: what is selected on one line, or the name under the cursor.
    fn name_here(&self, buffer: BufferId) -> Result<String, &'static str> {
        if let Some(row) = self.row_in_calls(buffer) {
            let calls = (self.debugger.windows.iter()).find(|calls| calls.buffer == buffer);
            let calls = calls.ok_or(NO_NAME)?;
            let live = (self.debugger.live.iter()).find(|live| live.root() == calls.root);
            return calls.name_on(row, live.map_or(Language::Other, Live::language));
        }
        let window = self.editor.window();
        if window.buffer() != buffer {
            // The person went elsewhere since the key.
            return Err(NO_NAME);
        }
        let shown = self.editor.buffer(buffer).ok_or(NO_NAME)?;
        if shown.is_secret() {
            return Err(SECRET);
        }
        let selection = window.selections.primary();
        let text = shown.text();
        let range = selection.range();
        if window.selections.mark_active().is_active() && !range.is_empty() {
            if range.len() > oso_dap::limits::EXPRESSION_BYTES_MAX {
                return Err(NO_TEXT);
            }
            return Ok(text.slice(range).to_string());
        }
        let row = text.offset_to_point(selection.cursor).row;
        let start = text.line_start(row);
        // Of a line without an end, only what is near the cursor is read.
        let near = selection.cursor.saturating_sub(NEAR)..selection.cursor + NEAR;
        let from = start.max(text.clip_offset(near.start, Bias::Left));
        let until = (text.line_end(row)).min(text.clip_offset(near.end, Bias::Left));
        let line = text.slice(from..until).to_string();
        name_at(&line, selection.cursor - from).map(str::to_owned)
    }

    /// The call looked at in the program of `root`, if it stands and its window shows that call.
    fn stands_at(&self, root: &Path) -> Result<Place, &'static str> {
        const ASKS: &str = "The debugger is still asked where the program stands";
        let live = (self.debugger.live.iter()).find(|live| live.root() == root);
        let live = live.ok_or("No program is debugged here")?;
        let State::Standing(stand) = live.state() else {
            return Err("The program does not stand: C-c b z stops it");
        };
        let (known, left) = live.known_and_left();
        if left == Some(stand.number) {
            return Err(GONE);
        }
        let calls = (self.debugger.windows.iter()).find(|calls| calls.root == root);
        let calls = calls.filter(|_| known == Some(stand.number));
        calls.ok_or(ASKS)?.place().ok_or(ASKS)
    }

    /// Asks for the value of `text`, and has the window show its row.
    fn want(&mut self, root: &Path, text: &str, how: How) {
        let asked = self.stands_at(root).and_then(|place| {
            let text = Expression::new(text).ok_or(NO_TEXT)?;
            let calls = self.calls_of(root).ok_or(GONE)?;
            calls.wanted.want(text, how, &place)
        });
        match asked {
            Ok((at, order)) => self.asked_for(root, at, order, how),
            Err(why) => self.editor.echo(why),
        }
    }

    /// The item `at` is asked for with `order`.
    fn asked_for(&mut self, root: &Path, at: usize, order: Order, how: How) {
        let now = Instant::now();
        if let Some(calls) = self.calls_of(root) {
            calls.unseen = calls.wanted.id(at);
            match how {
                How::Look => calls.asked = calls.asked.or(Some(now)),
                How::WorkOut => calls.working = Some(now),
            }
        }
        self.ask_for(root, [order]);
        self.change_window(root, |_| {});
        let Some(calls) = self.calls_of(root) else {
            return;
        };
        let is = |row: &Row| matches!(row, Row::Asked(of, node) if *of == at && *node < 2);
        let (buffer, row) = (calls.buffer, calls.rows.iter().position(is));
        if let Some(row) = row {
            for window in showing(&self.editor, buffer) {
                self.editor.put_on_debug_row(window, row);
            }
        }
    }

    /// `debug-ask-again` on the row `row` of the window's buffer.
    pub(in crate::app::debug) fn ask_again(&mut self, buffer: BufferId, row: usize) {
        let root = self.debug_root(buffer);
        let asked = self.stands_at(&root).and_then(|place| {
            let calls = self.calls_of(&root).ok_or(GONE)?;
            let at = calls.asked_on(row).ok_or(NOT_ASKED)?;
            Ok((at, calls.wanted.again(at, &place)?))
        });
        match asked {
            Ok((at, Some(order))) => {
                let how = match &order {
                    Order::Evaluate { how, .. } => *how,
                    _ => How::Look,
                };
                self.asked_for(&root, at, order, how);
            }
            Ok((_, None)) => {}
            Err(why) => self.editor.echo(why),
        }
    }

    /// `debug-forget-value` on the row `row` of the window's buffer.
    pub(in crate::app::debug) fn forget_value(&mut self, buffer: BufferId, row: usize) {
        let root = self.debug_root(buffer);
        let gone = self.calls_of(&root).ok_or(GONE).and_then(|calls| {
            let at = calls.asked_on(row).ok_or(NOT_ASKED)?;
            calls.wanted.remove(at)
        });
        match gone {
            Ok(()) => self.change_window(&root, |_| {}),
            Err(why) => self.editor.echo(why),
        }
    }

    /// The debugger told what a value that a key asked for is. What to ask for next.
    pub(super) fn valued(&mut self, root: &Path, told: Told) -> Vec<Order> {
        let Order::Evaluate { frame, text, how } = told.order else {
            return Vec::new();
        };
        let value = match told.answer {
            Answer::Value(value) => Ok(value),
            Answer::Failed(why) => Err(why),
            other => Err(failed(other)),
        };
        let Some(calls) = self.calls_of(root) else {
            return Vec::new();
        };
        let heard = calls.wanted.valued((frame, &text, how), value);
        let Some(at) = heard.done else {
            return heard.orders;
        };
        let (buffer, said) = (calls.buffer, calls.wanted.said(at));
        let id = calls.wanted.id(at);
        let by_key = calls.unseen.take_if(|of| Some(*of) == id).is_some();
        if how == How::WorkOut {
            calls.working = None;
        }
        if by_key
            && showing(&self.editor, buffer).is_empty()
            && let Some(said) = said
        {
            self.editor.echo_withheld_text(said);
        }
        if how == How::WorkOut {
            self.look_at_values(root);
        }
        heard.orders
    }
}
