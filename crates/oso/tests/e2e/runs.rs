//! Runs of a project's builds and tests in the running app (ADR 0361): `C-x p c` runs a command
//! at the project's root, `` C-x ` `` goes to its errors' lines, and another command asks before
//! it stops one that goes on, as `oso-restart` does.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The rules that read
//! places, the thread and the files' look have their own tests.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::agent::let_in;
use super::harness::{App, Scratch};
use super::typing;

/// What a compiler wrote of the project: a warning, an error whose file is not there, and two
/// errors, as rustc and a C compiler name them.
const OUTPUT: &[u8] = b"warning: unused\n  --> src/a.rs:1:1\n\
error: lost\n  --> /no/such/gone.rs:1:1\n\
error[E0308]: mismatched types\n  --> src/a.rs:3:5\n\
src/b.c:2:3: error: expected ';'\n";

pub(super) fn project(scratch: &Scratch) -> std::path::PathBuf {
    let file = scratch.write("shop/src/a.rs", b"one\ntwo\n    three\nfour\n");
    scratch.write("shop/src/b.c", b"int a;\nint b\n");
    scratch.write("shop/out.txt", OUTPUT);
    std::fs::create_dir(scratch.path().join("shop/.git")).unwrap();
    file
}

fn asks(state: &Value) -> bool {
    (state["prompts"].as_array()).is_some_and(|all| !all.is_empty())
}

/// Runs `keys` by `C-x p c`, once the prompt is open.
pub(super) fn compile(app: &mut App, keys: &str) {
    app.send_keys("C-x p c");
    app.wait_for("the prompt", asks);
    app.send_keys(keys);
    app.send_keys("RET");
}

fn at(app: &mut App, name: &str, row: u64, column: u64) {
    app.wait_for("the error's place", |state| {
        state["buffer"]["name"] == name
            && state["cursor"]["row"] == row
            && state["cursor"]["column"] == column
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_command_runs_at_the_root_and_its_errors_are_gone_to() {
    let scratch = Scratch::new("runs-errors");
    let file = project(&scratch);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    compile(
        &mut app,
        &format!("{} SPC {}", typing("cat"), typing("out.txt")),
    );
    app.wait_for("the run's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    // Past the warning, and past the error whose file is not there. Asked again until the
    // output came: the first error is the same however often.
    let started = Instant::now();
    while app.call("get-state", None)["cursor"]["row"] != 2 {
        assert!(started.elapsed() < Duration::from_secs(10), "no error");
        app.send_keys("C-c c 1");
        std::thread::sleep(Duration::from_millis(100));
    }
    at(&mut app, "a.rs", 2, 4);
    app.send_keys("C-x `");
    at(&mut app, "b.c", 1, 2);
    app.send_keys("C-c c p");
    at(&mut app, "a.rs", 2, 4);
    app.send_keys("C-c c 1");
    at(&mut app, "a.rs", 2, 4);
}

/// What Python wrote of a call that failed in a library, and a C compiler of a file that two
/// directories have.
const CALLS: &[u8] = b"Traceback (most recent call last):\n\
\x20 File \"src/a.rs\", line 1, in <module>\n\
\x20 File \"src/b.c\", line 2, in price\n\
\x20 File \"/no/such/lib.py\", line 9, in get\nKeyError: 'p'\n\
same.c:2:3: error: expected ';'\n";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_traceback_is_gone_to_once_and_a_name_that_two_files_have_is_asked_about() {
    let scratch = Scratch::new("runs-calls");
    let file = project(&scratch);
    scratch.write("shop/out.txt", CALLS);
    scratch.write("shop/one/same.c", b"first\nint a\n");
    scratch.write("shop/two/same.c", b"second\nint b\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    compile(
        &mut app,
        &format!("{} SPC {}", typing("cat"), typing("out.txt")),
    );
    app.wait_for("the run's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    let started = Instant::now();
    while app.call("get-state", None)["buffer"]["name"] != "b.c" {
        assert!(started.elapsed() < Duration::from_secs(10), "no error");
        app.send_keys("C-c c 1");
        std::thread::sleep(Duration::from_millis(100));
    }
    at(&mut app, "b.c", 1, 0);
    app.send_keys("C-x `");
    app.wait_for("the files of that name", asks);
    app.send_keys(&format!("{} RET", typing("two")));
    at(&mut app, "same.c", 1, 2);
    let second = |state: &Value| state["text"]["rows"].to_string().contains("second");
    app.wait_for("the one picked", second);
    // The next time it opens at once.
    app.send_keys("C-c c p");
    at(&mut app, "b.c", 1, 0);
    app.send_keys("C-x `");
    at(&mut app, "same.c", 1, 2);
    app.wait_for("the same one", |state| second(state) && !asks(state));
    // `C-u RET` in the run's buffer asks again. Left, it changes nothing; the new one is kept.
    let run_window = |state: &Value| state["buffer"]["name"] == "*run: shop*";
    let ask_again = |app: &mut App| {
        app.send_keys("C-x o");
        app.wait_for("the run's buffer", run_window);
        app.send_keys("C-u RET");
        app.wait_for("the files again", asks);
    };
    ask_again(&mut app);
    app.send_keys("C-g");
    app.wait_for("the run's buffer again", run_window);
    app.send_keys("RET");
    at(&mut app, "same.c", 1, 2);
    app.wait_for("still the second", |state| second(state) && !asks(state));
    ask_again(&mut app);
    app.send_keys(&format!("{} RET", typing("one")));
    let first = |state: &Value| state["text"]["rows"].to_string().contains("first");
    app.wait_for("the other one", |state| first(state) && !asks(state));
    app.send_keys("C-c c p");
    at(&mut app, "b.c", 1, 0);
    app.send_keys("C-x `");
    at(&mut app, "same.c<one>", 1, 2);
    app.wait_for("the new one", |state| first(state) && !asks(state));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn m_g_n_goes_by_the_errors_of_a_run_that_failed_until_one_passes() {
    let scratch = Scratch::new("runs-leads");
    let file = project(&scratch);
    scratch.write("shop/Makefile", b"all:\n\t@cat out.txt; test -f good\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let echo = |app: &mut App, what: &str, said: &'static str| {
        app.wait_for(what, |state| state["echo"].to_string().contains(said));
    };
    app.send_keys("M-g n");
    echo(&mut app, "no run and no server", "No diagnostics");
    compile(&mut app, &typing("make"));
    // Asked again until the run has ended: until then the keys go by the diagnostics.
    let started = Instant::now();
    while app.call("get-state", None)["cursor"]["row"] != 2 {
        assert!(started.elapsed() < Duration::from_secs(10), "no error");
        app.send_keys("M-g n");
        std::thread::sleep(Duration::from_millis(100));
    }
    at(&mut app, "a.rs", 2, 4);
    app.send_keys("C-x `");
    at(&mut app, "b.c", 1, 2);
    app.send_keys("M-g p");
    at(&mut app, "a.rs", 2, 4);
    scratch.write("shop/good", b"");
    app.send_keys("C-c c r");
    let started = Instant::now();
    loop {
        app.send_keys("M-g n");
        let state = app.call("get-state", None);
        if state["echo"].to_string().contains("No diagnostics") {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "still errors");
        std::thread::sleep(Duration::from_millis(100));
    }
    at(&mut app, "a.rs", 2, 4);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_list_of_a_run_s_errors_goes_to_the_one_picked_and_tells_agents_nothing() {
    let scratch = Scratch::new("runs-list");
    let file = project(&scratch);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    compile(
        &mut app,
        &format!("{} SPC {}", typing("cat"), typing("out.txt")),
    );
    let started = Instant::now();
    while app.call("get-state", None)["cursor"]["row"] != 2 {
        assert!(started.elapsed() < Duration::from_secs(10), "no error");
        app.send_keys("C-c c 1");
        std::thread::sleep(Duration::from_millis(100));
    }
    let mut agent = let_in(&mut app);
    app.send_keys("C-c c l");
    app.wait_for("the list", asks);
    // What is typed while the rows come narrows them once they are there.
    app.send_keys(&typing("expected"));
    let state = app.wait_for("the row and its file beside", |state| {
        let list = &state["prompts"][0]["completion"];
        list["count"] == 1 && list["preview_kind"] == "excerpt"
    });
    let rows = &state["prompts"][0]["completion"]["rows"];
    assert_eq!(rows[0], "src/b.c:2: error: expected ';'");
    // An agent learns that a prompt is open, and nothing of what it lists or shows beside.
    std::thread::sleep(Duration::from_millis(1200));
    for method in ["state", "screen"] {
        let seen = agent.call(method, None).unwrap().to_string();
        for told in ["src/b.c", "expected", "mismatched", "int b"] {
            assert!(!seen.contains(told), "{method} tells {told}: {seen}");
        }
    }
    let seen = agent.call("state", None).unwrap();
    assert_eq!(seen["prompts"].as_array().map(Vec::len), Some(1));
    app.send_keys("RET");
    at(&mut app, "b.c", 1, 2);
    // The run goes on from the one picked.
    app.send_keys("C-c c p");
    at(&mut app, "a.rs", 2, 4);
}

/// Shows errors of one line twice, then goes on until it is told to end, and takes a while to.
const SLOW: &[u8] = b"trap 'sleep 2; exit 1' TERM\n\
if [ -f first ]; then echo 'src/b.c:1:1: error: other'; touch second; else\n\
echo 'src/b.c:2:1: error: early'; echo 'src/b.c:2:5: error: late'; touch first; fi\n\
sleep 60\n";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_row_picked_is_that_row_and_goes_nowhere_once_the_run_started_again() {
    let scratch = Scratch::new("runs-rows");
    let file = project(&scratch);
    scratch.write("shop/slow.sh", SLOW);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    compile(
        &mut app,
        &format!("{} SPC {}", typing("sh"), typing("slow.sh")),
    );
    let started = Instant::now();
    while app.call("get-state", None)["buffer"]["name"] != "b.c" {
        assert!(started.elapsed() < Duration::from_secs(10), "no error");
        app.send_keys("C-c c 1");
        std::thread::sleep(Duration::from_millis(100));
    }
    at(&mut app, "b.c", 1, 0);
    let two = |state: &Value| state["prompts"][0]["completion"]["count"] == 2;
    app.send_keys("C-c c l");
    app.wait_for("both rows", two);
    app.send_keys("C-n RET");
    at(&mut app, "b.c", 1, 4);
    // The run is told to end and begin again; the list opens on what it wrote before.
    app.send_keys("C-c c r");
    app.send_keys("C-c c l");
    app.wait_for("both rows", two);
    let second = scratch.path().join("shop/second");
    let started = Instant::now();
    while !second.is_file() {
        assert!(started.elapsed().as_secs() < 15, "it began again");
        std::thread::sleep(Duration::from_millis(50));
    }
    app.send_keys("RET");
    app.wait_for("why it goes nowhere", |state| {
        state["echo"].to_string().contains("The run started again")
    });
    at(&mut app, "b.c", 1, 4);
    app.send_keys("C-c c k C-c c k");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_error_is_found_again_after_edits_above_it_and_a_file_that_changed_says_so() {
    let scratch = Scratch::new("runs-moved");
    let file = project(&scratch);
    scratch.write(
        "shop/out.txt",
        b"src/a.rs:1:1: error: first\nsrc/a.rs:3:5: error: second\nsrc/b.c:2:3: error: third\n",
    );
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    compile(
        &mut app,
        &format!("{} SPC {}", typing("cat"), typing("out.txt")),
    );
    let told = |app: &mut App, what: &'static str| {
        app.wait_for(what, |state| state["echo"].to_string().contains(what));
    };
    let started = Instant::now();
    while !app.call("get-state", None)["echo"]
        .to_string()
        .contains("Error 1 of 3")
    {
        assert!(started.elapsed() < Duration::from_secs(10), "no error");
        app.send_keys("C-c c 1");
        std::thread::sleep(Duration::from_millis(100));
    }
    at(&mut app, "a.rs", 0, 0);
    // More edits than the buffer's log of them keeps.
    for _ in 0..40 {
        app.send_keys("y RET");
    }
    app.send_keys("C-x `");
    at(&mut app, "a.rs", 42, 4);
    scratch.write("shop/src/b.c", b"int z;\nint a;\nint b\n");
    app.send_keys("C-x `");
    told(&mut app, "Error 3 of 3 \u{b7} changed since the run");
    at(&mut app, "b.c", 1, 2);
    app.send_keys("C-c c l");
    let state = app.wait_for("the rows", |state| {
        state["prompts"][0]["completion"]["count"] == 3
    });
    assert_eq!(
        state["prompts"][0]["completion"]["rows"],
        serde_json::json!([
            "src/a.rs:41: error: first",
            "src/a.rs:43: error: second",
            "src/b.c:2: changed since the run \u{b7} error: third"
        ])
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn another_command_asks_before_it_stops_the_one_that_runs() {
    let scratch = Scratch::new("runs-replace");
    let file = project(&scratch);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    compile(&mut app, &format!("{} SPC 1 0 0 0", typing("sleep")));
    app.wait_for("the run's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    // oso takes keys meanwhile.
    app.send_keys("C-e");
    app.wait_for("point at the end", |state| state["cursor"]["column"] == 3);
    let touch = format!("{} SPC {}", typing("touch"), typing("made.txt"));
    compile(&mut app, &touch);
    app.wait_for("the question", |state| {
        state["prompts"][0]["kind"] == "question"
    });
    app.send_keys("y");
    let made = scratch.path().join("shop/made.txt");
    let started = Instant::now();
    while !made.is_file() {
        assert!(started.elapsed().as_secs() < 15, "it ran at the root");
        std::thread::sleep(Duration::from_millis(50));
    }
    // With nothing running, nothing is stopped. The file is there before its run has ended: the line that
    // tells the end is withheld, and the state has no modeline beside it.
    app.wait_for("no prompt", |state| !asks(state));
    app.wait_for("the end", |state| state["modeline"].is_null());
    app.send_keys("C-c c k");
    app.wait_for("nothing to stop", |state| {
        state["echo"] == "No run goes on here"
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_asks_while_a_run_goes_on_and_ends_it() {
    let scratch = Scratch::new("runs-restart");
    let file = project(&scratch);
    let mut old = App::start(Some(&file), scratch.path());
    old.wait_until_ready();
    // It writes a byte each second for as long as it lives.
    let beat = scratch.path().join("shop/beat");
    let command = typing("while :;do echo>>beat;sleep 1;done").replace("   ", " SPC ");
    compile(&mut old, &command);
    let size = || std::fs::metadata(&beat).map_or(0, |file| file.len());
    let started = Instant::now();
    while size() < 2 {
        assert!(started.elapsed() < Duration::from_secs(15), "it runs");
        std::thread::sleep(Duration::from_millis(50));
    }

    // `n` stays, and the run goes on.
    old.send_keys("M-x");
    old.wait_for("the prompt", asks);
    old.send_keys(&typing("oso-restart"));
    old.send_keys("RET");
    let state = old.wait_for("the question", |state| {
        state["prompts"][0]["kind"] == "question"
    });
    let label = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
    assert!(label.contains("*run: shop*"), "{state}");
    old.send_keys("n");
    old.wait_for("no prompt", |state| !asks(state));
    let was = size();
    std::thread::sleep(Duration::from_secs(3));
    assert!(size() > was, "the run goes on");

    // `y` restarts, and the run ends with the oso that started it.
    let before = old.instances_beside();
    old.send_keys("M-x");
    old.wait_for("the prompt", asks);
    old.send_keys(&typing("oso-restart"));
    old.send_keys("RET");
    old.wait_for("the question", |state| {
        state["prompts"][0]["kind"] == "question"
    });
    old.send_keys("y");
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    let was = size();
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(size(), was, "the run ended");
    // Its output is not brought back.
    new.send_keys("C-c c k");
    new.wait_for("nothing to stop", |state| {
        state["echo"] == "No run goes on here"
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_header_of_another_file_says_how_a_run_does_until_its_output_is_shown() {
    let scratch = Scratch::new("runs-header");
    let file = project(&scratch);
    let make = b"all:\n\t@cat out.txt; while ! test -f go; do sleep 0.1; done; test -f good\n";
    scratch.write("shop/Makefile", make);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let says = |app: &mut App, what: &str, said: &'static str| {
        app.wait_for(what, |state| state["modeline"].to_string().contains(said));
    };
    compile(&mut app, &typing("make"));
    app.wait_for("the run's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    app.send_keys("C-x 1");
    // With no key and no event, the clock goes on by itself.
    let state = app.wait_for("two seconds, or an end too early", |state| {
        state["modeline"].is_null() || state["modeline"].to_string().contains("run 0:02")
    });
    if state["modeline"].is_null() {
        // The withheld line of an end stays until a key, and hides the clock for good.
        app.send_keys("C-c c v");
        app.wait_for("the output's window", |state| {
            state["windows"]
                .as_array()
                .is_some_and(|all| all.len() == 2)
        });
        app.send_keys("C-x o");
        let output = app.state();
        let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 40 })));
        panic!(
            "the run ended before it was let go on: {}: {rows}",
            output["buffer"]["name"]
        );
    }
    scratch.write("shop/go", b"");
    // The line that tells the end is withheld, and the state has no modeline beside it.
    let ended = |app: &mut App| {
        app.wait_for("the end", |state| state["modeline"].is_null());
        app.send_keys("C-n");
    };
    ended(&mut app);
    // How many errors is not checked here: some makes add one of their own, in the Makefile.
    says(&mut app, "the failure, after a key too", "✗ ");
    app.send_keys("C-c c v");
    let quiet = |state: &Value| {
        let modeline = state["modeline"].to_string();
        state["modeline"].is_string() && !modeline.contains('✗') && !modeline.contains("run 0:")
    };
    app.wait_for("its output shown", quiet);
    app.send_keys("C-x 1");
    app.wait_for("it was looked at", quiet);
    scratch.write("shop/good", b"");
    app.send_keys("C-c c r");
    ended(&mut app);
    app.wait_for("a pass says nothing in a header", quiet);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_run_asks_about_unsaved_files_and_starts_once_they_are_saved() {
    let scratch = Scratch::new("runs-unsaved");
    let file = project(&scratch);
    // Each run adds a line: what it read of the file's first.
    let make = b"all:\n\t@head -n 1 src/a.rs >> seen.txt\n";
    scratch.write("shop/Makefile", make);
    let seen = scratch.path().join("shop/seen.txt");
    let read = || std::fs::read_to_string(&seen).unwrap_or_default();
    let wait = |lines: &str| {
        let started = Instant::now();
        while read() != lines {
            let late = started.elapsed() > Duration::from_secs(10);
            assert!(!late, "{:?}, not {lines:?}", read());
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.send_keys("X");
    compile(&mut app, &typing("make"));
    let question =
        |state: &Value| (state["prompts"].to_string()).contains("Save src/a.rs before the run?");
    app.wait_for("the question", question);
    app.send_keys("C-g");
    app.wait_for("it closed", |state| !asks(state));
    compile(&mut app, &typing("make"));
    app.wait_for("the question", question);
    app.send_keys("n");
    // Only the second one ran, with the file as it is on disk.
    wait("one\n");
    app.send_keys("C-c c r");
    app.wait_for("the question", question);
    app.send_keys("y");
    wait("one\nXone\n");
    // The prompt lists what ran here, and an empty answer runs the first. With nothing unsaved it
    // asks nothing.
    app.send_keys("C-x p c");
    app.wait_for("the row", |state| {
        state["prompts"].to_string().contains(r#""make""#)
    });
    app.send_keys("RET");
    wait("one\nXone\nXone\n");
    // A file that another program wrote is not saved over, and nothing runs.
    app.send_keys("Y");
    scratch.write("shop/src/a.rs", b"theirs\n");
    app.wait_for("the modeline to say so", |state| {
        (state["modeline"].to_string()).contains("[changed on disk]")
    });
    app.send_keys("C-c c r");
    app.wait_for("the question", question);
    app.send_keys("y");
    app.wait_for("why nothing ran", |state| {
        (state["echo"].to_string()).contains("Not run: src/a.rs was not saved")
    });
    assert_eq!(std::fs::read(&file).unwrap(), b"theirs\n");
    assert_eq!(read(), "one\nXone\nXone\n");
}
