//! Tests of a shell command's thread (ADR 0261), with the system's `/bin/sh`.
//!
//! Must not depend on: the UI thread or the editor; it runs real commands with `/bin/sh`.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{
    Control, MAX_PIECE, MAX_SYNC_OUTPUT, Program, Shared, ShellEvent, Start, TestTool, What,
    recipe_args, run,
};
use crate::app::runs::Step;
use crate::app::runs::built::Builds;
use crate::app::runs::program::Python;
use crate::app::shell_command::text::End;
use crate::git::TrustedRoot;
use crate::terminal::shell;

#[path = "dune_tests.rs"]
mod dune;
#[path = "quit_tests.rs"]
mod quit;
#[path = "wrote_tests.rs"]
mod wrote;

fn step(program: &'static str, words: &[&str]) -> Box<Step> {
    let words = words.iter().map(|word| (*word).to_owned()).collect();
    Box::new(Step { program, words })
}

fn start(command: &str, streamed: bool) -> Start {
    Start {
        run: 7,
        what: What::Shell(command.to_owned()),
        directory: std::env::temp_dir().canonicalize().unwrap(),
        project: None,
        settings: shell::Settings {
            shell: Some(PathBuf::from("/bin/sh")),
            ..shell::Settings::default()
        },
        streamed,
        read: false,
    }
}

/// Runs `start` with `control` sent after `after`, if any: the output, how it ended, and how
/// many pieces and ticks came.
fn ran(start: &Start, control: Option<(Duration, Control)>) -> (String, End, usize, usize) {
    let (sent, events) = mpsc::channel();
    let (controls, taken) = mpsc::channel();
    let shared = Shared::default();
    std::thread::scope(|scope| {
        let shared = &shared;
        scope.spawn(move || run(start, &taken, shared, &|event| sent.send(event).is_ok()));
        if let Some((after, control)) = control {
            std::thread::sleep(after);
            controls.send(control).unwrap();
        }
        let (mut text, mut pieces, mut ticks) = (String::new(), 0, 0);
        loop {
            match events
                .recv_timeout(Duration::from_secs(20))
                .expect("an event")
            {
                ShellEvent::Output { run, text: piece } => {
                    assert_eq!(run, 7);
                    assert!(piece.text.len() <= MAX_PIECE);
                    text.push_str(&piece.text);
                    pieces += 1;
                    shared
                        .in_flight
                        .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                }
                ShellEvent::Tick { .. } => ticks += 1,
                ShellEvent::Ended {
                    run,
                    end,
                    text: rest,
                    ..
                } => {
                    assert_eq!(run, 7);
                    text.push_str(&rest.text);
                    break (text, end, pieces, ticks);
                }
            }
        }
    })
}

#[test]
fn standard_error_joins_standard_output_and_the_exit_code_is_told() {
    let (text, end, pieces, _) = ran(&start("echo out; echo err >&2; exit 3", false), None);
    assert_eq!(text, "out\nerr\n");
    assert_eq!(end, End::Code(3));
    assert_eq!(pieces, 0, "M-!'s output comes whole at its end");
}

#[test]
fn it_runs_in_its_directory_with_no_terminal_and_no_input() {
    let start = start("pwd; echo \"$TERM\"; cat; echo \"read $?\"; tty", false);
    let (text, end, _, _) = ran(&start, None);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], start.directory.to_str().unwrap());
    assert_eq!(lines[1], "dumb");
    assert_eq!(lines[2], "read 0");
    assert_eq!(lines[3], "not a tty");
    assert_eq!(end, End::Code(1));
}

#[test]
fn m_and_streams_its_output_in_pieces() {
    let (text, end, pieces, ticks) = ran(&start("echo a; sleep 0.2; echo b", true), None);
    assert_eq!(text, "a\nb\n");
    assert_eq!(end, End::Code(0));
    assert!(pieces >= 1);
    assert_eq!(ticks, 0, "only M-! counts the seconds");
}

#[test]
fn a_stop_ends_the_group_and_says_so() {
    let begun = Instant::now();
    let control = Some((Duration::from_millis(300), Control::Stop));
    let (_, end, _, _) = ran(&start("sleep 30 & sleep 30", false), control);
    assert_eq!(end, End::Stopped);
    assert!(begun.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_program_left_in_the_background_does_not_hold_the_end() {
    let begun = Instant::now();
    let (text, end, _, _) = ran(&start("sleep 5 & echo done", false), None);
    assert_eq!(text, "done\n");
    assert_eq!(end, End::Code(0));
    assert!(begun.elapsed() < Duration::from_secs(4));
}

#[test]
fn m_bang_s_output_past_its_limit_stops_it_and_keeps_the_start() {
    let (text, end, _, _) = ran(&start("yes", false), None);
    assert_eq!(end, End::Cut);
    let kept = text.len();
    assert!(kept <= MAX_SYNC_OUTPUT + 2, "{kept}");
    assert!(kept >= MAX_SYNC_OUTPUT - 2, "{kept}");
    assert!(text.starts_with("y\ny\n"));
}

#[test]
fn a_shell_that_cannot_start_says_why() {
    let mut start = start("true", false);
    start.directory = PathBuf::from("/no/such/directory/here");
    let (_, end, _, _) = ran(&start, None);
    assert!(matches!(end, End::Failed(_)), "{end:?}");
}

#[test]
fn a_recipe_is_an_argument_of_just_s_with_no_shell_between() {
    assert_eq!(
        recipe_args(Path::new("/p/my $(file)"), "build"),
        ["--justfile", "/p/my $(file)", "build"]
    );
}

/// The project's root is another directory than the one trusted: `just` is not even looked for.
#[test]
fn a_recipe_does_not_run_in_a_root_that_was_replaced() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let root = base.join(format!("oso-recipe-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let trust = TrustedRoot::for_tests(root.clone());
    std::fs::remove_dir(&root).unwrap();
    let start = Start {
        what: What::Recipe {
            name: "build".to_owned(),
            file: root.join("justfile"),
            trust,
        },
        directory: base,
        ..start("", true)
    };
    let (text, end, _, _) = ran(&start, None);
    assert_eq!(text, "");
    assert!(
        matches!(&end, End::Failed(why) if why.contains("no longer the directory")),
        "{end:?}"
    );
}

/// A command that a project's file offers: its words go as they are, with no shell, and it does not
/// run once the trust was taken back.
#[test]
fn a_named_program_gets_its_words_with_no_shell_and_only_while_trusted() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let trust = TrustedRoot::for_tests(base.clone());
    let named = |trust: &TrustedRoot| Start {
        what: What::Named {
            program: Program::Named("echo"),
            words: vec!["$HOME;".to_owned(), "a b".to_owned()],
            tests: None,
            builds: None,
            then: None,
            trust: trust.clone(),
            trusted: Vec::new(),
        },
        directory: base.clone(),
        ..start("", true)
    };
    let (text, end, _, _) = ran(&named(&trust), None);
    assert_eq!((text.as_str(), end), ("$HOME; a b\n", End::Code(0)));
    trust.revoke();
    let (text, end, _, _) = ran(&named(&trust), None);
    assert_eq!(text, "");
    assert!(
        matches!(&end, End::Failed(why) if why.contains("no longer trusted")),
        "{end:?}"
    );
}

/// A run of tests shows the words in its tool's machine form, and is told how the tests did.
#[test]
fn a_run_of_tests_is_read_as_it_is_shown() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let event = r#"{"Action":"output","Package":"ex.com/m/sub","Test":"T","Output":"    s_test.go:6: no\n"}
{"Action":"fail","Package":"ex.com/m/sub","Test":"T"}"#;
    let start = Start {
        what: What::Named {
            program: Program::Named("echo"),
            words: vec![event.to_owned()],
            tests: Some(TestTool::Go {
                at: "/w".into(),
                module: "ex.com/m".into(),
            }),
            builds: None,
            then: None,
            trust: TrustedRoot::for_tests(base.clone()),
            trusted: Vec::new(),
        },
        directory: base,
        read: true,
        ..start("", true)
    };
    let events = std::sync::Mutex::new(Vec::new());
    let (_controls, taken) = mpsc::channel();
    let shared = Shared::default();
    run(&start, &taken, &shared, &|event| {
        events.lock().unwrap().push(event);
        shared.in_flight.store(0, Ordering::SeqCst);
        true
    });
    let mut shown = String::new();
    let mut places = Vec::new();
    let mut told = None;
    for event in events.into_inner().unwrap() {
        let text = match event {
            ShellEvent::Output { text, .. } => text,
            ShellEvent::Ended { text, results, .. } => {
                told = results;
                text
            }
            ShellEvent::Tick { .. } => continue,
        };
        shown.push_str(&text.text);
        places.extend(text.places);
    }
    assert_eq!(shown, "    s_test.go:6: no\n");
    assert_eq!(places[0].directory.as_deref(), Some("/w/sub"));
    assert_eq!(told.unwrap().failed(), 1);
}

/// A project's Python runs by the path of its link, by which it finds its environment, and is checked
/// at the start: one that fails the check does not run, nor another in its place.
#[test]
fn a_project_s_python_starts_by_its_link_and_only_if_it_passes_the_check() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let base = std::env::temp_dir().canonicalize().unwrap();
    let base = base.join(format!("oso-run-python-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (root, bin) = (base.join("w"), base.join("w/.venv/bin"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(root.join(".venv/pyvenv.cfg"), "").unwrap();
    let real = base.join("python3");
    std::fs::write(&real, "#!/bin/sh\necho \"$0 $*\"\n").unwrap();
    symlink(&real, bin.join("python")).unwrap();
    let mode = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    for path in [&base, &root, &root.join(".venv"), &bin, &real] {
        mode(path, 0o755);
    }
    mode(&root.join(".venv/pyvenv.cfg"), 0o644);
    let asked = Start {
        what: What::Named {
            program: Program::Python(Python::Own),
            words: vec!["-m".into(), "pytest".into()],
            tests: None,
            builds: None,
            then: None,
            trust: TrustedRoot::for_tests(root.clone()),
            trusted: Vec::new(),
        },
        directory: root.clone(),
        ..start("", true)
    };
    let (text, end, _, _) = ran(&asked, None);
    let link = bin.join("python");
    assert_eq!(
        (text, end),
        (format!("{} -m pytest\n", link.display()), End::Code(0))
    );
    mode(&real, 0o777);
    let (text, end, _, _) = ran(&asked, None);
    let _ = std::fs::remove_dir_all(&base);
    assert_eq!(text, "");
    assert!(
        matches!(&end, End::Failed(why) if why.contains("others can change it")),
        "{end:?}"
    );
}

/// Cargo's build of a program to be debugged: the lines for programs are read and not shown, and what stands
/// around them is.
#[test]
fn a_build_of_cargo_s_is_read_and_its_machine_lines_are_not_shown() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let written = concat!(
        "warning: unused\n",
        r#"{"reason":"compiler-artifact","target":{"kind":["bin"],"name":"shop"},"executable":"/w/shop","fresh":false}"#,
        "\n{\"reason\":\"build-finished\",\"success\":true}\nFinished"
    );
    let start = Start {
        what: What::Named {
            program: Program::Named("echo"),
            words: vec![written.to_owned()],
            tests: None,
            builds: Some(Builds::ByCargo("CARGO_PROFILE_DEV_DEBUG".to_owned())),
            then: None,
            trust: TrustedRoot::for_tests(base.clone()),
            trusted: Vec::new(),
        },
        directory: base,
        read: true,
        ..start("", true)
    };
    let events = std::sync::Mutex::new(Vec::new());
    let (_controls, taken) = mpsc::channel();
    let shared = Shared::default();
    run(&start, &taken, &shared, &|event| {
        events.lock().unwrap().push(event);
        shared.in_flight.store(0, Ordering::SeqCst);
        true
    });
    let (mut shown, mut told) = (String::new(), Vec::new());
    for event in events.into_inner().unwrap() {
        match event {
            ShellEvent::Output { text, .. } => shown.push_str(&text.text),
            ShellEvent::Ended { text, built, .. } => {
                shown.push_str(&text.text);
                told = built;
            }
            ShellEvent::Tick { .. } => {}
        }
    }
    assert_eq!(shown, "warning: unused\nFinished\n");
    assert_eq!(
        (told.len(), told[0].name.as_str(), told[0].compiled),
        (1, "shop", true)
    );
}

/// The variable of such a build is in its environment, and in no other command's.
#[test]
fn a_build_of_cargo_s_gets_its_variable() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    for (builds, there) in [
        (
            Some(Builds::ByCargo("CARGO_PROFILE_DEV_DEBUG".to_owned())),
            true,
        ),
        (Some(Builds::ByGo), false),
        (None, false),
    ] {
        let start = Start {
            what: What::Named {
                program: Program::Named("env"),
                words: Vec::new(),
                tests: None,
                builds,
                then: None,
                trust: TrustedRoot::for_tests(base.clone()),
                trusted: Vec::new(),
            },
            directory: base.clone(),
            ..start("", true)
        };
        let (text, ..) = ran(&start, None);
        let has = text
            .lines()
            .any(|line| line == "CARGO_PROFILE_DEV_DEBUG=true");
        assert_eq!(has, there, "{text}");
    }
}

/// `swift test` runs the tests in a group of their own and ends them on `SIGINT` alone, as this stand-in does.
/// The same one by another name is asked by `SIGTERM`, and what it started goes on: so the name is what counts.
/// On a busy Mac bash may say that the job may not make the group it leads already, so that start's stderr is dropped.
#[test]
fn a_stop_asks_swift_as_it_ends_its_test_program_and_no_other_program_so() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let base = base.join(format!("oso-run-swift-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (root, went_on) = (base.join("w"), base.join("went-on"));
    std::fs::create_dir_all(&root).unwrap();
    let script = r#"#!/bin/sh
exec /bin/bash -c '
    set -m
    { (sleep "$1"; touch "$2") & } 2> /dev/null
    tests=$!
    set +m
    trap "kill -INT -- -$tests; wait $tests; echo ended them; exit 1" INT
    echo began
    wait $tests
' bash "$@"
"#;
    let stopped = |name: &str, seconds: &str| {
        let program = base.join(name);
        crate::loopback::script::write_linked(&program, script);
        let start = Start {
            what: What::Named {
                program: Program::Own(program.display().to_string()),
                words: vec![seconds.into(), went_on.display().to_string()],
                tests: None,
                builds: None,
                then: None,
                trust: TrustedRoot::for_tests(root.clone()),
                trusted: Vec::new(),
            },
            directory: root.clone(),
            ..start("", true)
        };
        let (controls, taken) = mpsc::channel();
        let shared = Shared::default();
        let told = std::sync::Mutex::new((String::new(), None));
        run(&start, &taken, &shared, &|event| {
            let mut told = told.lock().unwrap();
            shared.in_flight.store(0, Ordering::SeqCst);
            match event {
                ShellEvent::Output { text, .. } => {
                    told.0.push_str(&text.text);
                    if text.text.contains("began") {
                        controls.send(Control::Stop).unwrap();
                    }
                }
                ShellEvent::Ended { text, end, .. } => {
                    told.0.push_str(&text.text);
                    told.1 = Some(end);
                }
                ShellEvent::Tick { .. } => {}
            }
            true
        });
        told.into_inner().unwrap()
    };
    let as_swift = stopped("swift", "60");
    assert_eq!(as_swift, ("began\nended them\n".into(), Some(End::Stopped)));
    assert!(!went_on.exists());
    // What stays ends by itself, soon.
    let as_another = stopped("another", "1");
    assert_eq!(as_another, ("began\n".into(), Some(End::Stopped)));
    let asked = Instant::now();
    while !went_on.exists() && asked.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let stayed = went_on.exists();
    let _ = std::fs::remove_dir_all(&base);
    assert!(stayed, "SIGTERM does not reach the tests' own group");
}

#[test]
fn only_swift_is_stopped_as_swift() {
    use super::is_called;
    let is_swift = |program: &Program| is_called("swift", program);
    for name in ["swift", "/usr/bin/swift"] {
        assert!(is_swift(&Program::Own(name.into())), "{name}");
    }
    assert!(is_swift(&Program::Named("swift")));
    for name in ["swiftly", "/swift/bin/cargo", "swift/", "swift.sh", ""] {
        assert_eq!(is_swift(&Program::Own(name.into())), name == "swift/");
    }
    assert!(!is_swift(&Program::Named("cargo")));
    assert!(!is_swift(&Program::Python(Python::OnPath)));
}

/// A second program runs in the same run, its output after the first's, only if the first ended well.
#[test]
fn a_second_program_runs_only_after_a_good_end_of_the_first() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let base = base.join(format!("oso-run-second-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("w")).unwrap();
    let first = base.join("first");
    crate::loopback::script::write(&first, "#!/bin/sh\necho first\nsleep $2\nexit $1\n");
    let trust = TrustedRoot::for_tests(base.join("w"));
    let asked = |code: &str, seconds: &str| Start {
        what: What::Named {
            program: Program::Own(first.display().to_string()),
            words: vec![code.into(), seconds.into()],
            tests: None,
            builds: None,
            then: Some(step("echo", &["$HOME;", "second"])),
            trust: trust.clone(),
            trusted: Vec::new(),
        },
        directory: base.join("w"),
        ..start("", true)
    };
    let (text, end, _, _) = ran(&asked("0", "0"), None);
    assert_eq!(
        (text.as_str(), end),
        ("first\n$HOME; second\n", End::Code(0))
    );
    let (text, end, _, _) = ran(&asked("3", "0"), None);
    assert_eq!((text.as_str(), end), ("first\n", End::Code(3)));
    // Stopped in the first, nothing follows.
    let stop = Some((Duration::from_millis(300), Control::Stop));
    let (text, end, _, _) = ran(&asked("0", "60"), stop);
    assert!(!text.contains("second"), "{text}");
    assert_eq!(end, End::Stopped);
    // The trust is looked at again before the second.
    let start = asked("0", "2");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_secs(1));
            trust.revoke();
        });
        let (text, end, _, _) = ran(&start, None);
        assert!(!text.contains("second"), "{text}");
        assert!(
            matches!(&end, End::Failed(why) if why.contains("no longer trusted")),
            "{end:?}"
        );
    });
    let _ = std::fs::remove_dir_all(&base);
}

/// A stop reaches the second program as it does the first.
#[test]
fn a_stop_reaches_the_second_program() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let start = Start {
        what: What::Named {
            program: Program::Named("echo"),
            words: vec!["first".into()],
            tests: None,
            builds: None,
            then: Some(step("sleep", &["60"])),
            trust: TrustedRoot::for_tests(base.clone()),
            trusted: Vec::new(),
        },
        directory: base,
        ..start("", true)
    };
    let (controls, taken) = mpsc::channel();
    let shared = Shared::default();
    let ends = std::sync::Mutex::new(None);
    run(&start, &taken, &shared, &|event| {
        shared.in_flight.store(0, Ordering::SeqCst);
        match event {
            ShellEvent::Output { .. } => controls.send(Control::Stop).unwrap(),
            ShellEvent::Ended { end, .. } => *ends.lock().unwrap() = Some(end),
            ShellEvent::Tick { .. } => {}
        }
        true
    });
    assert_eq!(ends.into_inner().unwrap(), Some(End::Stopped));
}
