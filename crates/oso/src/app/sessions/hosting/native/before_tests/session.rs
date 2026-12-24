//! The session the harness reads lines into, and all it says of what each came to.
//!
//! Must not depend on: a process, a window or a clock; nor the types of the stream's events, which
//! are `reader`'s.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use serde_json::Value;

use super::super::composer::Composing;
use super::super::markdown::tests::native;
use super::super::permissions::says_the_same;
use super::super::{Native, compacting, draw, folding};
use super::reader::{self, Line};
use super::say;
use crate::channel::protocol::permission::Call;
use crate::sessions::native::asks::{Made, RequestId};
use crate::sessions::native::card::{Card, Question};
use crate::sessions::native::control::Control;
use crate::sessions::native::doing::{Doing, End, what_runs};
use crate::sessions::native::render::{render, sending_rows, tail};
use crate::sessions::native::request::float::{Says, float};
use crate::sessions::native::request::is_call;
use crate::sessions::native::rows::{RowChange, Rows};
use crate::sessions::native::side;
use crate::sessions::native::stand_in::{Held, Judged, Rules, listing};
use crate::sessions::native::status::Clock;
use crate::sessions::stream::Requested;

/// The session.
const KEY: u64 = 7;
/// The directory the recordings ran in.
const DIRECTORY: &str = "/work/probe";
/// When every line comes, for what is said by the clock.
pub(super) const CLOCK: Clock = Clock {
    now: 1_800_000_000,
    offset: 0,
};
/// The width the rows are drawn for, and a narrow one.
const WIDTH: usize = 80;
const NARROW: usize = 34;
/// How long after each other lines come, past every wait of what is said a while.
const APART: Duration = Duration::from_secs(60);

/// A session that reads lines, and what they came to.
pub(super) struct Before {
    editor: Editor,
    pub(super) native: Native,
    /// When it started, and when the last line came.
    start: Instant,
    pub(super) now: Instant,
    /// How many lines came.
    count: usize,
    out: String,
    /// What each part of the session's state said last, and each row as drawn last.
    said: BTreeMap<&'static str, String>,
    drawn: HashMap<usize, String>,
    /// The call each request asks about.
    asked: HashMap<String, String>,
}

impl Before {
    /// A session whose process has just started, its control layer with it.
    pub(super) fn new() -> Self {
        let mut editor = Editor::default();
        let buffer: BufferId = editor.add_native_session_buffer("*claude: a*");
        editor.show(buffer);
        let now = Instant::now();
        let mut native = native(buffer);
        native.rows = Rows::new(PathBuf::from(DIRECTORY));
        native.rows.starts_new();
        native.composing = Composing::starting(false);
        native.control = Some(Control::started(now));
        let mut before = Self {
            editor,
            native,
            start: now,
            now,
            count: 0,
            out: String::new(),
            said: BTreeMap::new(),
            drawn: HashMap::new(),
            asked: HashMap::new(),
        };
        before.note_state();
        before.out.clear();
        before
    }

    /// The person sent `text`.
    pub(super) fn sends(&mut self, text: &str) {
        let _ = writeln!(self.out, "== sent {text:?}");
        let native = &mut self.native;
        native.choice.sent(&native.commands, text);
        let change = if native.commands.runs(text) {
            Some(native.rows.sent_command(text))
        } else {
            native.rows.sent(text)
        };
        self.changed(change);
        self.note_state();
    }

    /// Reads each of `lines` up to the first that holds `until`, or all of them.
    pub(super) fn reads<'a>(&mut self, lines: &mut &'a [&'a str], until: Option<&str>) {
        while let Some((line, rest)) = lines.split_first() {
            if until.is_some_and(|until| line.contains(until)) {
                return;
            }
            *lines = rest;
            self.line(line);
        }
        assert!(until.is_none(), "no line holds {until:?}");
    }

    /// Reads `line`, and says what it came to.
    pub(super) fn line(&mut self, line: &str) {
        self.count += 1;
        self.now += APART;
        let _ = writeln!(self.out, "== {} {}", self.count, kind(line));
        match reader::read(line) {
            Line::Asked(requested) => self.request(&requested),
            Line::Events(events) => self.events(events),
        }
        self.note_state();
    }

    /// What the app does with a batch of one event, but for what needs the app.
    fn events(&mut self, events: Vec<reader::Event>) {
        let said = folding::said(Some(&self.native.rows), events);
        for (name, bytes) in &said.files {
            let _ = writeln!(self.out, "keeps {name}, {} bytes", bytes.len());
        }
        if let Some(background) = said.background {
            let _ = writeln!(self.out, "background work: {background}");
        }
        if said.created {
            self.out.push_str("a pull request may have been created\n");
        }
        for asking in &said.requests {
            let _ = writeln!(self.out, "answered unasked: {}", reader::unasked(asking));
            let call = reader::cancelled(asking).and_then(|id| self.asked.remove(id));
            if let Some(call) = call {
                let changes = self.native.rows.waits(&call, false);
                self.changed(changes);
            }
        }
        let at = (false, Some(CLOCK));
        let folded = folding::fold((KEY, &mut self.native), None, said.events, at, true);
        for target in &folded.targets {
            let _ = writeln!(self.out, "state: {target:?}");
        }
        for follow in &folded.follows {
            let _ = writeln!(self.out, "follows: {follow:?}");
        }
        if let Some(row) = &folded.stray {
            let _ = writeln!(self.out, "stray mode: {row}");
        }
        let flags = [
            (folded.todo, "to-do list"),
            (folded.noted, "status"),
            (folded.suggested, "suggestion"),
        ];
        let flags: Vec<&str> = (flags.iter())
            .filter_map(|(on, name)| on.then_some(*name))
            .collect();
        if !flags.is_empty() {
            let _ = writeln!(self.out, "draws again: {}", flags.join(", "));
        }
        self.changed(folded.changes);
        // As at the start, before any compaction: its line counts no second.
        compacting::after_events(&mut self.editor, &mut self.native, self.start);
        for id in &said.sent {
            if let Some(files) = reader::sent_files(&self.native.rows, id) {
                let _ = writeln!(self.out, "reads the files of {id}: {files:?}");
            }
        }
        for end in std::mem::take(&mut self.native.turn.ends) {
            let _ = writeln!(
                self.out,
                "turn's end: {:?}, took {:?}, cost {}, sent to {:?}",
                end.state,
                end.took,
                end.cost_usd
                    .map_or("?".to_owned(), |cost| format!("{cost:.6}")),
                end.sent_to
            );
        }
    }

    /// Draws `changes`, and says each with what is drawn of it.
    pub(super) fn changed(&mut self, changes: impl IntoIterator<Item = RowChange>) {
        let changes: Vec<RowChange> = changes.into_iter().collect();
        for &change in &changes {
            let at = change.row();
            let row = &self.native.rows.rows()[at];
            let (head, drawn) = match change {
                RowChange::Added(_) => (
                    format!("row {at} added"),
                    render(row, self.native.rows.directory(), WIDTH),
                ),
                RowChange::Changed(_) => (
                    format!("row {at} changed"),
                    render(row, self.native.rows.directory(), WIDTH),
                ),
                RowChange::Grew { at: from, .. } => (
                    format!("row {at} grew from line {}, byte {}", from.lines, from.from),
                    tail(row, from, WIDTH),
                ),
            };
            let drawn = say::rendered(&drawn);
            let _ = write!(self.out, "{head}");
            let same = self.drawn.get(&at) == Some(&drawn);
            match (same, drawn.is_empty()) {
                (true, _) => self.out.push_str(": the same\n"),
                (_, true) => self.out.push_str(": nothing\n"),
                _ => {
                    let _ = write!(self.out, "\n{drawn}");
                }
            }
            self.drawn.insert(at, drawn);
        }
        draw(&mut self.editor, &mut self.native, changes);
    }

    /// What a call's request asks, and who may answer it.
    fn request(&mut self, requested: &Requested) {
        let asked = reader::ask(requested);
        let tool = asked.call.tool_name.as_str();
        let _ = writeln!(
            self.out,
            "asks {} about {} of {tool}, person only: {}, unaskable: {}",
            asked.request_id, asked.call.tool_use_id, asked.person_only, asked.unaskable
        );
        let waits = (self.native.rows.waiting_call(&asked.call.tool_use_id))
            .filter(|call| call.name == tool)
            .map(|call| says_the_same(call, asked.sent));
        let _ = writeln!(self.out, "its call says the same: {waits:?}");
        let held = match (is_call(tool), asked.person_only) {
            (false, _) => Held::Card,
            (true, true) => Held::Marked,
            (true, false) => Held::Rules,
        };
        let listed = listed(asked.call, held);
        let _ = writeln!(self.out, "listed: {listed}");
        match &requested.made {
            Made::Nothing => {
                if let Some((plan, cut)) = reader::plan(asked.input) {
                    let shown = Question::new(Card::Plan { plan, cut }).shown(WIDTH, 40);
                    self.out.push_str("a card\n");
                    self.out.push_str(&say::faced(&shown.text, &shown.faces));
                } else {
                    self.out.push_str("no card\n");
                }
            }
            Made::Call(block) => {
                self.out.push_str("a block\n");
                let title = block.title((1, 1), WIDTH);
                self.out.push_str(&say::rendered(&title));
                self.out.push_str(&say::rendered(block.body()));
            }
            Made::Questions(asking) => {
                self.out.push_str("questions\n");
                self.out.push_str(&reader::questions(requested));
                let title = asking.request().block.title((1, 1), WIDTH);
                self.out.push_str(&say::rendered(&title));
                let float = float(asking.picks(), Says::default(), WIDTH);
                self.out.push_str(&say::rendered(&float.shown));
            }
            Made::Unasked(why) => {
                let _ = writeln!(self.out, "denied unasked: {}", why.words());
            }
        }
        if waits == Some(true) {
            let id = asked.call.tool_use_id.clone();
            let changes = self.native.rows.waits(&id, true);
            self.asked.insert(asked.request_id.to_owned(), id);
            self.changed(changes);
        }
    }

    /// Says what changed of the state kept beside the rows.
    pub(super) fn note_state(&mut self) {
        for (name, said) in self.state() {
            if self.said.get(name) != Some(&said) {
                let shown = if said.is_empty() { "nothing" } else { &said };
                if shown.contains('\n') {
                    let _ = write!(self.out, "{name}:\n{shown}");
                } else {
                    let _ = writeln!(self.out, "{name}: {shown}");
                }
                self.said.insert(name, said);
            }
        }
    }

    fn state(&mut self) -> Vec<(&'static str, String)> {
        let now = self.now;
        let native = &mut self.native;
        let compacting = native.status.compacting.state.under_way();
        native.status.word.settle(now, &native.rows, compacting);
        let mode = native.mode.in_force();
        let ([whole, beside], tone) =
            (native.status.line).notes("", (mode, native.choice.effort()), CLOCK);
        let ended = (native.rows.newest_end()).map(|ended| {
            let words = Doing::Ended(End::of(ended)).words("", None, WIDTH);
            let words = words
                .iter()
                .map(|(text, tone)| format!("{text:?} {tone:?}"));
            words.collect::<Vec<_>>().join(", ")
        });
        let commands: Vec<&str> = (native.commands.offered())
            .map(|command| command.name.as_str())
            .collect();
        let list = &native.todo.list;
        let todo = list.shows().then(|| {
            let (folded, opened) = (list.folded(WIDTH), list.opened(WIDTH));
            say::faced(&folded.text, &folded.faces) + &say::faced(&opened.text, &opened.faces)
        });
        let side = (native.side.waiting().is_some() || native.side.exchanges().len() > 0)
            .then(|| side::drawn::draw(&native.side, now, WIDTH).text);
        let sending = sending_rows(&native.rows);
        vec![
            ("busy", native.composing.busy.to_string()),
            ("commands", commands.join(" ")),
            ("compacting", compacting.to_string()),
            (
                "conversation",
                format!("{:?}, moved: {}", native.cli_id, native.moved),
            ),
            ("does", native.status.word.said().to_string()),
            ("ended", ended.unwrap_or_default()),
            (
                "mode",
                format!("{mode:?}, strayed: {:?}", native.mode.strayed()),
            ),
            ("model chosen", format!("{:?}", native.choice.model())),
            (
                "remote",
                format!("{:?}, {:?}", native.remote.phase(), native.remote.mark()),
            ),
            (
                "runs",
                what_runs(native.rows.under_way()).unwrap_or_default(),
            ),
            ("sending", say::rendered(&sending)),
            ("side questions", side.unwrap_or_default()),
            ("status", format!("{whole:?}, beside {beside:?}, {tone:?}")),
            (
                "suggestion",
                native.composing.suggestion.clone().unwrap_or_default(),
            ),
            ("to-do", todo.unwrap_or_default()),
            ("unseen", native.unseen.to_string()),
        ]
    }

    /// All that was said, then the transcript as its buffer holds it; what its rows say open, where
    /// that differs; and what of those a narrow window's width changes.
    pub(super) fn whole(mut self) -> String {
        let buffer = self.editor.buffer(self.native.buffer).expect("its buffer");
        self.out.push_str("== the buffer\n");
        self.out.push_str(&say::buffer(buffer));
        let rows = &mut self.native.rows;
        let folded = each(rows, WIDTH);
        rows.toggle_turns();
        for at in 0..rows.rows().len() {
            if rows.rows()[at].folded {
                rows.toggle(at, None);
            }
        }
        let open = each(rows, WIDTH);
        let narrow = each(rows, NARROW);
        for (heading, now, before) in [
            ("open", &open, &folded),
            ("open, in a narrow window", &narrow, &open),
        ] {
            let _ = writeln!(self.out, "== {heading}");
            for (at, (now, before)) in now.iter().zip(before).enumerate() {
                if now != before {
                    let _ = write!(self.out, "row {at}\n{now}");
                }
            }
        }
        self.out
    }
}

/// Every row of `rows` as drawn `width` cells wide.
fn each(rows: &Rows, width: usize) -> Vec<String> {
    (rows.rows().iter())
        .map(|row| say::rendered(&render(row, rows.directory(), width)))
        .collect()
}

/// What `line`'s JSON says it is, read apart from the driver.
fn kind(line: &str) -> String {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return "not JSON".to_owned();
    };
    let of = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let (kind, more) = (of(&value, "type"), of(&value, "subtype"));
    match (more.is_empty(), of(&value["event"], "type")) {
        (false, _) => format!("{kind} {more}"),
        (true, event) if !event.is_empty() => format!("{kind} {event}"),
        _ if kind.is_empty() => "of no type".to_owned(),
        _ => kind,
    }
}

/// How an orchestrator is listed `call`, whose paths, as the session's directory, are put below
/// this system's root for it: the rule takes no path for one inside with no drive on Windows.
fn listed(call: &Call, held: Held) -> String {
    let root = if cfg!(windows) { "C:/" } else { "/" };
    let (ours, here) = ("\"/", format!("\"{root}"));
    let input = (call.input.as_ref()).map(|input| {
        let input = input.to_string().replace(ours, &here);
        serde_json::from_str(&input).expect("JSON with other paths")
    });
    let call = Call {
        input,
        ..call.clone()
    };
    let directory = DIRECTORY.replacen('/', root, 1);
    let (kind, acts) = reader::acts(&call);
    let request = Judged {
        call: &call,
        kind,
        acts: acts.as_ref(),
        held,
    };
    let listed = listing(
        RequestId::default(),
        request,
        0,
        Path::new(&directory),
        &rules(),
    );
    listed.to_string().replace(&here, ours)
}

/// An orchestrator that may answer what the defaults never refuse, but for `NotebookEdit`, which the
/// listed `Edit` is not.
fn rules() -> Rules {
    let tools = [
        "Bash",
        "Read",
        "Edit",
        "MultiEdit",
        "Write",
        "WebFetch",
        "Glob",
        "Grep",
    ];
    Rules::new(&tools.map(str::to_owned), &[]).expect("the default patterns")
}
