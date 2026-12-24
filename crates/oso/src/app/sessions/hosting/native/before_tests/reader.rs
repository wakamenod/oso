//! How the harness reads a line: the one place of it that knows the driver's reader and its
//! events, and so the only one ADR 0341's step 2 may change. What it gives, and what it says of a
//! request, stays the same.
//!
//! Must not depend on: a process or a thread; it reads a line as the stream's reader does.

use std::fmt::Write as _;

use serde_json::Value;

use super::super::permissions::Asking;
use crate::channel::protocol::permission::Call;
use crate::sessions::driver::Driver;
use crate::sessions::driver::claude::wire::transcript::{Said, said, written};
use crate::sessions::driver::claude::wire::{card, parse, request, tools};
pub(super) use crate::sessions::driver::event::Event;
pub(super) use crate::sessions::driver::event::MAX_TEXT;
use crate::sessions::driver::event::ask::{Acts, Request};
use crate::sessions::driver::event::call::{Kind, ToolInput};
use crate::sessions::native::past::Index;
use crate::sessions::native::rows::Rows;
use crate::sessions::stream::{Requested, asked};

/// The process the lines are read from.
const PID: u32 = 7;

/// What a line of the stream gives.
pub(super) enum Line {
    Events(Vec<Event>),
    Asked(Box<Requested>),
}

pub(super) fn read(line: &str) -> Line {
    match asked(Driver::Claude, line.as_bytes(), PID) {
        Some(requested) => Line::Asked(Box::new(requested)),
        None => Line::Events(vec![parse(line.as_bytes())]),
    }
}

/// What `asking`, which oso answers unasked, is.
pub(super) fn unasked(asking: &Asking) -> String {
    match asking {
        Asking::Request(Request::Asked(_)) => "a call to ask about".to_owned(),
        Asking::Request(Request::Unreadable { request_id, why }) => {
            format!("{request_id} unreadable: {why}")
        }
        Asking::Request(Request::Unsupported {
            request_id,
            subtype,
        }) => format!("{request_id} unsupported: {subtype}"),
        Asking::Unread => "no id".to_owned(),
        Asking::Cancel(id) => format!("cancel {}", id.as_deref().unwrap_or("of no id")),
    }
}

/// The request `asking` withdraws.
pub(super) fn cancelled(asking: &Asking) -> Option<&str> {
    match asking {
        Asking::Cancel(id) => id.as_deref(),
        _ => None,
    }
}

/// A call's request.
pub(super) struct Ask<'a> {
    pub(super) request_id: &'a str,
    pub(super) call: &'a Call,
    /// What the call works on, as the request says it.
    pub(super) sent: Option<&'a ToolInput>,
    /// Its input whole.
    pub(super) input: &'a Value,
    pub(super) person_only: bool,
    pub(super) unaskable: bool,
}

pub(super) fn ask(requested: &Requested) -> Ask<'_> {
    let asked = &requested.asked;
    Ask {
        request_id: &asked.request_id,
        call: &asked.call,
        sent: asked.acts.as_deref().map(|acts| &acts.input),
        input: &asked.input,
        person_only: asked.person_only,
        unaskable: asked.unaskable(),
    }
}

/// What `call`'s tool does, and what it acts on, as the driver reads them.
pub(super) fn acts(call: &Call) -> (Kind, Option<Acts>) {
    let tool = &call.tool_name;
    let acts = (call.input.as_ref()).map(|input| request::acts(tool, input));
    (tools::kind(tool), acts)
}

/// The files call `id` of `rows` sends the person, if it sends any.
pub(super) fn sent_files<'a>(rows: &'a Rows, id: &str) -> Option<&'a [String]> {
    let sent = rows.call(id)?.input.sent.as_deref()?;
    Some(&sent.files)
}

/// The plan `input` gives, and whether it was cut.
pub(super) fn plan(input: &Value) -> Option<(String, bool)> {
    card::plan(input).map(|plan| (plan.text, plan.cut))
}

/// The questions `requested` asks, as they were read.
pub(super) fn questions(requested: &Requested) -> String {
    let mut out = String::new();
    if let crate::sessions::native::asks::Made::Questions(asking) = &requested.made {
        for asked in asking.picks().asked() {
            let several = if asked.multi { ", several" } else { "" };
            let _ = writeln!(out, "  asks [{}] {}{several}", asked.header, asked.question);
        }
    }
    out
}

/// The earlier turns `transcript` holds, when each line was written, and whether the
/// conversation's first message is among them.
pub(super) fn past(transcript: &str) -> (Vec<Said>, Vec<Option<u64>>, bool) {
    let mut index = Index::default();
    let mut at = 0;
    for line in transcript.lines() {
        assert!(index.take(at, line.as_bytes()));
        at += line.len() as u64 + 1;
    }
    // As a checkout may end its lines otherwise.
    let whole: Vec<&str> = transcript.lines().collect();
    let whole = whole.join("\n");
    let chosen = index.chosen(&[]);
    let mut turns = Vec::new();
    let mut times = Vec::new();
    for shown in &chosen.lines {
        let start = usize::try_from(shown.at).expect("a small file");
        let line = &whole.as_bytes()[start..start + shown.len];
        if let Some(turn) = said(line, shown.shows).expect("a line that reads") {
            turns.push(turn);
            times.push(written(line));
        }
    }
    (turns, times, !chosen.cut)
}
