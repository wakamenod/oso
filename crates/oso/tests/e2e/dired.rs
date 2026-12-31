//! The directory editor in the running app (ADR 0134): `C-x C-j` and `C-x d` listing a real
//! directory on the lister's threads, `RET` and `^` moving between directories in one buffer,
//! opening a file, the watcher's refresh, `s` and `(`, a listing that may hold secrets, a
//! listing over a restart, `C-x C-f` listing a directory (ADR 0141), `C-o` showing a row in
//! another window, each listing's own order, `C-u s` reading its switches, `j` and `<`
//! scrolling to a row out of view, and a directory's name or `.` typed whole given by one `RET`.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The rows' text,
//! their order and the platform's listing have their own tests.

use serde_json::{Value, json};

use super::handover::hand_over;
use super::harness::{App, Scratch};
use super::typing;

/// The shown buffer's rows, whole.
fn rows(app: &mut App) -> Vec<String> {
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 1000 })));
    text["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The row whose name is `name`, by its end.
fn row_of(rows: &[String], name: &str) -> usize {
    rows.iter()
        .position(|row| row.ends_with(&format!("  {name}")))
        .unwrap_or_else(|| panic!("no row for {name} in {rows:?}"))
}

/// Waits for the listing named `name` to show with a row ending in `last`, and returns the
/// state then.
fn listed(app: &mut App, name: &str, last: &str) -> Value {
    let name = name.to_owned();
    app.wait_for("a listing", |state| {
        state["buffer"]["name"] == name.as_str()
    });
    let started = std::time::Instant::now();
    while !rows(app).iter().any(|row| row.ends_with(last)) {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "no {last} in {name}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.state()
}

/// Moves point by rows from where it is to `row`, with `n` and `p`.
fn go_to_row(app: &mut App, row: usize) {
    let at = app.state()["cursor"]["row"].as_u64().unwrap() as usize;
    let keys: Vec<&str> = if row > at {
        vec!["n"; row - at]
    } else {
        vec!["p"; at - row]
    };
    if !keys.is_empty() {
        app.send_keys(&keys.join(" "));
    }
    app.wait_for("point on the row", |state| state["cursor"]["row"] == row);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_c_j_lists_the_directory_and_moves_between_directories_in_one_buffer() {
    let scratch = Scratch::new("dired-move");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    scratch.write("listed/plan.md~", b"backup\n");
    std::fs::create_dir(scratch.path().join("listed/sub")).unwrap();
    scratch.write("listed/sub/inner.txt", b"inside\n");
    // A directory of its own, apart from the instance's state (ADR 0146, ADR 0148).
    let name = "listed/".to_owned();
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();

    app.send_keys("C-x C-j");
    let state = listed(&mut app, &name, "notes.md");
    assert!(
        state["modeline"]
            .as_str()
            .unwrap()
            .contains("Dired by name"),
        "{state}"
    );
    let shown = rows(&mut app);
    assert!(
        !shown.iter().any(|row| row.contains("plan.md~")),
        "{shown:?}"
    );
    assert!(
        row_of(&shown, "sub") < row_of(&shown, "notes.md"),
        "directories first"
    );
    assert_eq!(
        app.state()["cursor"]["row"],
        row_of(&shown, "notes.md"),
        "point on the file"
    );

    // `RET` on a directory lists it in the same buffer, and `^` comes back to it.
    let buffers = app.state()["buffers"].as_array().unwrap().len();
    go_to_row(&mut app, row_of(&shown, "sub"));
    app.send_keys("RET");
    listed(&mut app, "sub/", "inner.txt");
    assert_eq!(app.state()["buffers"].as_array().unwrap().len(), buffers);
    app.send_keys("^");
    listed(&mut app, &name, "notes.md");
    assert_eq!(app.state()["cursor"]["row"], row_of(&shown, "sub"));

    // `RET` on a file opens it.
    go_to_row(&mut app, row_of(&shown, "notes.md"));
    app.send_keys("RET");
    let state = app.wait_for("the file", |state| state["buffer"]["name"] == "notes.md");
    assert_eq!(state["buffer"]["path"], notes.to_string_lossy().as_ref());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_file_made_outside_shows_on_its_own_and_s_and_paren_change_the_rows() {
    let scratch = Scratch::new("dired-watch");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    // A directory of its own, apart from the instance's state (ADR 0146, ADR 0148).
    let name = "listed/".to_owned();
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x C-j");
    listed(&mut app, &name, "notes.md");
    let point = app.state()["cursor"]["row"].clone();

    scratch.write("listed/fresh.md", b"new\n");
    listed(&mut app, &name, "fresh.md");
    let shown = rows(&mut app);
    assert_eq!(
        app.state()["cursor"]["row"],
        row_of(&shown, "notes.md"),
        "point kept"
    );
    assert_ne!(point, Value::Null);

    app.send_keys("s");
    app.wait_for("by date", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("Dired by date"))
    });
    app.send_keys("(");
    let started = std::time::Instant::now();
    while rows(&mut app).iter().any(|row| row.contains("rw")) {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "details hidden"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(rows(&mut app).iter().any(|row| row == "     notes.md"));
}

/// Waits until the modeline says `note`.
fn modeline_says(app: &mut App, note: &str) -> Value {
    app.wait_for(note, |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains(note))
    })
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn each_listing_keeps_its_own_order_and_c_u_s_reads_switches() {
    let scratch = Scratch::new("dired-order");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    scratch.write("listed/big.md", &[b'x'; 4096]);
    scratch.write("listed/sub/inner.md", b"x\n");
    let name = "listed/".to_owned();
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x C-j");
    listed(&mut app, &name, "notes.md");
    app.send_keys("s");
    modeline_says(&mut app, "Dired by date");

    // Into a directory in place, the listing starts over by name, as a new dired buffer does.
    let shown = rows(&mut app);
    go_to_row(&mut app, row_of(&shown, "sub"));
    app.send_keys("RET");
    let state = listed(&mut app, "sub/", "inner.md");
    assert!(
        state["modeline"]
            .as_str()
            .unwrap()
            .contains("Dired by name"),
        "{state}"
    );

    // `C-u s` offers the listing's switches; sizes first, directories first.
    app.send_keys("^");
    listed(&mut app, &name, "notes.md");
    modeline_says(&mut app, "Dired by name");
    app.send_keys("C-u s");
    let state = app.wait_for("the switches prompt", |state| {
        state["prompts"][0]["text"] == "-aBhl --group-directories-first"
    });
    assert_eq!(
        state["prompts"].as_array().map(Vec::len),
        Some(1),
        "{state}"
    );
    app.send_keys("C-a C-k");
    // `typing` sends each character as a key, so the space goes as `SPC`.
    app.send_keys(&format!(
        "{} SPC {}",
        typing("-alS"),
        typing("--group-directories-first")
    ));
    app.send_keys("RET");
    modeline_says(&mut app, "Dired -alS --group-directories-first");
    let started = std::time::Instant::now();
    loop {
        let shown = rows(&mut app);
        let at = |name: &str| {
            shown
                .iter()
                .position(|row| row.ends_with(&format!(" {name}")))
        };
        if let (Some(sub), Some(big), Some(notes)) = (at("sub"), at("big.md"), at("notes.md"))
            && sub < big
            && big < notes
        {
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "by size: {shown:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    // Switches oso does not honour are refused whole, and the order stays.
    app.send_keys("C-u s C-a C-k");
    app.send_keys(&typing("-alc"));
    app.send_keys("RET");
    app.wait_for("the refusal", |state| state["echo"] == "Not honoured: -c");
    modeline_says(&mut app, "Dired -alS --group-directories-first");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_listing_inside_ssh_gives_the_socket_no_text() {
    let scratch = Scratch::new("dired-secret");
    let notes = scratch.write("notes.md", b"agenda\n");
    std::fs::create_dir(scratch.path().join(".ssh")).unwrap();
    scratch.write(".ssh/id_listed_key", b"not read\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    let directory = scratch.path().join(".ssh");
    app.send_keys("C-x d C-a C-k");
    app.send_keys(&typing(&directory.to_string_lossy()));
    app.send_keys("M-RET");
    let state = app.wait_for("the listing", |state| state["buffer"]["name"] == ".ssh/");
    assert_eq!(state["buffer"]["secret"], true, "{state}");
    assert!(!state.to_string().contains("id_listed_key"), "{state}");
    let text = app.try_call("get-text", Some(json!({ "start_row": 0, "rows": 100 })));
    assert!(!format!("{text:?}").contains("id_listed_key"), "{text:?}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_listing_comes_back_after_a_restart_listed_again() {
    let scratch = Scratch::new("dired-restart");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    scratch.write("listed/plan.md", b"budget\n");
    // A directory of its own, apart from the instance's state (ADR 0146, ADR 0148).
    let name = "listed/".to_owned();
    let mut old = App::start(Some(&notes), scratch.path());
    old.wait_until_ready();
    old.send_keys("C-x C-j");
    listed(&mut old, &name, "plan.md");
    let shown = rows(&mut old);
    go_to_row(&mut old, row_of(&shown, "plan.md"));
    old.send_keys("s");
    old.wait_for("by date", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("by date"))
    });
    let row = old.state()["cursor"]["row"].clone();

    let mut new = App::start(None, scratch.path());
    new.wait_until_ready();
    hand_over(&mut old, &mut new);
    let state = listed(&mut new, &name, "plan.md");
    assert!(
        state["modeline"].as_str().unwrap().contains("by date"),
        "{state}"
    );
    new.wait_for("point where it was", |state| state["cursor"]["row"] == row);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn marks_show_stay_over_a_refresh_and_toggle() {
    let scratch = Scratch::new("dired-marks");
    // A directory of its own, apart from the instance's state beside it (ADR 0146), which the
    // recent files write to (ADR 0148), so that `t` meets only these rows.
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    scratch.write("listed/plan.md", b"budget\n");
    let name = "listed/".to_owned();
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x C-j");
    listed(&mut app, &name, "plan.md");
    let shown = rows(&mut app);
    go_to_row(&mut app, row_of(&shown, "notes.md"));
    app.send_keys("m");
    app.wait_for("one marked", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("1 marked"))
    });
    let marked = |app: &mut App, name: &str| {
        rows(app)
            .iter()
            .any(|row| row.starts_with('*') && row.ends_with(&format!("  {name}")))
    };
    assert!(marked(&mut app, "notes.md"));
    // A new file has the directory listed again, and the mark stays.
    scratch.write("listed/fresh.md", b"new\n");
    listed(&mut app, &name, "fresh.md");
    assert!(marked(&mut app, "notes.md"));
    // `t` marks every other row, and `.` and `..` never.
    app.send_keys("t");
    app.wait_for("two marked", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("2 marked"))
    });
    assert!(marked(&mut app, "plan.md") && marked(&mut app, "fresh.md"));
    assert!(!marked(&mut app, "notes.md"));
    assert!(
        !rows(&mut app)
            .iter()
            .any(|row| row.starts_with('*') && row.ends_with("  ."))
    );
    app.send_keys("U");
    app.wait_for("none marked", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.ends_with("Dired by name"))
    });
    assert!(!rows(&mut app).iter().any(|row| row.starts_with('*')));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_c_f_ret_lists_the_buffers_directory_and_a_directory_typed() {
    let scratch = Scratch::new("dired-find-file");
    let notes = scratch.write("notes.md", b"agenda\n");
    scratch.write("sub/plan.md", b"budget\n");
    scratch.write("sub/.hidden", b"dot\n");
    let name = format!("{}/", scratch.path().file_name().unwrap().to_string_lossy());
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    let prompt_listed = |state: &Value| state["prompts"][0]["completion"]["pending"] == false;
    app.send_keys("C-x C-f");
    app.wait_for("the prompt's listing", prompt_listed);
    app.send_keys("RET");
    let state = listed(&mut app, &name, "notes.md");
    assert_eq!(state["prompts"], json!([]));
    // A directory typed without its `/` is found to be one by the loader, and listed too.
    app.send_keys("C-x C-f");
    app.wait_for("the prompt's listing", prompt_listed);
    app.send_keys(&typing("sub"));
    app.send_keys("M-RET");
    let state = listed(&mut app, "sub/", "plan.md");
    let names: Vec<&Value> = (state["buffers"].as_array().expect("buffers").iter())
        .map(|buffer| &buffer["name"])
        .collect();
    assert!(!names.iter().any(|name| *name == "sub"), "{names:?}");

    // A directory's name typed whole is given at once by `RET`, not gone into (ADR 0252).
    app.send_keys("^");
    listed(&mut app, &name, "notes.md");
    app.send_keys("C-x C-f");
    app.wait_for("the prompt's listing", prompt_listed);
    app.send_keys(&typing("sub"));
    app.wait_for("sub/ matched", |state| {
        state["prompts"][0]["completion"]["rows"][0] == "sub/"
    });
    app.send_keys("RET");
    let state = listed(&mut app, "sub/", "plan.md");
    assert_eq!(state["prompts"], json!([]), "one RET");

    // `.` gives the directory, not the first dot file's row.
    app.send_keys("C-x C-f");
    app.wait_for("the prompt's listing", prompt_listed);
    app.send_keys(".");
    app.wait_for(".hidden matched", |state| {
        state["prompts"][0]["completion"]["rows"][0] == ".hidden"
    });
    app.send_keys("RET");
    let state = app.wait_for("the prompt closed", |state| state["prompts"] == json!([]));
    assert_eq!(state["buffer"]["name"], "sub/", "{state}");
    let names: Vec<&Value> = (state["buffers"].as_array().expect("buffers").iter())
        .map(|buffer| &buffer["name"])
        .collect();
    assert!(!names.iter().any(|name| *name == ".hidden"), "{names:?}");
}

/// The buffer each window shows, in the frame's order, and which window is selected. A
/// listing is an internal buffer, which `buffers` leaves out, so windows are told apart by id.
fn windows(state: &Value) -> (Vec<Value>, usize) {
    let windows = state["windows"].as_array().unwrap();
    let buffers = windows
        .iter()
        .map(|window| window["buffer"].clone())
        .collect();
    let selected = windows
        .iter()
        .position(|window| window["selected"] == true)
        .expect("a selected window");
    (buffers, selected)
}

/// The id of the user's buffer named `name`, if there is one.
fn buffer_named(state: &Value, name: &str) -> Option<Value> {
    state["buffers"]
        .as_array()?
        .iter()
        .find(|buffer| buffer["name"] == name)
        .map(|buffer| buffer["id"].clone())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_o_shows_a_row_in_another_window_and_stays_in_the_listing() {
    let scratch = Scratch::new("dired-display");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    // A directory of its own, apart from the instance's state (ADR 0146, ADR 0148).
    let name = "listed/".to_owned();
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x 1 C-x C-j");
    let state = listed(&mut app, &name, "notes.md");
    let listing = state["buffer"]["id"].clone();
    let shown = rows(&mut app);
    let point = row_of(&shown, "notes.md");
    assert_eq!(state["cursor"]["row"], point);

    // On a file: a second window shows it, and the listing's stays selected, point unmoved.
    app.send_keys("C-o");
    let state = app.wait_for("the file beside", |state| {
        let file = buffer_named(state, "notes.md");
        file.is_some_and(|file| windows(state).0.contains(&file))
    });
    let (buffers, selected) = windows(&state);
    assert_eq!(buffers.len(), 2, "{buffers:?}");
    assert_eq!(buffers[selected], listing);
    assert_eq!(state["buffer"]["name"], name.as_str());
    assert_eq!(state["cursor"]["row"], point);

    // On `..`: the other window lists the directory above, with point on the one left.
    let file = buffer_named(&state, "notes.md").unwrap();
    go_to_row(&mut app, row_of(&shown, ".."));
    app.send_keys("C-o");
    let state = app.wait_for("the directory above beside", |state| {
        let (buffers, selected) = windows(state);
        buffers.len() == 2 && buffers[selected] == listing && buffers[1 - selected] != file
    });
    assert_eq!(state["buffer"]["name"], name.as_str());
    assert_eq!(state["cursor"]["row"], row_of(&shown, ".."));
    let above = scratch
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
        + "/";
    app.send_keys("C-x o");
    listed(&mut app, &above, "listed");
    let parent = rows(&mut app);
    app.wait_for("point on the directory left", |state| {
        state["cursor"]["row"] == row_of(&parent, "listed")
    });
}

/// The window `q` leaves selected, and how many windows there are, once it settles.
fn after_q(app: &mut App, what: &str, count: usize, shows: &Value) -> Value {
    let shows = shows.clone();
    app.wait_for(what, move |state| {
        let (buffers, selected) = windows(state);
        buffers.len() == count && buffers[selected] == shows
    })
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn q_deletes_the_window_o_or_c_o_split_off_and_puts_back_one_c_o_reused() {
    let scratch = Scratch::new("dired-quit-window");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    scratch.write("listed/one/a.md", b"a\n");
    scratch.write("listed/two/b.md", b"b\n");
    let name = "listed/".to_owned();
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x 1 C-x C-j");
    let state = listed(&mut app, &name, "two");
    let listing = state["buffer"]["id"].clone();
    let shown = rows(&mut app);

    // `o` splits a window off for `one/` and selects it; `q` there deletes it (ADR 0245).
    go_to_row(&mut app, row_of(&shown, "one"));
    app.send_keys("o");
    listed(&mut app, "one/", "a.md");
    assert_eq!(windows(&app.state()).0.len(), 2);
    app.send_keys("q");
    let state = after_q(&mut app, "the split window gone", 1, &listing);
    assert_eq!(state["buffer"]["name"], name.as_str());

    // `C-o` twice: the window split off for `one/` is reused for `two/`.
    app.send_keys("C-o");
    let state = app.wait_for("one/ beside", |state| windows(state).0.len() == 2);
    let (buffers, selected) = windows(&state);
    assert_eq!(buffers[selected], listing);
    let one = buffers[1 - selected].clone();
    go_to_row(&mut app, row_of(&shown, "two"));
    app.send_keys("C-o");
    let state = app.wait_for("two/ beside", |state| {
        let (buffers, selected) = windows(state);
        buffers.len() == 2 && buffers[1 - selected] != one
    });
    assert_eq!(windows(&state).0[windows(&state).1], listing);

    // The first `q` there shows `one/` again and selects the listing; the second deletes it.
    app.send_keys("C-x o");
    listed(&mut app, "two/", "b.md");
    app.send_keys("q");
    let state = after_q(&mut app, "one/ again, the listing selected", 2, &listing);
    let (buffers, selected) = windows(&state);
    assert_eq!(buffers[1 - selected], one);
    app.send_keys("C-x o");
    listed(&mut app, "one/", "a.md");
    app.send_keys("q");
    let state = after_q(&mut app, "the window gone", 1, &listing);
    assert_eq!(state["buffer"]["name"], name.as_str());
}

/// Waits for point on `row`, drawn in the view, and returns the state then.
fn drawn_on_row(app: &mut App, what: &str, row: usize) -> Value {
    app.wait_for(what, |state| {
        state["cursor"]["row"] == row && !state["cursor"]["px"].is_null()
    })
}

/// The first row the view shows.
fn top(state: &Value) -> u64 {
    state["scroll"]["top"].as_u64().expect("scroll top")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn j_and_angle_brackets_scroll_to_a_row_out_of_view() {
    let scratch = Scratch::new("dired-goto");
    let notes = scratch.write("listed/notes.md", b"agenda\n");
    std::fs::create_dir(scratch.path().join("listed/sub")).unwrap();
    // More rows than any window the harness opens.
    for i in 0..150 {
        scratch.write(&format!("listed/f{i:03}.txt"), b"x\n");
    }
    let name = "listed/".to_owned();
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x C-j");
    listed(&mut app, &name, "notes.md");
    let shown = rows(&mut app);
    app.send_keys("M-<");
    let state = drawn_on_row(&mut app, "point at the top", 0);
    assert_eq!(top(&state), 0, "{state}");

    // `j` to a row below the view moves point there, sets the mark, and the view follows.
    app.send_keys("j");
    app.wait_for("the goto prompt", |state| {
        state["prompts"][0]["prompt"] == "Goto file:"
    });
    app.send_keys(&typing("f140.txt"));
    app.send_keys("RET");
    let state = drawn_on_row(&mut app, "point on f140.txt", row_of(&shown, "f140.txt"));
    assert!(top(&state) > 0, "{state}");
    assert_eq!(state["echo"], "Mark set", "{state}");
    assert_eq!(state["cursor"]["mark"]["row"], 0, "{state}");

    // A directory's name typed whole goes to its row at the first `RET` (ADR 0252).
    app.send_keys("j");
    app.wait_for("the goto prompt", |state| {
        state["prompts"][0]["prompt"] == "Goto file:"
    });
    app.send_keys(&typing("sub"));
    app.wait_for("sub/ matched", |state| {
        state["prompts"][0]["completion"]["rows"][0] == "sub/"
    });
    app.send_keys("RET");
    let state = drawn_on_row(&mut app, "point on sub", row_of(&shown, "sub"));
    assert_eq!(state["prompts"], json!([]), "one RET");

    // `<` from the end to the directory row above the view: the view goes back up to it.
    app.send_keys("M->");
    let end = drawn_on_row(&mut app, "point at the end", shown.len() - 1);
    let sub = row_of(&shown, "sub");
    assert!(top(&end) > sub as u64, "{end}");
    app.send_keys("<");
    let state = drawn_on_row(&mut app, "point on sub", sub);
    assert!(top(&state) <= sub as u64, "{state}");
}
