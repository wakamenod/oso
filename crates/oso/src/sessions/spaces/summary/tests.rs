//! Naming a space with `claude` (ADR 0159, step 2): the command line gives no tool, no
//! permission option and no description; the answer is read from `structured_output` or
//! `result`, each name kept only if it holds; and a run against stand-in `claude`s takes the
//! description on its input, and is refused when it fails, says too much or takes too long.
//!
//! Must not depend on: `app` or a real `claude`; the stand-ins are shell scripts.

use super::{Named, answer, arguments, input};

#[test]
fn the_command_line_gives_no_tool_no_permission_and_no_description() {
    let args: Vec<String> = arguments()
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    for wanted in [
        "--print",
        "--safe-mode",
        "--tools=",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--output-format=json",
        "--model=haiku",
    ] {
        assert!(args.iter().any(|arg| arg == wanted), "{wanted}: {args:?}");
    }
    for refused in [
        "--permission",
        "--dangerously",
        "--allowed",
        "--bare",
        "--add-dir",
    ] {
        assert!(!args.iter().any(|arg| arg.starts_with(refused)), "{args:?}");
    }
    assert!(
        args.iter().all(|arg| arg.starts_with("--")),
        "options alone"
    );
    let given = String::from_utf8(input("Fix\nthe login")).unwrap();
    assert!(given.contains("===\nFix the login\n===\n"), "{given}");
}

#[test]
fn an_answer_gives_the_names_that_hold() {
    let display = " ログイン\u{202e} 修正 ";
    let structured = serde_json::json!({
        "type": "result",
        "is_error": false,
        "result": "ignored",
        "structured_output": { "display_name": display, "slug": "login-fix" },
    })
    .to_string();
    let structured = structured.as_bytes();
    assert_eq!(
        answer(structured),
        Ok(Named {
            display: Some("ログイン 修正".into()),
            slug: Some("login-fix".into()),
        })
    );
    let in_result = br#"{"is_error":false,"result":"{\"display_name\":\"Fix\",\"slug\":\"fix\"}"}"#;
    assert_eq!(
        answer(in_result),
        Ok(Named {
            display: Some("Fix".into()),
            slug: Some("fix".into()),
        })
    );
    // A slug is taken as it is or not at all: nothing makes one of what is not.
    for slug in ["../../x", "Fix", "ログイン", "fix--it", "-fix", "123", ""] {
        let text = format!(
            r#"{{"structured_output":{{"display_name":"Fix","slug":{}}}}}"#,
            serde_json::json!(slug)
        );
        let named = answer(text.as_bytes()).unwrap();
        assert_eq!(named.slug, None, "{slug}");
        assert_eq!(named.display.as_deref(), Some("Fix"));
    }
    let long = "a".repeat(49);
    let text = format!(r#"{{"structured_output":{{"display_name":"","slug":"{long}"}}}}"#);
    assert!(answer(text.as_bytes()).is_err(), "no name holds");
    assert!(answer(b"not json").is_err());
    assert!(answer(br#"{"is_error":true,"result":"{\"slug\":\"x\"}"}"#).is_err());
    assert!(answer(br#"{"result":"no json here"}"#).is_err());
}

/// Runs against stand-in `claude`s, shell scripts.
#[cfg(unix)]
mod runs {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use super::super::{Ask, DIRECTORY, Named, run_within};

    /// The limit of a run whose limit is not what is looked at. The stand-in is a script
    /// written just before, whose first start, and its commands', a loaded machine can take
    /// seconds over, as macOS checks the new executable; 10 s was once not enough.
    const ROOM: Duration = Duration::from_secs(60);

    /// The limit of a run that is to pass it.
    const SHORT: Duration = Duration::from_millis(500);

    /// What a run past [`SHORT`] says: its limit in whole seconds.
    fn late() -> Result<Named, String> {
        Err(format!("no answer in {} s", SHORT.as_secs()))
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "oso-naming-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// A stand-in `claude` that runs `body`, executable.
        fn claude(&self, body: &str) -> PathBuf {
            use std::os::unix::fs::PermissionsExt;
            let path = self.0.join("claude");
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        fn ask(&self, claude: PathBuf) -> Ask {
            let state = self.0.join("state");
            Ask {
                description: "Fix the login".into(),
                terminal: crate::terminal::shell::Settings {
                    shell: Some(PathBuf::from("/bin/sh")),
                    login: false,
                    ..Default::default()
                },
                claude: Some(claude),
                session_env: Vec::new(),
                state: oso_platform::privacy::PrivateDir::open(state)
                    .unwrap()
                    .path()
                    .to_path_buf(),
                space: "0123456789abcdef0123456789abcdef".into(),
                running: Default::default(),
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_stand_in_claude_gets_the_description_on_its_input_in_an_empty_directory() {
        let scratch = Scratch::new("ok");
        let body = format!(
            "pwd -P > '{dir}/cwd'; printf '%s\\n' \"$@\" > '{dir}/args'; cat > '{dir}/in'\n\
             printf '{{\"structured_output\":{{\"display_name\":\"Login fix\",\"slug\":\"login-fix\"}}}}'",
            dir = scratch.0.display()
        );
        let ask = scratch.ask(scratch.claude(&body));
        let named = run_within(&ask, ROOM).unwrap();
        assert_eq!(named.slug.as_deref(), Some("login-fix"));
        let given = std::fs::read_to_string(scratch.0.join("in")).unwrap();
        assert!(given.contains("Fix the login"), "{given}");
        let args = std::fs::read_to_string(scratch.0.join("args")).unwrap();
        assert!(!args.contains("Fix the login"), "{args}");
        let cwd = std::fs::read_to_string(scratch.0.join("cwd")).unwrap();
        let parent = std::fs::canonicalize(ask.state.join(DIRECTORY)).unwrap();
        assert_eq!(Path::new(cwd.trim()), parent.join(&ask.space));
        assert!(
            !parent.join(&ask.space).exists(),
            "it goes once the run ended"
        );
    }

    #[test]
    fn a_failed_long_or_slow_claude_gives_no_names() {
        let scratch = Scratch::new("bad");
        let failed = scratch.ask(scratch.claude("cat > /dev/null; exit 1"));
        assert_eq!(
            run_within(&failed, ROOM),
            Err("claude did not answer".into())
        );
        let long = scratch.ask(scratch.claude("cat > /dev/null; head -c 70000 /dev/zero"));
        assert_eq!(
            run_within(&long, ROOM),
            Err("its answer was too long".into())
        );
        let slow = scratch.ask(scratch.claude("cat > /dev/null; sleep 30 & wait"));
        let started = Instant::now();
        assert_eq!(run_within(&slow, SHORT), late());
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "killed at its limit"
        );
        // A directory there already, where a file could be a setting `claude` reads: not used.
        let there = slow.state.join(DIRECTORY).join(&slow.space);
        std::fs::create_dir(&there).unwrap();
        std::fs::write(there.join("CLAUDE.md"), "x").unwrap();
        assert_eq!(
            run_within(&slow, SHORT),
            Err("its directory is there already".into())
        );
    }

    /// Whether process `pid` is still there, by `kill -0`.
    fn alive(pid: &str) -> bool {
        use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
        let kill = Executable::absolute("/bin/kill").unwrap();
        let args = ["-0".into(), pid.into()];
        let mut child = spawn(&Spawn {
            executable: &kill,
            args: &args,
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
        child.wait().unwrap().success()
    }

    #[test]
    fn what_claude_started_is_killed_with_it_and_an_exit_stops_it_at_once() {
        let scratch = Scratch::new("group");
        // Renamed into place, so that a `pid` there is whole.
        let body = format!(
            "sleep 30 & echo $! > '{d}/pid.new'; mv '{d}/pid.new' '{d}/pid'; cat > /dev/null; wait",
            d = scratch.0.display()
        );
        let ask = scratch.ask(scratch.claude(&body));
        let running = std::sync::Arc::clone(&ask.running);
        let run = std::thread::spawn(move || run_within(&ask, SHORT));
        // `wait` looks at the run's child under this lock, so holding it from when the child is
        // stored until the stand-in has started its own keeps the limit from killing the run
        // first: a script's first start can take seconds on a loaded macOS, which checks a new
        // executable.
        let held = loop {
            let held = running.lock().unwrap();
            if held.started() {
                break held;
            }
            drop(held);
            if run.is_finished() {
                panic!("the run ended before its child was seen: {:?}", run.join());
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let deadline = Instant::now() + Duration::from_secs(60);
        while !scratch.0.join("pid").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            scratch.0.join("pid").exists(),
            "the stand-in never started its child"
        );
        drop(held);
        assert_eq!(run.join().unwrap(), late());
        let pid = std::fs::read_to_string(scratch.0.join("pid")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while alive(pid.trim()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive(pid.trim()), "its child outlived it");

        // An exit stops a run at once, whatever its limit.
        let ask = scratch.ask(scratch.claude("cat > /dev/null; exec sleep 30"));
        let running = std::sync::Arc::clone(&ask.running);
        let started = Instant::now();
        let run = std::thread::spawn(move || run_within(&ask, Duration::from_secs(20)));
        while !running.lock().unwrap().started() {
            if run.is_finished() {
                panic!("the run ended before its child was seen: {:?}", run.join());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        crate::sessions::oneshot::stop(&running);
        assert_eq!(run.join().unwrap(), Err("oso stopped it".into()));
        assert!(started.elapsed() < Duration::from_secs(5));

        // A stop before the run starts holds: no `claude` starts.
        let ask =
            scratch.ask(scratch.claude(&format!("touch '{d}/started'", d = scratch.0.display())));
        crate::sessions::oneshot::stop(&ask.running);
        assert_eq!(run_within(&ask, ROOM), Err("oso stopped it".into()));
        assert!(!scratch.0.join("started").exists(), "nothing started");
    }
}
