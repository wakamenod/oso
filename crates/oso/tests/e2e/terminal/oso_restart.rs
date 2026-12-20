//! Terminals over `oso-restart` (ADR 0133, step 2): the instance going starts its own binary
//! with one end of a socket pair, and the shell goes on in the new instance, the same process
//! with its screen; terminals past what a restart carries go without their oldest lines, and
//! that is said; a password prompt holds the restart; a new instance that ends before it
//! speaks, or an exit refused once the new one holds everything, leaves the terminals with the
//! instance going, reading again, and the new one closes.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::time::{Duration, Instant};

use super::super::harness::{App, Scratch, sockets};
use super::{CONFIG, open_terminal, rows, shows_row, start, type_line, wait_for_row};

/// Starts an instance whose restart stops short at `point` (a dev build's hook).
fn start_failing_at(test: &str, point: &str) -> (Scratch, App) {
    let scratch = Scratch::new(test);
    let config = scratch.write("config.toml", CONFIG.as_bytes());
    let set = [("OSO_DEV_RESTART_FAIL", std::ffi::OsStr::new(point))];
    let mut app = App::start_with_config_and_env(scratch.path(), &config, &set);
    app.wait_until_ready();
    (scratch, app)
}

/// The shell's process id, as `echo pid=$$` printed it: on a row of its own, or after a prompt,
/// as a shell that reads lines (dash) prints what typed-ahead input printed.
fn shell_pid(app: &mut App) -> String {
    type_line(app, "echo pid=$$");
    let state = app.wait_for("the shell's pid", |state| {
        rows(state).iter().any(|row| printed_pid(row).is_some())
    });
    rows(&state)
        .iter()
        .find_map(|row| printed_pid(row))
        .expect("a pid")
}

/// The pid `row` shows `echo pid=$$` printed, not the command typed.
fn printed_pid(row: &str) -> Option<String> {
    let printed = row.rsplit("$ ").next().unwrap_or(row);
    let pid = printed.strip_prefix("pid=")?;
    (!pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit())).then(|| pid.to_owned())
}

/// Runs `oso-restart` in `app`, and returns the sockets there were before.
fn restart(app: &mut App) -> Vec<u32> {
    let before = sockets();
    app.run_command("oso-restart", None)
        .expect("oso-restart runs");
    before
}

/// Waits until `app`'s echo area says `wanted`.
fn wait_for_echo(app: &mut App, wanted: &str) {
    app.wait_for(wanted, |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains(wanted))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_shell_goes_on_in_the_instance_oso_restart_starts() {
    let (_scratch, mut old) = start("oso-restart-shell");
    open_terminal(&mut old);
    type_line(&mut old, "KEPT=kept-across");
    let pid = shell_pid(&mut old);
    let before = restart(&mut old);
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    new.wait_for("the screen from before", |state| {
        shows_row(state, &format!("pid={pid}"))
    });
    // The same shell, with what it was told before, reads on.
    type_line(&mut new, "echo $KEPT-$$");
    wait_for_row(&mut new, &format!("kept-across-{pid}"));
}

/// Fills a scrollback of 10,000 lines with the widest cells, which take 8 bytes each in the
/// terminal's state: some 3 MB.
const FILL: &str = r#"awk 'BEGIN {
  wide = "\347\253\257"
  for (i = 0; i < 4; i++) wide = wide wide
  for (n = 0; n < 11000; n++) printf "\033[44m%s%07d\033[0m\n", wide, n
}'
"#;

/// The rows of the terminal opened last.
fn last_rows(state: &serde_json::Value) -> Vec<String> {
    (state["terminals"].as_array().and_then(|all| all.last())).map_or_else(Vec::new, rows_of)
}

/// The rows of `terminal`, one of the state's.
fn rows_of(terminal: &serde_json::Value) -> Vec<String> {
    (terminal["rows"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().map(str::to_owned))
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn terminals_past_what_a_restart_carries_go_without_their_oldest_lines() {
    // About 1 MB for each terminal that does not fit; a person's restart has 64 MiB.
    let room = [("OSO_DEV_CARRIED_ROOM", std::ffi::OsStr::new("4194304"))];
    let scratch = Scratch::new("oso-restart-too-much");
    let config = CONFIG.replace("scrollback = 100", "scrollback = 10000");
    let config = scratch.write("config.toml", config.as_bytes());
    let fill = scratch.write("fill.sh", FILL.as_bytes());
    let mut old = App::start_with_config_and_env(scratch.path(), &config, &room);
    old.wait_until_ready();
    // A small one, which keeps everything, then three that do not fit.
    open_terminal(&mut old);
    for count in 2..=4 {
        old.run_command("terminal", Some(4))
            .expect("another terminal");
        old.wait_for("another shell", |state| {
            (state["terminals"].as_array()).is_some_and(|all| all.len() == count)
                && last_rows(state).iter().any(|row| !row.is_empty())
        });
        type_line(&mut old, &format!("sh {}; echo pid=$$", fill.display()));
        old.wait_for("the terminal filled", |state| {
            last_rows(state)
                .iter()
                .any(|row| printed_pid(row).is_some())
        });
    }
    let pid = (last_rows(&old.state()).iter())
        .find_map(|row| printed_pid(row))
        .expect("a pid");
    let before = restart(&mut old);
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    wait_for_echo(
        &mut new,
        "oso-restart: dropped the oldest lines of 3 terminals to fit: ",
    );
    // The newest lines are there, and the same shell reads on. Each terminal comes back on a
    // thread of its own, its rows and its history at once.
    let state = new.wait_for("the newest lines of all three", |state| {
        (1..=3)
            .all(|at| (rows_of(&state["terminals"][at]).iter()).any(|row| row.ends_with("0010999")))
    });
    let history = |at: usize| state["terminals"][at]["history"].as_u64().unwrap_or(0);
    for at in 1..=3 {
        assert!((1_500..8_000).contains(&history(at)), "{}", history(at));
    }
    type_line(&mut new, "echo on-$$");
    new.wait_for("the shell reading on", |state| {
        let wanted = format!("on-{pid}");
        last_rows(state).iter().any(|row| row.ends_with(&wanted))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_password_prompt_holds_oso_restart() {
    let (_scratch, mut old) = start("oso-restart-password");
    open_terminal(&mut old);
    type_line(&mut old, "stty -echo; read x; stty echo; echo pw-done");
    old.wait_for("the password prompt", |state| {
        super::terminal(state)["echo_off"] == true
    });
    let before = restart(&mut old);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(sockets().len(), before.len(), "no instance starts");
    type_line(&mut old, "secret");
    wait_for_row(&mut old, "pw-done");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_new_instance_that_ends_before_it_speaks_leaves_the_terminal_here() {
    let (_scratch, mut old) = start_failing_at("oso-restart-hello", "hello");
    open_terminal(&mut old);
    let pid = shell_pid(&mut old);
    restart(&mut old);
    wait_for_echo(&mut old, "everything stays here");
    type_line(&mut old, "echo still-$$");
    wait_for_row(&mut old, &format!("still-{pid}"));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_exit_refused_tells_the_new_instance_to_stay_out_and_it_closes() {
    let (_scratch, mut old) = start_failing_at("oso-restart-exit", "exit");
    open_terminal(&mut old);
    let pid = shell_pid(&mut old);
    let before = restart(&mut old);
    let mut new = App::started_by_a_restart(&before);
    wait_for_echo(&mut old, "everything stays here");
    let since = Instant::now();
    while !new.exited() {
        assert!(
            since.elapsed() < Duration::from_secs(20),
            "the new instance did not close"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    // The terminal reads again here, the same shell.
    type_line(&mut old, "echo here-$$");
    wait_for_row(&mut old, &format!("here-{pid}"));
}
