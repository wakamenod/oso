//! Attention to hosted agent sessions (ADR 0121, step 3), with a fake `claude` that prints the
//! recorded screen a flow writes, as the TUI would: the side list, the states the rules find,
//! the modeline's marks, the notices, the blink of a waiting row, a stop that asks first, and
//! another program's session read from the registry.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the rules, the
//! tracker, the list's layout and the attention's timing have their own tests.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
use serde_json::{Value, json};

use super::{Flow, terminal};
use crate::harness::App;

/// The frames of a working mark that spins (ADR 0131).
const SPINNER: &str = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏";

/// The fake: it prints `screen` each time a flow writes it, cleared first, and exits with
/// the status the flow writes to `go`. `DIR` is the flow's scratch directory.
/// It draws an empty prompt box (two rules of 20 `─` around `❯ `) at its start, as the TUI does,
/// so that its start is not taken for one held at a startup screen (ADR 0121, "A start that
/// shows no prompt, as amended").
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
printf 'fake ready\n'
printf '%s\n' '────────────────────' '❯ ' '────────────────────'
while [ ! -f "$dir/go" ]; do
  if [ -f "$dir/screen" ]; then
    printf '\033[2J\033[H'
    cat "$dir/screen"
    rm -f "$dir/screen"
  fi
  sleep 0.1
done
exit "$(cat "$dir/go")"
"#;

const QUESTION: &str = include_str!("../../../src/sessions/screens/question.txt");
const PERMISSION: &str = include_str!("../../../src/sessions/screens/permission-bash.txt");
pub(super) const WORKING: &str = include_str!("../../../src/sessions/screens/working.txt");
pub(super) const DONE: &str = include_str!("../../../src/sessions/screens/done.txt");

/// A flow with this file's fake in place of step 1's.
pub(super) fn flow(test: &str) -> Flow {
    let flow = Flow::new(test);
    let fake = FAKE.replace("DIR", &flow.scratch.path().display().to_string());
    fs::write(flow.path("fake-claude"), fake).unwrap();
    flow
}

/// Has the fake print `screen`.
pub(super) fn print(flow: &Flow, screen: &str) {
    let staged = flow.path("screen.new");
    fs::write(&staged, screen).unwrap();
    fs::rename(staged, flow.path("screen")).unwrap();
}

/// The `sessions` part of the dev state.
pub(super) fn sessions(state: &Value) -> &Value {
    &state["sessions"]
}

/// The state of the session called `name`, as the list says it.
pub(super) fn state_of(state: &Value, name: &str) -> Option<String> {
    sessions(state)["sessions"]
        .as_array()?
        .iter()
        .find(|session| session["name"] == name)?["state"]
        .as_str()
        .map(str::to_owned)
}

fn modeline(state: &Value) -> String {
    state["modeline"].as_str().unwrap_or_default().to_owned()
}

/// Starts a session and waits for its fake.
pub(super) fn start(flow: &Flow) -> App {
    let mut app = flow.start();
    app.run_command("claude", None).unwrap();
    app.wait_for("the fake", |state| {
        terminal(state, "*claude: proj*").is_some_and(|terminal| {
            terminal["rows"]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|row| row == "fake ready"))
        })
    });
    app
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_side_list_marks_and_notices_follow_a_sessions_state() {
    let flow = flow("sessions-attention");
    let mut app = start(&flow);

    // The list shows on its own beside the session, which keeps the selected window.
    let state = app.wait_for("the side list", |state| {
        sessions(state)["list"]
            .as_str()
            .is_some_and(|list| list.contains("proj"))
    });
    assert_eq!(state["buffer"]["name"], "*claude: proj*");
    let side = sessions(&state)["side"].as_u64().unwrap();
    let window = state["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|window| window["id"] == side)
        .unwrap();
    assert_eq!(window["selected"], false);
    // 44 columns, as no `[sessions] pane_width` says otherwise (ADR 0131).
    assert_eq!(window["columns"], 44, "{window}");

    // A dialog, with the session shown: needs input, with the dialog's question as its recap.
    print(&flow, PERMISSION);
    // The list says it under the row, after what it waits for, as the person has something to
    // do. Its text is made again a little after the state changes, so the flow waits for both.
    app.wait_for("needs input, and the list says for what", |state| {
        let session = &sessions(state)["sessions"][0];
        let recap = session["recap"].as_str().unwrap_or_default();
        let start: String = recap.chars().take(8).collect();
        let list = sessions(state)["list"].as_str().unwrap_or_default();
        state_of(state, "proj").is_some_and(|s| s.starts_with("needs input (permission)"))
            && !start.is_empty()
            && list.lines().any(|row| {
                row.trim_start()
                    .strip_prefix("approval · ")
                    .is_some_and(|said| said.starts_with(&start))
            })
    });

    // Away from it, it blinks; its turn ends: done, a notice, and the mark.
    let notes = flow.project.join("notes.txt");
    fs::write(&notes, "notes\n").unwrap();
    blinks(&mut app, &notes);
    print(&flow, WORKING);
    app.wait_for("working", |state| {
        state_of(state, "proj").as_deref() == Some("working")
    });
    // Answered, it stands still.
    app.wait_for("still, and no sign", at_rest);
    spins(&mut app);
    let asked = |state: &Value| sessions(state)["asked"].as_u64().unwrap_or(0);
    let before = asked(&app.state());
    print(&flow, DONE);
    app.wait_for("done and told, with the mark", |state| {
        state_of(state, "proj").as_deref() == Some("done")
            && asked(state) > before
            && modeline(state).contains("● 1")
    });

    // `C-c a d` shows it; 2 s in front of the person and it is seen.
    app.send_keys("C-c a d");
    let state = app.wait_for("shown", |state| state["buffer"]["name"] == "*claude: proj*");
    assert!(state["windows"].as_array().unwrap().len() >= 2);
    // A display with no window manager, as Xvfb on CI, may say the window lost the keyboard
    // and never give it back: the window takes it, as a click on it would.
    app.call("focus", Some(json!({ "focused": true })));
    app.wait_for("seen", |state| {
        state_of(state, "proj").as_deref() == Some("idle")
    });

    // `C-c a o` selects the list; `C-c a s` hides it, and it stays hidden (ADR 0140, as
    // amended on 2026-12-21).
    app.send_keys("C-c a o");
    app.wait_for("the list selected", |state| {
        state["buffer"]["name"] == "*Spaces*"
    });
    // `?` says what the marks mean.
    app.send_keys("?");
    app.wait_for("the legend", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("⚠ needs input"))
    });
    app.send_keys("C-c a s");
    let hidden = app.wait_for("the list hidden", |state| sessions(state)["side"].is_null());
    print(&flow, WORKING);
    app.wait_for("working again", |state| {
        state_of(state, "proj").as_deref() == Some("working")
    });
    assert!(sessions(&app.state())["side"].is_null());
    // `C-c a s` shows it again, and the window the person is in keeps the keys.
    app.send_keys("C-c a s");
    app.wait_for("the list shown, not selected", |state| {
        !sessions(state)["side"].is_null() && state["buffer"]["name"] == hidden["buffer"]["name"]
    });

    stop_asks_first(&mut app);
    super::quit(&mut app);
}

/// The sound for what waits (ADR 0358), which a dev build counts and does not play: none unless the
/// settings choose one, one for a session that waits also in front of the person, and `C-c a Q`
/// says that it holds it, and that it does no more.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_sound_is_due_for_a_session_that_waits() {
    let flow = flow("sessions-sound");
    let mut app = start(&flow);
    let sounds = |state: &Value| sessions(state)["sounds"].as_u64().unwrap();
    let waits = |state: &Value| {
        state_of(state, "proj").is_some_and(|s| s.starts_with("needs input (permission)"))
    };
    print(&flow, PERMISSION);
    app.wait_for("needs input", waits);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(sounds(&app.state()), 0, "shipped off");

    // Chosen while it waits, it is due as for a wait that begins, in front of the person too.
    let config = flow.path("config.toml");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("\n[sessions.notify]\nsound = \"all\"\n");
    fs::write(&config, text).unwrap();
    app.wait_for("one sound", |state| sounds(state) == 1);

    // Its way out, and back; the clock's own tests say what it holds.
    let says = |app: &mut App, said: &str| {
        app.send_keys("C-c a Q");
        app.wait_for(said, |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.starts_with(said))
        });
    };
    says(&mut app, "No sound for 60 min");
    says(&mut app, "Sounds for what waits are on again");
    // Quitting asks nothing once the session has ended.
    flow.exit_with(0);
    app.wait_for("the session's end", |state| {
        state_of(state, "proj").as_deref() == Some("stopped")
    });
    super::quit(&mut app);
}

/// A question answered and a second one asked: the second sounds by itself, and not only at the next
/// `repeat`, which here is longer than the flow waits (ADR 0358, "A new wait sounds soon, as amended").
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_second_question_sounds_without_waiting_for_the_repeat() {
    let flow = flow("sessions-sound-again");
    let config = flow.path("config.toml");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("\n[sessions.notify]\nsound = \"all\"\nrepeat = 600\n");
    fs::write(&config, text).unwrap();
    let mut app = start(&flow);
    let sounds = |state: &Value| sessions(state)["sounds"].as_u64().unwrap();
    for count in 1..=2 {
        print(&flow, QUESTION);
        app.wait_for("the question", |state| {
            state_of(state, "proj").is_some_and(|s| s.starts_with("needs input (question)"))
        });
        app.wait_for("its sound", |state| sounds(state) == count);
        print(&flow, WORKING);
        app.wait_for("working again", |state| {
            state_of(state, "proj").as_deref() == Some("working")
        });
    }
    flow.exit_with(0);
    app.wait_for("the session's end", |state| {
        state_of(state, "proj").as_deref() == Some("stopped")
    });
    assert_eq!(sounds(&app.state()), 2, "none for what is answered");
    super::quit(&mut app);
}

/// The lines the list draws inverse on the blink's lit beat.
fn lit(state: &Value) -> usize {
    sessions(state)["lit"].as_array().map_or(0, Vec::len)
}

/// The waiting session does not blink in front of the person; away from it, its mark does, lit
/// then not, a beat every 625 ms (ADR 0140, as amended).
fn blinks(app: &mut App, notes: &Path) {
    // A display with no window manager may say the window lost the keyboard: it takes it.
    app.call("focus", Some(json!({ "focused": true })));
    app.wait_for("focused", |state| sessions(state)["focused"] == true);
    let until = Instant::now() + Duration::from_millis(1_500);
    while Instant::now() < until {
        let state = app.state();
        assert_eq!(lit(&state), 0, "{}", sessions(&state)["list"]);
        // Its own window's header leaves it out.
        assert!(!modeline(&state).contains('⚠'), "{}", modeline(&state));
        std::thread::sleep(Duration::from_millis(100));
    }
    app.open_file(notes);
    // It waits on, and they turned from it: the line says so, with the key that goes back.
    app.wait_for("word that it still waits", |state| {
        state["echo"] == "proj needs input · C-c C-j"
    });
    // Another window's header names it, with the key.
    app.wait_for("the sign of what waits", |state| {
        modeline(state).starts_with("⚠ proj approval · C-c C-j")
    });
    app.wait_for("lit", |state| lit(state) > 0);
    app.wait_for("not lit", |state| lit(state) == 0);
    app.wait_for("lit again", |state| lit(state) > 0);
}

/// Nothing waits: no row is lit, and no header says who waits.
fn at_rest(state: &Value) -> bool {
    lit(state) == 0 && !modeline(state).contains('⚠')
}

/// The working session's mark spins in the list, a frame every 125 ms (ADR 0131).
fn spins(app: &mut App) {
    let mark = |state: &Value| {
        let list = sessions(state)["list"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        list.lines()
            .filter_map(|row| row.trim_start().chars().next())
            .find(|c| SPINNER.contains(*c))
    };
    let first = app.wait_for("a spinning mark", |state| mark(state).is_some());
    let first = mark(&first);
    app.wait_for("the mark turned", |state| {
        mark(state).is_some_and(|now| Some(now) != first)
    });
}

/// `k` on a working session asks; `y` hangs it up, and it is stopped.
fn stop_asks_first(app: &mut App) {
    app.send_keys("C-c a o");
    app.wait_for("the list selected", |state| {
        state["buffer"]["name"] == "*Spaces*"
    });
    // Point to the session's row, which is its worktree's too (ADR 0140).
    let working = |state: &Value| {
        let rows: Vec<&str> = sessions(state)["list"].as_str()?.lines().collect();
        rows.iter()
            .rposition(|row| (row.trim_start().chars().next()).is_some_and(|c| SPINNER.contains(c)))
    };
    let state = app.wait_for("the session's row", |state| working(state).is_some());
    crate::sessions_tree::point_at(app, working(&state).unwrap());
    app.send_keys("k");
    let state = app.wait_for("the question", |state| super::asks(state).is_some());
    let question = super::asks(&state).unwrap();
    assert!(question.contains("hang it up"), "{question}");
    app.send_keys("y");
    app.wait_for("stopped", |state| {
        state_of(state, "proj").is_some_and(|s| s == "stopped" || s == "failed")
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn another_programs_session_in_the_registry_is_listed() {
    let flow = flow("sessions-external");
    // A process outside oso that the registry names, started just now.
    let mut outside = spawn(&Spawn {
        executable: &Executable::absolute("/bin/sleep").unwrap(),
        args: &["60".into()],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let registry = flow.home.join(".claude").join("sessions");
    fs::create_dir_all(&registry).unwrap();
    // Below the project, which holds it, and not in it, where `claude` would ask first.
    let below = flow.project.join("below");
    fs::create_dir(&below).unwrap();
    fs::write(
        registry.join(format!("{}.json", outside.id())),
        format!(
            r#"{{"pid":{},"cwd":"{}","startedAt":{now},"name":"elsewhere","kind":"interactive","status":"busy","statusUpdatedAt":{}}}"#,
            outside.id(),
            below.display(),
            now - 5 * 60 * 1000
        ),
    )
    .unwrap();
    let mut app = start(&flow);
    // One line, aged from the registry's change of status, not from oso's first look.
    app.wait_for("the external row", |state| {
        let list = sessions(state)["list"].as_str().unwrap_or_default();
        state_of(state, "elsewhere").as_deref() == Some("working")
            && list.lines().any(|row| {
                row.trim_start().starts_with("▶  elsewhere  outside")
                    && (row.ends_with(" 5m") || row.ends_with(" 6m"))
            })
    });
    let _ = outside.kill();
    let _ = outside.wait();
    app.wait_for("the external row gone", |state| {
        state_of(state, "elsewhere").is_none()
    });
    flow.exit_with(0);
    app.wait_for("the session's end", |state| {
        state_of(state, "proj").as_deref() == Some("stopped")
    });
    super::quit(&mut app);
}
