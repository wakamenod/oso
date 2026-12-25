//! jejeje in the running app (ADR 0191, step 3): what `jejeje-template` opens shows as its
//! thread answers, with no key after it, against a stand-in `je` that only says where the
//! templates are. No real `je` runs.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Finding `je`,
//! reading its answer and choosing the file have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use serde_json::{Value, json};

use super::harness::{App, Scratch};

/// Whether a look found `je`: none of jejeje's names is hidden. Other features' may be, as
/// enghi's are with no `[enghi] url`.
fn je_found(state: &Value) -> bool {
    state["hidden_commands"].as_array().is_some_and(|hidden| {
        !(hidden.iter())
            .filter_map(Value::as_str)
            .any(|name| name == "jejeje" || name.starts_with("jejeje-"))
    })
}

/// The shown buffer's rows, whole.
fn rows(app: &mut App) -> Vec<String> {
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 100 })));
    (text["rows"].as_array().expect("rows").iter())
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_template_opens_as_je_answers_with_no_key_after() {
    let scratch = Scratch::new("jejeje-template");
    let templates = scratch.path().join("templates");
    let je = scratch.write(
        "bin/je",
        format!(
            "#!/bin/sh\n[ \"$1\" = config ] && echo 'template_dir = {}' && exit 0\nexit 2\n",
            templates.display()
        )
        .as_bytes(),
    );
    fs::set_permissions(&je, fs::Permissions::from_mode(0o755)).expect("cannot make je run");
    scratch.write("templates/main.cpp", b"// the template\n");
    let solution = scratch.write("contest/a/main.cpp", b"int main() {}\n");
    scratch.write("contest/a/b.py", b"print(1)\n");
    let config = scratch.write(
        "config.toml",
        format!("[jejeje]\nje = \"{}\"\n", je.display()).as_bytes(),
    );
    let mut app = App::start_with_file_config_and_env(&solution, scratch.path(), &config, &[]);
    app.wait_until_ready();
    app.wait_for("je found", je_found);

    // The template of the file's name opens, and nothing else is pressed meanwhile.
    app.send_keys("C-c j T");
    app.wait_for("the template", |state| {
        state["buffer"]["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("main.cpp<"))
    });
    app.wait_until_ready();
    assert_eq!(rows(&mut app)[0], "// the template");

    // A file with no template of its name: the directory's listing.
    app.open_file(&scratch.path().join("contest/a/b.py"));
    app.wait_for("b.py", |state| state["buffer"]["name"] == "b.py");
    app.send_keys("C-c j T");
    app.wait_for("the listing", |state| {
        state["buffer"]["name"] == "templates/"
    });
    assert!(
        rows(&mut app).iter().any(|row| row.ends_with("  main.cpp")),
        "{:?}",
        rows(&mut app)
    );
}

/// The keys that type `text` in a prompt.
fn typed(text: &str) -> String {
    let keys: Vec<String> = (text.chars())
        .map(|c| {
            if c == ' ' {
                "SPC".to_owned()
            } else {
                c.to_string()
            }
        })
        .collect();
    keys.join(" ")
}

fn float(state: &Value) -> &Value {
    &state["float"]
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_test_streams_into_its_float_and_t_runs_it_again() {
    let scratch = Scratch::new("jejeje-test");
    let je = super::harness::bin(env!("CARGO_BIN_EXE_fake-je"));
    let solution = scratch.write("contest/a/main.sh", b"read n\necho $((n * 2))\n");
    scratch.write("contest/a/test/1.in", b"2\n");
    scratch.write("contest/a/test/1.out", b"4\n");
    scratch.write("contest/a/test/2.in", b"3\n");
    scratch.write("contest/a/test/2.out", b"7\n");
    let config = scratch.write(
        "config.toml",
        format!(
            "[jejeje]\nje = \"{}\"\n[jejeje.run.sh]\nrun = [\"/bin/sh\", \"{{file}}\"]\n",
            je.display()
        )
        .as_bytes(),
    );
    let mut app = App::start_with_file_config_and_env(&solution, scratch.path(), &config, &[]);
    app.wait_until_ready();
    app.wait_for("je found", je_found);

    // The menu's `t`: the float shows `*jejeje*`, and the echo area how many passed.
    app.send_keys("C-c j t");
    let state = app.wait_for("one of two passed", |state| state["echo"] == "1 / 2 passed");
    assert_eq!(
        float(&state),
        &json!({ "buffer": "*jejeje*", "shown": true })
    );
    assert_eq!(state["buffer"]["name"], "main.sh", "the window beneath");
    assert!(
        !state.to_string().contains("Expected"),
        "no float text in the state"
    );

    // `t` in the float: the test again, which passes now.
    scratch.write("contest/a/test/2.out", b"6\n");
    app.send_keys("t");
    app.wait_for("both passed", |state| {
        state["echo"] == "✓ All 2 tests passed!"
    });
    assert_eq!(float(&app.state())["shown"], true);

    // With `C-u`, the run command typed in place of the file's.
    app.send_keys("q");
    assert_eq!(float(&app.state()), &Value::Null);
    app.send_keys("C-u C-c j t");
    app.wait_for("the run command's prompt", |state| {
        state["prompts"].as_array().is_some_and(|p| !p.is_empty())
    });
    app.send_keys(&format!("{} RET", typed("/bin/echo 4")));
    app.wait_for("one of two passed again", |state| {
        state["echo"] == "1 / 2 passed"
    });

    // A run that hangs is stopped, with what it started, by the next one.
    scratch.write("contest/a/fake-je.txt", b"hang\n");
    app.send_keys("t");
    let pid_file = scratch.path().join("contest/a/fake-je.pid");
    app.wait_for("the hung run's child", |_| pid_file.is_file());
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("the child's id")
        .trim()
        .parse()
        .expect("a process id");
    assert!(super::harness::process_exists(pid));
    std::fs::remove_file(scratch.path().join("contest/a/fake-je.txt")).expect("no hang");
    app.send_keys("t");
    app.wait_for("the last run's end", |state| {
        state["echo"] == "1 / 2 passed"
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while super::harness::process_exists(pid) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        !super::harness::process_exists(pid),
        "the hung run's child still runs"
    );

    // `je info` in the same float.
    app.send_keys("q C-c j i");
    app.wait_for("the info", |state| {
        float(state) == &json!({ "buffer": "*jejeje*", "shown": true })
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_test_that_floods_its_output_keeps_the_app_answering() {
    let scratch = Scratch::new("jejeje-flood");
    let je = super::harness::bin(env!("CARGO_BIN_EXE_fake-je"));
    let solution = scratch.write("contest/a/main.sh", b"read n\necho $n\n");
    scratch.write("contest/a/test/1.in", b"2\n");
    scratch.write("contest/a/test/1.out", b"2\n");
    // 8 MiB of lines before the samples: 1 MiB of it shows.
    scratch.write("contest/a/fake-je.txt", b"flood 8388608\n");
    let config = scratch.write(
        "config.toml",
        format!(
            "[jejeje]\nje = \"{}\"\n[jejeje.run.sh]\nrun = [\"/bin/sh\", \"{{file}}\"]\n",
            je.display()
        )
        .as_bytes(),
    );
    let mut app = App::start_with_file_config_and_env(&solution, scratch.path(), &config, &[]);
    app.wait_until_ready();
    app.wait_for("je found", je_found);
    let started = std::time::Instant::now();
    app.send_keys("C-c j t");
    app.wait_for("the summary past the flood", |state| {
        state["echo"] == "✓ All 1 tests passed!"
    });
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(10), "{took:?}");
    // The float scrolls while it holds a MiB.
    app.send_keys("C-v M-v");
    assert_eq!(float(&app.state())["shown"], true);
}

/// The label of the prompt open, if one is.
fn prompt_label(state: &Value) -> Option<&str> {
    state["prompts"][0]["prompt"].as_str()
}

/// Whether the contest's prompt is open with the rows `je contests` gave, or none.
fn contests_listed(state: &Value) -> bool {
    prompt_label(state).is_some_and(|label| label.starts_with("Contest:"))
        && state["prompts"][0]["completion"]["pending"] == json!(false)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn prepare_reads_the_judge_then_a_listed_contest_else_text() {
    let scratch = Scratch::new("jejeje-prepare");
    let je = super::harness::bin(env!("CARGO_BIN_EXE_fake-je"));
    let notes = scratch.write("contests/notes.txt", b"contests\n");
    let config = scratch.write(
        "config.toml",
        format!("[jejeje]\nje = \"{}\"\n", je.display()).as_bytes(),
    );
    let mut app = App::start_with_file_config_and_env(&notes, scratch.path(), &config, &[]);
    app.wait_until_ready();
    app.wait_for("je found", je_found);

    // The four judges, in jejeje.el's order.
    app.send_keys("C-c j p");
    let state = app.wait_for("the judge's prompt", |state| {
        prompt_label(state).is_some_and(|label| label.starts_with("Judge:"))
    });
    assert_eq!(
        state["prompts"][0]["completion"]["rows"],
        json!(["atcoder", "codeforces", "yukicoder", "aoj"])
    );

    // The contest's prompt opens at once, its rows on their way, and then holds the contests
    // `je contests` listed, in its order, with no key after the judge.
    app.send_keys("RET");
    let state = app.wait_for("the contests listed", contests_listed);
    assert_eq!(
        state["prompts"][0]["completion"]["rows"],
        json!([
            "Fake Beginner Contest 302  [fake302]",
            "Fake Regular Contest (Div. 1) 301  [fake301]",
            "Fake Beginner Contest 300  [fake300]"
        ])
    );
    // A word of a name picks its contest; je prepare is given its address.
    app.send_keys(&format!("{} RET", typed("regular")));
    let state = app.wait_for("the contest prepared", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("Prepared "))
    });
    assert!(
        state["echo"]
            .as_str()
            .unwrap()
            .starts_with("Prepared https://atcoder.jp/contests/fake301 in "),
        "{}",
        state["echo"]
    );
    assert_eq!(float(&state), &Value::Null, "nothing shows when it is done");
    assert!(
        scratch
            .path()
            .join("contests/fake301/a/test/1.in")
            .is_file()
    );

    // A judge whose contests cannot be listed: what to prepare is typed in the same prompt,
    // and a failure shows what je wrote in the float.
    app.send_keys("C-c j p");
    app.wait_for("the judge's prompt again", |state| {
        prompt_label(state).is_some_and(|label| label.starts_with("Judge:"))
    });
    app.send_keys(&format!("{} RET", typed("aoj")));
    let state = app.wait_for("the contest's prompt with no rows", contests_listed);
    assert_eq!(state["prompts"][0]["completion"]["rows"], json!([]));
    assert!(
        state["prompts"][0]["message"]
            .as_str()
            .is_some_and(|said| said.ends_with(": type what to prepare")),
        "{}",
        state["prompts"][0]["message"]
    );
    app.send_keys(&format!("{} RET", typed("broken")));
    let state = app.wait_for("the failure", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("je prepare failed"))
    });
    assert_eq!(
        state["echo"],
        "je prepare failed (exit status 1): Error: Failed to resolve contest query"
    );
    assert_eq!(
        float(&state),
        &json!({ "buffer": "*jejeje*", "shown": true })
    );
}
