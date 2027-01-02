//! What a session starts in, once it is ready (ADR 0121, ADR 0165): its terminal, or a native
//! session's `claude -p` with pipes for its stream.
//!
//! Must not depend on: `app` or the UI thread; it runs on the session's start thread.

use std::ffi::OsString;
use std::path::Path;

use oso_core::buffer::BufferId;
use oso_platform::process::{self, Sink, Source, Spawn};
use oso_term::Terminal;

use super::super::driver::Lines;
use super::super::launch::{self, Launch};
use super::super::past;
#[cfg(unix)]
use super::super::stream::host::{Connected, Failed, NoHost};
use super::super::stream::{Out, Stream, leads};
use super::opencode;
use super::{NOT_STARTED, NativeOrder, Runs, SPAWN_WAIT, Started};

/// Claude Code's switch for its `Artifact` tools, which send a page to claude.ai: `claude -p` lists
/// them only with it (measured on CLI 2.1.358). It is not documented: a CLI that does not know it
/// lists none, and nothing in oso waits for them.
const ARTIFACT_VARIABLE: &str = "CLAUDE_CODE_ARTIFACT";

/// `set` with [`ARTIFACT_VARIABLE`], for a native session: as oso's own environment has it, `own`, so
/// that the person's `0` keeps the tools off, else on.
fn with_artifacts(
    mut set: Vec<(String, OsString)>,
    own: Option<OsString>,
) -> Vec<(String, OsString)> {
    set.push((
        ARTIFACT_VARIABLE.to_owned(),
        own.unwrap_or_else(|| "1".into()),
    ));
    set
}

/// A session that runs.
pub(super) struct Run {
    pub(super) buffer: BufferId,
    pub(super) started: Started,
    /// Why it has no host although one was meant, in words for the person (ADR 0312, section 2).
    pub(super) no_host: Option<&'static str>,
}

/// The start thread's look at what gates a native session, done again once a host failed: that
/// may be long after the last.
pub(super) type Gated<'a> = &'a dyn Fn() -> Result<(), String>;

/// Why a session did not start: `e`, or what [`Gated`] says, which says so already.
fn not_started(e: &std::io::Error) -> String {
    let why = e.to_string();
    if why.starts_with(NOT_STARTED) {
        why
    } else {
        format!("{NOT_STARTED}{why}")
    }
}

/// Starts the session as `runs` says: in its terminal, or a native session's `claude -p`.
pub(super) fn start_runs(
    runs: Runs,
    launch: &Launch,
    (directory, project): (&Path, Option<&Path>),
    mut set: Vec<(String, OsString)>,
    brief: Option<String>,
    gated: Gated<'_>,
) -> Result<Run, String> {
    match runs {
        Runs::Terminal(given) => {
            let inherit = launch::inherit(&given.settings.env, &given.env);
            // For the editor that the session opens at the person's key (ADR 0394). No person types at
            // the command line of the shell that starts it, so its keys do not matter.
            match crate::terminal::editor::own(launch.program.path(), &inherit) {
                Ok(editor) => set.extend(editor),
                Err(why) => log::warn!("{why}"),
            }
            let start = oso_term::Start {
                executable: launch.program.clone(),
                args: launch.args.clone(),
                cwd: Some(directory.to_path_buf()),
                project: project.map(Path::to_path_buf),
                inherit,
                set,
                size: given.size,
                scrollback: given.settings.scrollback,
                palette: given.palette,
                // Its name may come from a transcript, its brief and instructions from a person
                // or an agent: none of them reaches the log (ADR 0145).
                args_logged: false,
            };
            let terminal = Terminal::start(start, given.ready)
                .map_err(|e| format!("The session's terminal did not start: {e}"))?;
            // `start` returns before the child is spawned: the session's record has its id from
            // the start, or check 4 and the registry's poll take its `claude` for another's. The
            // UI reads it when it takes the terminal, so that a child reaped meanwhile gives none.
            terminal.wait_started(SPAWN_WAIT);
            Ok(Run {
                buffer: given.buffer,
                started: Started::Terminal(terminal),
                no_host: None,
            })
        }
        Runs::Native(given) if given.opencode.is_some() => {
            opencode::start(launch, (directory, project), &set, brief, (given, gated))
                .map_err(|e| not_started(&e))
        }
        Runs::Native(given) => {
            let set = with_artifacts(set, std::env::var_os(ARTIFACT_VARIABLE));
            start_native(launch, (directory, project), &set, brief, (given, gated))
                .map_err(|e| not_started(&e))
        }
    }
}

/// Starts a native session's `claude -p` (ADR 0165): with the variables `set`, pipes for its
/// stream, in a session of its own, and its first message, `brief`, on its standard input. Once
/// it is spawned, the earlier turns its order asks for are read and handed on first (step 5). It
/// starts through its host (ADR 0312, step 3b); if the host does not start it, it starts as
/// before, and says why.
fn start_native(
    launch: &Launch,
    (directory, project): (&Path, Option<&Path>),
    set: &[(String, OsString)],
    brief: Option<String>,
    (given, gated): (NativeOrder, Gated<'_>),
) -> std::io::Result<Run> {
    let names = launch::inherit(&given.settings.env, &given.env);
    let inherit: Vec<&str> = names.iter().map(String::as_str).collect();
    let set: Vec<(&str, &std::ffi::OsStr)> = (set.iter())
        .map(|(name, value)| (name.as_str(), value.as_os_str()))
        .collect();
    #[cfg(unix)]
    let blob = start_blob(&set, &given, None);
    let mut out = leads::looking(directory, project, given.out);
    #[cfg(unix)]
    let hosted = through_host(
        launch,
        (directory, project),
        (&inherit, &set),
        &blob,
        given.host,
    );
    #[cfg(unix)]
    let (mut out, no_host) = match hosted.or_without(gated)? {
        Ok(connected) => {
            if let Some(ask) = &given.past {
                out(Out::Past(Box::new(past::read(ask, directory))));
            }
            let stream = Stream::through(Lines::Claude, connected, brief.as_deref(), out)?;
            return Ok(Run {
                buffer: given.buffer,
                started: Started::Native(stream),
                no_host: None,
            });
        }
        Err(no_host) => (out, no_host),
    };
    #[cfg(not(unix))]
    let (_, no_host) = (gated, None);
    let child = process::spawn(&Spawn {
        executable: &launch.program,
        args: &launch.args,
        cwd: Some(directory),
        project,
        inherit: &inherit,
        stdin: Source::Piped,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: true,
        set: &set,
        terminal: None,
        pass_fd: None,
        // As a terminal's: its name, brief and instructions never reach the log.
        args_logged: false,
    })?;
    // Its earlier turns go before anything its process says (ADR 0165, step 5).
    if let Some(ask) = &given.past {
        out(Out::Past(Box::new(past::read(ask, directory))));
    }
    let stream = Stream::run(Lines::Claude, child, brief.as_deref(), out)?;
    Ok(Run {
        buffer: given.buffer,
        started: Started::Native(stream),
        no_host,
    })
}

/// What a session's host keeps for the next oso from its start (ADR 0312, step 4a): this oso,
/// and the session as it starts, with what it runs on; for one on opencode, `first`, its first message, too. The app
/// says the rest once it runs.
#[cfg(unix)]
pub(super) fn start_blob(
    set: &[(&str, &std::ffi::OsStr)],
    given: &NativeOrder,
    first: Option<&str>,
) -> Vec<u8> {
    use crate::carry::host_blob::{self, First, HostBlob};
    use crate::carry::natives::NativeResume;
    use crate::sessions::driver::Driver;
    use crate::sessions::driver::opencode::config::Permissions;
    let id = (set.iter())
        .find(|(name, _)| *name == super::super::command::SESSION_VARIABLE)
        .and_then(|(_, id)| id.to_str());
    host_blob::write(&HostBlob {
        oso: Some(std::process::id()),
        resume: id.map(|id| NativeResume {
            id: id.to_owned(),
            mode: given.permission_mode,
            model: given.model.clone(),
            effort: given.effort.map(str::to_owned),
            remote: None,
            driver: (given.opencode.is_some()).then(|| Driver::Opencode.name().into()),
        }),
        own_permissions: (given.opencode.as_ref())
            .is_some_and(|opencode| opencode.permissions == Permissions::Own),
        first: first.map(|first| First::Kept(first.to_owned())),
        ..HostBlob::default()
    })
    .unwrap_or_default()
}

/// What came of a session's start through its host.
#[cfg(unix)]
pub(super) enum Through {
    /// The host started it.
    Host(Box<Connected>),
    /// None was started: none was meant, or why it could not be.
    NoHost(Option<NoHost>),
    /// The host did not start it. What it started meanwhile was told to end, and may still run.
    Failed(Failed),
}

#[cfg(unix)]
impl Through {
    /// The host that started it; else why it has none, in words for the person, `None` if none
    /// was meant.
    ///
    /// # Errors
    ///
    /// The host failed, and what gated the session no longer does: it does not start.
    pub(super) fn or_without(
        self,
        gated: Gated<'_>,
    ) -> std::io::Result<Result<Connected, Option<&'static str>>> {
        Ok(match self {
            Self::Host(connected) => Ok(*connected),
            Self::NoHost(why) => Err(why.map(NoHost::reason)),
            Self::Failed(failed) => {
                log::warn!("the session's host did not start it: {failed}");
                gated().map_err(std::io::Error::other)?;
                Err(Some(failed.why.reason()))
            }
        })
    }
}

/// Has a host start `claude`, while `on`, `[sessions] host`, says to start sessions through
/// their hosts (ADR 0312, step 3b, step 7b).
#[cfg(unix)]
pub(super) fn through_host(
    launch: &Launch,
    (directory, project): (&Path, Option<&Path>),
    (inherit, set): (&[&str], &[(&str, &std::ffi::OsStr)]),
    blob: &[u8],
    on: bool,
) -> Through {
    use super::super::command::SESSION_VARIABLE;
    use super::super::stream::host;
    let host = match host::wanted(on) {
        Ok(Some(host)) => host,
        Ok(None) => return Through::NoHost(None),
        Err(why) => return Through::NoHost(Some(why)),
    };
    let Some(state_dir) = oso_platform::privacy::state_dir() else {
        return Through::NoHost(Some(NoHost::NoStateDir));
    };
    let session = (set.iter()).find(|(name, _)| *name == SESSION_VARIABLE);
    let claude = host::ClaudeStart {
        program: &launch.program,
        args: &launch.args,
        directory,
        project,
        inherit,
        set,
        session: session.and_then(|(_, id)| id.to_str()).unwrap_or_default(),
        state_dir: &state_dir,
        blob,
    };
    match host::connect(&host, &claude) {
        Ok(connected) => Through::Host(Box::new(connected)),
        Err(failed) => Through::Failed(failed),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::{ARTIFACT_VARIABLE, with_artifacts};
    #[cfg(unix)]
    use {
        super::super::connect::Leave,
        super::super::opencode::{Listening, Opencode},
        super::super::{NativeOrder, Runs, line_tests, tests},
        crate::sessions::driver::opencode::config::{Permissions, Tools},
        crate::sessions::identity::Origin,
    };

    /// What `claude` gets for [`ARTIFACT_VARIABLE`] while oso's own environment has `own`.
    fn given(own: Option<&str>) -> Vec<OsString> {
        let set = vec![("OSO_SESSION".to_owned(), OsString::from("a"))];
        let set = with_artifacts(set, own.map(OsString::from));
        assert_eq!(set[0], ("OSO_SESSION".to_owned(), "a".into()));
        (set.into_iter())
            .filter(|(name, _)| name == ARTIFACT_VARIABLE)
            .map(|(_, value)| value)
            .collect()
    }

    #[test]
    fn a_native_session_has_the_artifact_tools_unless_the_person_says_otherwise() {
        assert_eq!(given(None), ["1"]);
        for own in ["0", "1", "false", ""] {
            assert_eq!(given(Some(own)), [own], "the person's own value stays");
        }
    }

    /// What `sh`, started in `claude`'s place as `runs` says, finds in [`ARTIFACT_VARIABLE`].
    #[cfg(unix)]
    fn found_by_the_child(name: &str, runs: Runs) -> String {
        use std::time::{Duration, Instant};

        use oso_platform::process::Executable;

        let dir = std::env::temp_dir().join(format!("oso-runs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = format!(
            "printf %s \"${{{ARTIFACT_VARIABLE}-unset}}\" > \"$0.part\"; mv \"$0.part\" \"$0\""
        );
        let found = dir.join("found");
        let launch = super::Launch {
            program: Executable::absolute("/bin/sh").unwrap(),
            args: vec!["-c".into(), script.into(), found.clone().into()],
        };
        let started =
            super::start_runs(runs, &launch, (&dir, None), Vec::new(), None, &|| Ok(())).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while !found.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let text = std::fs::read_to_string(&found).unwrap();
        drop(started);
        let _ = std::fs::remove_dir_all(&dir);
        text
    }

    /// A native start on opencode, whose socket is not looked at: its line was made before.
    #[cfg(unix)]
    fn on_opencode(permissions: Permissions) -> NativeOrder {
        let Runs::Native(mut given) = line_tests::native_with(Leave::Blocked) else {
            panic!("a native start");
        };
        given.opencode = Some(Box::new(Opencode {
            program: None,
            socket: Listening(std::sync::mpsc::channel().1),
            permissions,
            tools: Tools::of(Origin::Person, false, false),
            conversation: None,
            earlier: false,
        }));
        given
    }

    /// An oso that finds the host before the app said anything knows what runs there, and offers the first message.
    #[cfg(unix)]
    #[test]
    fn a_host_is_told_at_its_start_what_it_runs() {
        use crate::carry::host_blob::{First, driver, read};
        use crate::sessions::driver::Driver;
        let id = "0b0b0b0b-0b0b-4b0b-8b0b-0b0b0b0b0b0b";
        let set = [(
            crate::sessions::command::SESSION_VARIABLE,
            std::ffi::OsStr::new(id),
        )];
        for (permissions, own) in [(Permissions::Ask, false), (Permissions::Own, true)] {
            let bytes = super::start_blob(&set, &on_opencode(permissions), Some("hello"));
            assert_eq!(Driver::of(driver(&bytes).as_ref()), Some(Driver::Opencode));
            let blob = read(&bytes);
            assert_eq!(blob.resume.map(|resume| resume.id).as_deref(), Some(id));
            assert_eq!(blob.oso, Some(std::process::id()));
            assert_eq!(blob.own_permissions, own);
            assert_eq!(blob.first, Some(First::Kept("hello".to_owned())));
        }
        let Runs::Native(claude) = line_tests::native_with(Leave::Blocked) else {
            panic!("a native start");
        };
        assert_eq!(driver(&super::start_blob(&set, &claude, None)), None);
    }

    /// Why a session with `[sessions] host` as `host`, started as `given` says, has no host: here none is
    /// beside the test's own program.
    #[cfg(unix)]
    fn no_host(mut given: NativeOrder, host: bool) -> Option<&'static str> {
        given.host = host;
        let launch = super::Launch {
            program: oso_platform::process::Executable::absolute("/bin/cat").unwrap(),
            args: Vec::new(),
        };
        let dir = std::env::temp_dir();
        let run = super::start_runs(
            Runs::Native(given),
            &launch,
            (&dir, None),
            Vec::new(),
            None,
            &|| Ok(()),
        );
        run.unwrap().no_host
    }

    /// A session meant to have a host says that it has none, whatever it runs on; one that was not says
    /// nothing, as on a system without hosts.
    #[cfg(unix)]
    #[test]
    fn a_session_without_the_host_it_was_to_have_says_why() {
        let claude = || match line_tests::native_with(Leave::Blocked) {
            Runs::Native(given) => given,
            Runs::Terminal(_) => panic!("a native start"),
        };
        let why = cfg!(target_os = "macos").then(|| super::NoHost::Missing.reason());
        assert_eq!(no_host(claude(), true), why);
        assert_eq!(no_host(on_opencode(Permissions::Ask), true), why);
        assert_eq!(no_host(claude(), false), None);
        assert_eq!(no_host(on_opencode(Permissions::Ask), false), None);
    }

    /// What a host's failure says is its reason, and never its error, which may name a path or a variable.
    #[cfg(unix)]
    #[test]
    fn a_host_that_failed_gives_its_reason_and_not_its_error() {
        use super::{Failed, NoHost, Through};
        let error = std::io::Error::other("/a/path: \"NAME\" may not be passed");
        let why = NoHost::NotSpawned;
        let said = Through::Failed(Failed { why, error }).or_without(&|| Ok(()));
        let reason = said.unwrap().unwrap_err().unwrap();
        assert_eq!(
            super::super::without_host(None, reason),
            "This session will not survive an oso crash: its host did not start (the system did \
             not start it)"
        );
    }

    /// Trust taken back while a host was waited for: oso does not start the session itself, and says why
    /// once.
    #[cfg(unix)]
    #[test]
    fn a_session_whose_trust_went_while_its_host_failed_does_not_start() {
        use super::{Failed, NoHost, Through, not_started};
        let failed = || {
            Through::Failed(Failed {
                why: NoHost::Late,
                error: std::io::ErrorKind::TimedOut.into(),
            })
        };
        let why = super::super::still_gated(true, None, None, None).unwrap_err();
        let refused = failed().or_without(&|| Err(why.clone())).unwrap_err();
        assert_eq!(not_started(&refused), why);
        assert_eq!(why.matches(super::NOT_STARTED).count(), 1);
        assert!(matches!(failed().or_without(&|| Ok(())), Ok(Err(Some(_)))));
        let other = not_started(&std::io::Error::other("no room"));
        assert_eq!(other, "The session did not start: no room");
    }

    /// The variable reaches the process of a native session on Claude Code, and no terminal's or opencode's.
    #[cfg(unix)]
    #[test]
    fn only_a_native_sessions_process_on_claude_code_is_given_the_variable() {
        // As oso's own environment has it, if the tests run with it.
        let own = std::env::var(ARTIFACT_VARIABLE).unwrap_or_else(|_| "1".to_owned());
        let native = line_tests::native_with(Leave::Blocked);
        assert_eq!(found_by_the_child("native", native), own);
        let given = on_opencode(Permissions::Ask);
        assert_eq!(found_by_the_child("opencode", Runs::Native(given)), "unset");
        let mut editor = oso_core::editor::Editor::default();
        let buffer = editor.add_terminal_buffer("*claude: test*");
        let terminal = Runs::Terminal(tests::terminal_order(buffer, None));
        assert_eq!(found_by_the_child("terminal", terminal), "unset");
    }
}
