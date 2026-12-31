//! Tests of a call's configuration, of what a stand-in for curl gets, of the look before it, and of the end
//! of each run.
//!
//! Must not depend on: an emulator, or the real curl and `lsof`, which `tests/emulator.rs` has.

use super::super::tests::{StandIn, TOKEN, found};
use super::*;

/// [`super::config`] of [`found`], which listens.
fn config(method: &str, lasts: Lasts) -> String {
    let found = found();
    let wrote = format!("p{}\nf9\nn127.0.0.1:8554\n", std::process::id());
    let reached = Reached::of(&found, Some(0), &wrote).unwrap();
    super::config(&reached, method, lasts)
}

#[test]
fn a_call_goes_to_this_mac_alone_with_the_token() {
    let config = config("getStatus", Lasts::Short(MAX_ANSWER));
    let has = |line: &str| config.lines().any(|of| of == line);
    for line in [
        "url = \"http://127.0.0.1:8554/android.emulation.control.EmulatorController/getStatus\"",
        "noproxy = \"*\"",
        "proto = \"=http\"",
        "max-redirs = 0",
        "http2-prior-knowledge",
        "max-time = 5",
        "max-filesize = 65536",
    ] {
        assert!(has(line), "{line}\n{config}");
    }
    assert!(has(&format!("header = \"authorization: Bearer {TOKEN}\"")));
    assert_eq!(config.matches(TOKEN).count(), 1);
    assert!(config.len() < MAX_CONFIG / 2);
}

#[test]
fn the_pictures_have_no_limit() {
    let config = config("streamScreenshot", Lasts::On);
    assert!(!config.contains("max-time") && !config.contains("max-filesize"));
    assert!(config.contains("connect-timeout = 5\n"));
}

#[test]
fn the_input_is_sent_as_it_comes() {
    let config = config("streamInputEvent", Lasts::Sends);
    assert!(config.contains("request = \"POST\"\nupload-file = \".\"\n"));
    assert!(!config.contains("data-binary") && !config.contains("max-time"));
    assert_eq!(config.matches(TOKEN).count(), 1);
}

#[test]
fn the_token_is_in_the_pipe_alone() {
    let curl = StandIn::new("token", "cat \"$at/answer\"; printf 0 >&2");
    curl.answers(&[&[8, 1]]);
    let answer = curl.curls().call(&found(), "getStatus", &[1, 2, 3]);
    assert_eq!(answer, Ok(vec![8, 1]));
    assert_eq!(curl.read("args"), "-q\n--config\n/dev/fd/3\n");
    assert_eq!(
        curl.read("config"),
        config("getStatus", Lasts::Short(MAX_ANSWER))
    );
    assert_eq!(curl.bytes("asked"), framed(&[1, 2, 3]));
    let variables = curl.read("variables");
    assert!(!variables.contains(TOKEN));
    // What a shell adds, and the base of every process that oso starts.
    let known = [
        "HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "TERM", "PATH", "PWD", "OLDPWD", "SHLVL", "_",
    ];
    for name in variables.lines().filter_map(|line| line.split('=').next()) {
        let base = known.contains(&name) || name.starts_with("LC_") || name.starts_with("__CF");
        assert!(base, "{name}");
    }
}

#[test]
fn an_end_says_why_in_words_of_its_own() {
    let curl = StandIn::new("ends", "");
    let end = |does: &str| {
        curl.does(does);
        curl.curls().call(&found(), "getStatus", &[]).unwrap_err()
    };
    assert_eq!(end("exit 7"), Failure::Nobody);
    assert_eq!(end("exit 28"), Failure::Late);
    assert_eq!(end("printf 16 >&2"), Failure::Refused);
    assert_eq!(end("printf 12 >&2"), Failure::Unknown);
    assert_eq!(
        end("printf '%s' '%header{grpc-status}' >&2"),
        Failure::Ended
    );
    assert_eq!(end("echo what a server says >&2; exit 56"), Failure::Ended);
    assert_eq!(end("printf '\\0\\0\\0\\377\\0'; exit 0"), Failure::Wrong);
    assert_eq!(end("printf '\\0\\0\\0\\0\\5ab'"), Failure::Wrong);
    // One of macOS 11 does not tell the status, and the answer counts.
    curl.does("cat \"$at/answer\"; printf '%s' '%header{grpc-status}' >&2");
    curl.answers(&[&[]]);
    let answer = curl.curls().call(&found(), "getStatus", &[]);
    assert_eq!(answer, Ok(Vec::new()));
    let curls = curl.curls();
    curls.end();
    assert_eq!(
        curls.call(&found(), "getStatus", &[]).unwrap_err(),
        Failure::NoCurl
    );
}

#[test]
fn nobody_is_called_unless_the_emulator_itself_listens_there() {
    let curl = StandIn::new("looks", "exit 7");
    let calls = || curl.curls().call(&found(), "getStatus", &[]).unwrap_err();
    curl.looks("exit 1");
    assert_eq!(calls(), Failure::Nobody);
    for place in ["[::1]:8554", "*:8554"] {
        curl.listens(place);
        assert_eq!(calls(), Failure::Elsewhere);
    }
    let pid = std::process::id();
    let here = format!("printf 'p{pid}\\nn127.0.0.1:8554\\n'");
    for looks in [
        "exit 3".to_owned(),
        "kill -9 $$".into(),
        format!("{here}; exit 1"),
        // More than is read, and what is no text.
        format!("{here}; head -c 5000 /dev/zero"),
        format!("{here}; printf '\\377'"),
    ] {
        curl.looks(&looks);
        assert_eq!(calls(), Failure::Unsure, "{looks}");
    }
    let gone = Executable::absolute("/usr/bin/true").unwrap();
    let mut curls = curl.curls();
    curls.lsof = gone;
    assert_eq!(
        curls.call(&found(), "getStatus", &[]).unwrap_err(),
        Failure::Unsure
    );
    assert!(!curl.has("config"), "curl was not started once");
    curl.listens("127.0.0.1:8554");
    curl.does("exit 28");
    assert_eq!(calls(), Failure::Late);
    assert!(curl.has("config"));
}

#[test]
fn an_lsof_that_hangs_is_ended_by_its_limit_and_by_the_end() {
    let curl = StandIn::new("hangs", "exit 7");
    curl.looks(": > \"$at/running/$$\"; exec sleep 600");
    let mut curls = curl.curls();
    curls.looks = Duration::from_millis(300);
    let calls = |curls: &Curls| curls.call(&found(), "getStatus", &[]).unwrap_err();
    assert_eq!(calls(&curls), Failure::Unsure);
    curl.until_running(0);
    curls.looks = LOOKS * 100;
    let long = curls.clone();
    let waits = std::thread::spawn(move || calls(&long));
    curl.until_running(1);
    drop(curls.at_the_end());
    assert_eq!(waits.join().unwrap(), Failure::Unsure);
    curl.until_running(0);
    assert!(!curl.has("config"));
}

#[test]
fn there_are_three_at_most_and_none_after_the_end() {
    let curl = StandIn::new("most", "exec sleep 600");
    let curls = curl.curls();
    let stream = || curls.stream(&found(), "streamScreenshot", &[]);
    let first = stream().unwrap();
    let second = stream().unwrap();
    let input = curls.input(&found(), "streamInputEvent").unwrap();
    assert_eq!(stream().err(), Some(Failure::NoCurl));
    curl.until_running(3);
    drop(first);
    curl.until_running(2);
    let third = stream().unwrap();
    curl.until_running(3);
    drop(curls.at_the_end());
    curl.until_running(0);
    assert_eq!(stream().err(), Some(Failure::NoCurl));
    drop((second, third, input));
}
