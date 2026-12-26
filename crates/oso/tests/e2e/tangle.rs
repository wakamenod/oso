//! Org's tangle in the running app (ADR 0228, step 6): `C-c C-v t` asks once with the targets
//! listed in a window below, gone with the question, `y` writes them and remembers the set, the same set then asks nothing,
//! `C-u` tangles one block when only the rest of the file is refused and asks each time, and a
//! whole file with a refused block writes nothing. And step 7: the person's save tangles an
//! approved file, a reload from disk makes it ask again, and a file with no target says nothing. Synthetic Org files in a scratch directory,
//! a home of the flow's own, and the dev socket's keys standing in for the person's.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the plan, the
//! question's text, the record and the writes have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde_json::Value;

use super::harness::{App, Scratch};

/// The question open, if one is.
fn question(state: &Value) -> &str {
    state["prompts"][0]["prompt"].as_str().unwrap_or("")
}

fn echo(state: &Value) -> &str {
    state["echo"].as_str().unwrap_or("")
}

/// The windows' areas and the buffers' names they show, in the frame's order.
fn windows(state: &Value) -> Vec<(Value, String)> {
    let name = |id: &Value| {
        (state["buffers"].as_array().into_iter().flatten())
            .find(|buffer| buffer["id"] == *id)
            .map(|buffer| buffer["name"].as_str().unwrap_or("").to_owned())
            .unwrap_or_default()
    };
    (state["windows"].as_array().into_iter().flatten())
        .map(|window| (window["area"].clone(), name(&window["buffer"])))
        .collect()
}

/// The position of the selected window in the frame's order.
fn selected(state: &Value) -> usize {
    (state["windows"].as_array().into_iter().flatten())
        .position(|window| window["selected"] == true)
        .expect("no window is selected")
}

/// Sends `keys`, waits for the question starting `label`, the targets listed in a window just
/// below the selected one, which stays selected, every other window as it was; answers `key`,
/// and waits for the windows as they were.
fn asked(app: &mut App, keys: &str, label: &str, key: &str) -> Value {
    let before_state = app.state();
    let (before, at) = (windows(&before_state), selected(&before_state));
    app.send_keys(keys);
    let state = app.wait_for("the question", |state| question(state).starts_with(label));
    let mut during = windows(&state);
    assert_eq!(during.len(), before.len() + 1, "{state}");
    assert_eq!(selected(&state), at, "{state}");
    // The list's buffer is withheld from agents, so the state names no buffer for it.
    let (list, shown) = during.remove(at + 1);
    assert_eq!(shown, "", "{state}");
    // The list's text starts under its own header, the row after the window above (ADR 0300).
    let above = &during[at].0;
    assert_eq!(
        list["row"],
        above["row"].as_u64().unwrap() + above["rows"].as_u64().unwrap() + 1
    );
    let others = |all: &[(Value, String)]| {
        let mut all = all.to_vec();
        all.remove(at);
        all
    };
    // Each other window shows what it showed, as wide and where it was. Under cards (ADR 0298)
    // the list's card takes its padding and a gap from the run's pixels, which the run's
    // windows share by their weights, so one may give up a row, and one under it start a row
    // earlier.
    let (others_during, others_before) = (others(&during), others(&before));
    assert_eq!(others_during.len(), others_before.len(), "{state}");
    let cells = |area: &Value, key: &str| area[key].as_u64().unwrap();
    for ((area, shown), (was, was_shown)) in others_during.iter().zip(&others_before) {
        assert_eq!(shown, was_shown, "{state}");
        for key in ["column", "columns"] {
            assert_eq!(area[key], was[key], "{state}");
        }
        for key in ["row", "rows"] {
            let (now, then) = (cells(area, key), cells(was, key));
            assert!(now <= then && then - now <= 1, "{state}");
        }
    }
    app.send_keys(key);
    app.wait_for("the question closed", |state| {
        question(state).is_empty() && windows(state) == before
    })
}

const WHOLE: &str = "\
* Tools
#+begin_src sh :tangle out/run.sh :mkdirp yes :shebang \"#!/bin/sh\"
echo run
#+end_src
#+begin_src conf :tangle b.conf
key = 1
#+end_src
";

const PART: &str = "\
#+begin_src sh :tangle a.sh :var x=1
echo $x
#+end_src
#+begin_src sh :tangle d.txt
d
#+end_src
";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_tangle_asks_once_writes_and_a_part_asks_each_time() {
    let scratch = Scratch::new("tangle");
    let home = scratch.path().join("home");
    fs::create_dir(&home).unwrap();
    let org = scratch.write("init.org", WHOLE.as_bytes());
    let part = scratch.write("part.org", PART.as_bytes());
    let config = scratch.write("config.toml", b"");
    let set = [("HOME", home.as_os_str())];
    let mut app = App::start_with_file_config_and_env(&org, scratch.path(), &config, &set);
    app.wait_until_ready();
    app.wait_for("the Org file", |state| {
        state["buffer"]["name"] == "init.org" && state["buffer"]["loading"].is_null()
    });
    // Two windows, so that the list's is seen to come from the selected one alone.
    app.send_keys("C-x 2");
    app.wait_for("two windows", |state| windows(state).len() == 2);

    // The first tangle asks, listing both targets; `n` writes nothing.
    asked(
        &mut app,
        "C-c C-v t",
        "Tangle init.org into these 2 files?",
        "n",
    );
    assert!(!scratch.path().join("b.conf").exists());

    // `y` writes them, the directory and the mode with them.
    asked(
        &mut app,
        "C-c C-v t",
        "Tangle init.org into these 2 files?",
        "y",
    );
    app.wait_for("the tangle", |state| {
        echo(state) == "Tangled 2 blocks to 2 files"
    });
    let run = scratch.path().join("out/run.sh");
    assert_eq!(fs::read_to_string(&run).unwrap(), "#!/bin/sh\necho run\n");
    assert_eq!(
        fs::metadata(&run).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(
        fs::read_to_string(scratch.path().join("b.conf")).unwrap(),
        "key = 1\n"
    );
    let record = scratch.path().join("state/org/tangle-files");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !record.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        fs::metadata(&record).unwrap().permissions().mode() & 0o777,
        0o600
    );

    // The same set asks nothing, and leaves the files as they are.
    app.send_keys("C-c C-v t");
    let state = app.wait_for("the second tangle", |state| {
        echo(state) == "Tangled 2 blocks to 2 files (2 unchanged)"
    });
    assert_eq!(question(&state), "");

    a_part_asks_each_time(&mut app, &scratch, &part, &record);
}

/// In `part.org`, whose whole file is refused, `C-u` tangles the block that can tangle, asking
/// each time and remembering nothing.
fn a_part_asks_each_time(app: &mut App, scratch: &Scratch, part: &Path, record: &Path) {
    // A whole file with a refused block writes nothing and says why.
    app.open_file(part);
    app.wait_for("the second Org file", |state| {
        state["buffer"]["name"] == "part.org" && state["buffer"]["loading"].is_null()
    });
    app.send_keys("C-c C-v t");
    app.wait_for("the refusal", |state| {
        echo(state) == "Tangle refused: :var (line 1)"
    });

    // `C-u` on the block that can tangle asks, saying the rest cannot; `C-g` writes nothing,
    // and it asks again after each answer.
    app.send_keys("M-< C-n C-n C-n C-n");
    asked(
        app,
        "C-u C-c C-v t",
        "Tangle part of part.org into this file?",
        "C-g",
    );
    assert!(!scratch.path().join("d.txt").exists());
    for _ in 0..2 {
        asked(
            app,
            "C-u C-c C-v t",
            "Tangle part of part.org into this file?",
            "y",
        );
        app.wait_for("the part tangled", |state| {
            echo(state).starts_with("Tangled 1 block to 1 file")
        });
    }
    assert_eq!(
        fs::read_to_string(scratch.path().join("d.txt")).unwrap(),
        "d\n"
    );
    assert!(!scratch.path().join("a.sh").exists());
    let remembered = fs::read_to_string(record).unwrap();
    assert!(remembered.contains("init.org"), "{remembered}");
    assert!(!remembered.contains("part.org"), "{remembered}");
}

const SAVED: &str = "\
#+begin_src conf :tangle saved.conf
key = 1
#+end_src
";

/// Types `text` at the end of the block's line in the selected buffer, saves it, and waits for
/// the echo area to say `said`.
fn type_and_save(app: &mut App, text: &str, said: &str) -> Value {
    app.send_keys(&format!("M-< C-n C-e {text} C-x C-s"));
    app.wait_for(said, |state| echo(state) == said)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_save_tangles_an_approved_file_and_a_change_on_disk_asks_again() {
    let scratch = Scratch::new("tangle-save");
    let home = scratch.path().join("home");
    fs::create_dir(&home).unwrap();
    let org = scratch.write("saved.org", SAVED.as_bytes());
    let notes = scratch.write("notes.org", b"* Notes\n");
    let config = scratch.write("config.toml", b"");
    let target = scratch.path().join("saved.conf");
    let set = [("HOME", home.as_os_str())];
    let mut app = App::start_with_file_config_and_env(&org, scratch.path(), &config, &set);
    app.wait_until_ready();
    app.wait_for("the Org file", |state| {
        state["buffer"]["name"] == "saved.org" && state["buffer"]["loading"].is_null()
    });

    // A save before any yes writes nothing, and says which key asks.
    type_and_save(
        &mut app,
        "2",
        "Not tangled: saved.org's targets need a yes; C-c C-v t asks",
    );
    assert!(!target.exists());
    asked(
        &mut app,
        "C-c C-v t",
        "Tangle saved.org into this file?",
        "y",
    );
    app.wait_for("the tangle", |state| {
        echo(state) == "Tangled 1 block to 1 file"
    });
    assert_eq!(fs::read_to_string(&target).unwrap(), "key = 12\n");

    // Approved, the person's save tangles what it saved.
    type_and_save(&mut app, "3", "Tangled 1 block to 1 file");
    assert_eq!(fs::read_to_string(&target).unwrap(), "key = 123\n");

    // Text from outside oso: the save writes nothing until the person says yes again.
    let new = scratch.path().join("saved.org.new");
    fs::write(&new, SAVED.replace("key = 1", "key = 9")).unwrap();
    fs::rename(&new, &org).unwrap();
    app.wait_for("the reload", |state| echo(state) == "Reloaded saved.org");
    type_and_save(
        &mut app,
        "4",
        "Not tangled: saved.org changed outside oso; C-c C-v t asks",
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "key = 123\n");
    asked(
        &mut app,
        "C-c C-v t",
        "saved.org changed outside oso: tangle it into this file?",
        "y",
    );
    app.wait_for("the tangle", |state| {
        echo(state) == "Tangled 1 block to 1 file"
    });
    assert_eq!(fs::read_to_string(&target).unwrap(), "key = 94\n");
    type_and_save(&mut app, "5", "Tangled 1 block to 1 file");
    assert_eq!(fs::read_to_string(&target).unwrap(), "key = 945\n");

    // `C-x s`'s save is the person's too, and its question does not stop the tangle.
    app.send_keys("M-< C-n C-e 6 C-x s");
    let state = app.wait_for("the question", |state| question(state).starts_with("Save "));
    assert!(question(&state).contains("saved.org? (1 of 1)"), "{state}");
    app.send_keys("y");
    app.wait_for("the tangle", |state| {
        echo(state) == "Tangled 1 block to 1 file"
    });
    assert_eq!(fs::read_to_string(&target).unwrap(), "key = 9456\n");

    // A file with no target saves as any other, and says nothing more.
    app.open_file(&notes);
    app.wait_for("the notes", |state| {
        state["buffer"]["name"] == "notes.org" && state["buffer"]["loading"].is_null()
    });
    app.send_keys("M-> x C-x C-s");
    app.wait_for("the save", |state| echo(state).starts_with("Wrote "));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let state = app.state();
    assert!(echo(&state).starts_with("Wrote "), "{state}");
}
