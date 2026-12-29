//! A hosted session that waits for the person in a window so narrow that its dialogs wrap (ADR
//! 0121): from the terminal's rows to `*Spaces*`, with a fake `claude` that shows the screens the
//! flow writes and keeps the keys it gets.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the rules at every
//! width and the recap have their own tests.
//!
//! No `claude` runs. The screens are oso's own, recorded from Claude Code in a terminal 100 columns
//! wide, and this flow wraps their rows between words, as one recorded footer was. They stand in
//! for a recording in a narrow window, which there is none of: what Claude Code draws there, this
//! flow does not show.

use std::fs;

use serde_json::Value;

use super::attention::{DONE, WORKING, flow, print, sessions, start, state_of};
use super::{Flow, terminal};
use crate::harness::App;

/// The fake: it shows `screen` each time a flow writes it, cleared first, keeps each byte it is
/// typed in `keys`, and exits with the status the flow writes to `go`. `DIR` is the flow's
/// scratch directory. It reads its terminal raw, as the TUI does, so nothing is echoed.
/// It draws an empty prompt box (two rules of 20 `─` around `❯ `) at its start, as the TUI does,
/// so that its start is not taken for one held at a startup screen (ADR 0121, "A start that
/// shows no prompt, as amended").
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
stty raw -echo
printf 'fake ready\r\n'
printf '%s\r\n' '────────────────────' '❯ ' '────────────────────'
# A background command reads /dev/null unless told otherwise.
exec 3<&0
cat <&3 >> "$dir/keys" &
reader=$!
while [ ! -f "$dir/go" ]; do
  if [ -f "$dir/screen" ]; then
    printf '\033[2J\033[H'
    cat "$dir/screen"
    rm -f "$dir/screen"
  fi
  sleep 0.1
done
kill "$reader" 2>/dev/null
exit "$(cat "$dir/go")"
"#;

const QUESTION: &str = include_str!("../../../src/sessions/screens/question.txt");
const PERMISSION: &str = include_str!("../../../src/sessions/screens/permission-bash.txt");

/// The session's buffer.
const BUFFER: &str = "*claude: proj*";

/// The rows and columns of the session's terminal.
fn size(state: &Value) -> Option<(usize, usize)> {
    let size = &terminal(state, BUFFER)?["size"];
    let cells = |side: &str| usize::try_from(size[side].as_u64()?).ok();
    Some((cells("rows")?, cells("columns")?))
}

/// Whether the session's terminal has the width of its window, the only one that shows it. A split's
/// halves can differ by a column, and the terminal takes its window's width after a moment: until
/// then it has the width of the window that showed it before.
fn settled(state: &Value) -> bool {
    let id = terminal(state, BUFFER).map(|terminal| &terminal["id"]);
    let mut shown = (state["windows"].as_array().into_iter().flatten())
        .filter(|window| id == Some(&window["buffer"]));
    match (shown.next(), shown.next()) {
        (Some(window), None) => size(state)
            .is_some_and(|(_, columns)| window["columns"].as_u64() == Some(columns as u64)),
        _ => false,
    }
}

/// The screen from its first rule on, a dialog or the prompt box, in rows of at most `columns`:
/// rules cut, and other rows wrapped between words with their indent kept.
fn wrapped(screen: &str, columns: usize) -> Vec<String> {
    let mut out = Vec::new();
    for row in screen.lines().skip_while(|row| !row.starts_with('─')) {
        let body = row.trim_start();
        if row.chars().count() <= columns || body.starts_with(['─', '╌']) {
            out.push(row.chars().take(columns).collect());
            continue;
        }
        let indent = &row[..row.len() - body.len()];
        let mut line = indent.to_owned();
        for word in body.split_whitespace() {
            let begun = line.len() > indent.len();
            if begun && line.chars().count() + 1 + word.chars().count() > columns {
                out.push(std::mem::replace(&mut line, format!("{indent}{word}")));
                continue;
            }
            if begun {
                line.push(' ');
            }
            line.push_str(word);
        }
        out.push(line);
    }
    while out.last().is_some_and(|row| row.trim().is_empty()) {
        out.pop();
    }
    out
}

/// Has the fake show `screen` wrapped for the terminal of `size`, which must hold all of it and
/// must have no room for `whole` on one row.
fn show(flow: &Flow, (rows, columns): (usize, usize), screen: &str, whole: &str) {
    assert!(screen.contains(whole), "the recorded screen has {whole:?}");
    let shown = wrapped(screen, columns);
    assert!(
        !shown.iter().any(|row| row.contains(whole)),
        "{whole:?} fits in {columns} columns"
    );
    assert!(shown.len() <= rows, "{} rows in {rows}", shown.len());
    print(flow, &shown.join("\r\n"));
}

/// The person types `key`, which reaches the program, with the others typed so far in `all`.
fn answer(flow: &Flow, app: &mut App, key: &str, all: &str) {
    app.send_keys(key);
    app.wait_for("the program to get the answer", |_| {
        fs::read_to_string(flow.path("keys")).is_ok_and(|keys| keys == all)
    });
}

/// Whether `*Spaces*` has a row that says `said`.
fn listed(state: &Value, said: &str) -> bool {
    (sessions(state)["list"].as_str())
        .is_some_and(|list| list.lines().any(|row| row.trim() == said))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_whose_dialogs_wrap_needs_input_until_it_is_answered() {
    let flow = flow("sessions-narrow");
    let fake = FAKE.replace("DIR", &flow.scratch.path().display().to_string());
    fs::write(flow.path("fake-claude"), fake).unwrap();
    let mut app = start(&flow);
    app.wait_for("the list", |state| {
        (sessions(state)["list"].as_str()).is_some_and(|list| list.contains("proj"))
    });

    // Another buffer beside the session, whose window keeps the keys and half of the columns.
    let (_, wide) = size(&app.state()).unwrap();
    let notes = flow.project.join("notes.txt");
    fs::write(&notes, "notes\n").unwrap();
    app.send_keys("C-x 3 C-x o");
    app.open_file(&notes);
    app.wait_for("the other buffer", |state| {
        state["buffer"]["name"] == "notes.txt"
    });
    app.send_keys("C-x o");
    app.wait_for("the session again", |state| {
        state["buffer"]["name"] == BUFFER
    });
    let state = app.wait_for("a narrow terminal", |state| {
        settled(state) && size(state).is_some_and(|(_, columns)| columns <= wide / 2)
    });
    let size = size(&state).unwrap();

    // A question, in front of the person: it waits, and the list says its last row, as nothing
    // tells where a question of any words begins.
    let footer = "Enter to select · ↑/↓ to navigate · Esc to cancel";
    show(&flow, size, QUESTION, footer);
    app.wait_for("the question to need input", |state| {
        state_of(state, "proj").is_some_and(|s| s.starts_with("needs input (question)"))
    });
    app.wait_for("the list to say the question", |state| {
        listed(state, "question · prefer, red or blue?")
    });

    // Answered, the TUI goes on. Its status line is left out, so that its footer alone, which
    // wraps too, tells that it works.
    answer(&flow, &mut app, "1", "1");
    show(&flow, size, WORKING, "· esc to interrupt");
    app.wait_for("working", |state| {
        state_of(state, "proj").as_deref() == Some("working")
    });

    // A permission, whose question the list says whole.
    show(&flow, size, PERMISSION, "Do you want to proceed?");
    app.wait_for("the permission to need input", |state| {
        state_of(state, "proj").is_some_and(|s| s.starts_with("needs input (permission)"))
    });
    app.wait_for("the list to say its question", |state| {
        listed(state, "approval · Do you want to proceed?")
    });

    // Answered, the turn ends, and nothing waits.
    answer(&flow, &mut app, "1", "11");
    print(&flow, &wrapped(DONE, size.1).join("\r\n"));
    app.wait_for("the turn's end", |state| {
        state_of(state, "proj").is_some_and(|s| s == "done" || s == "idle")
    });

    flow.exit_with(0);
    app.wait_for("the session's end", |state| {
        state_of(state, "proj").as_deref() == Some("stopped")
    });
    super::quit(&mut app);
}
