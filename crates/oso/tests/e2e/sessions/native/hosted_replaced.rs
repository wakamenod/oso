//! `oso-restart` with a session whose host's file was replaced, as an install does, so that the
//! new oso cannot attach it (ADR 0312, "The hosts looked at before a restart, as amended"): that
//! session alone is waited for, ended and resumed, and another goes over as it runs.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.
//!
//! - oso and its host run from copies in the flow's runtime directory, which goes last, so that the host's file can be
//!   replaced: by another, put in its place by a rename. Nothing of the build is. The other is
//!   the same program signed ad hoc again under another identifier, as macOS takes a file with
//!   the same code for the one the host started from; that names no certificate.
//! - Each host has a short orphan timeout, as the harness signals none it cannot prove.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

use super::super::super::harness::{App, bin, output_of};
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::{asks, keys};
use super::hosted::{Hosted, echo_says, gone_within};
use super::modes::{modeline, send};
use super::{git_init, in_composer};

/// The fake: run `N` writes its arguments to `run.N` and its process ID to `pid.N`, and answers
/// each message at once with `Answered.`; to one with `hold`, its turn goes on until `go`; to one
/// with `work`, its turn ends with a background task running. `initialize` is refused.
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
n=$(ls "$dir" | grep -c '^run\.')
n=$((n+1))
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$n"
mv "$dir/tmp.$n" "$dir/run.$n"
echo $$ > "$dir/pid.$n"
turns=0
while IFS= read -r line; do
  case "$line" in
    *'"control_request"'*)
      id=$(printf '%s\n' "$line" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
      printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' "$id" ;;
    *'"type":"user"'*)
      turns=$((turns+1))
      printf '%s\n' '{"type":"system","subtype":"init","cwd":"/w","session_id":"s","permissionMode":"default","capabilities":[]}'
      printf '%s\n' "$line" | sed "s/^{/{\"uuid\":\"u$turns\",\"isReplay\":true,/"
      case "$line" in
        *hold*)
          printf '{"type":"assistant","uuid":"h%s","message":{"id":"h%s","content":[{"type":"text","text":"Holding."}]}}\n' "$turns" "$turns"
          while [ -d "$dir" ] && [ ! -f "$dir/go" ]; do sleep 0.1; done ;;
        *work*)
          printf '%s\n' '{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"t1"}]}' ;;
      esac
      printf '{"type":"assistant","uuid":"a%s","message":{"id":"m%s","content":[{"type":"text","text":"Answered."}]}}\n' "$turns" "$turns"
      printf '%s\n' '{"type":"result","subtype":"success","duration_ms":100}'
      echo "$turns" > "$dir/ended.$n" ;;
  esac
done
"#;

/// Runs the host at `path` once, which ends at once with status 2, as nothing starts it: macOS
/// checks a new file as it first runs, which may take longer than oso waits for a host.
fn ran_once(path: &Path) {
    let host = Executable::absolute(path).expect("the host's copy is executable");
    let mut child = spawn(&Spawn {
        executable: &host,
        args: &[],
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
    .expect("the host's copy starts");
    let status = child.wait().expect("the host's copy ends");
    assert_eq!(status.code(), Some(2), "the host's copy had no channel");
}

/// The hosted flow whose oso and host are copies.
pub(super) struct Copied {
    pub(super) hosted: Hosted,
    oso: PathBuf,
}

impl Copied {
    pub(super) fn new(test: &str) -> Self {
        let mut hosted = Hosted::with(test, FAKE);
        let built = bin(env!("CARGO_BIN_EXE_oso"));
        let dir = hosted.flow.runtime.path().join("bin");
        fs::create_dir(&dir).unwrap();
        for name in ["oso", "oso-session-host", "oso-view-helper"] {
            fs::copy(built.with_file_name(name), dir.join(name)).expect("the binaries are built");
        }
        ran_once(&dir.join("oso-session-host"));
        let oso = dir.join("oso");
        hosted.flow.runtime.proven_by(oso.clone());
        Self { hosted, oso }
    }

    pub(super) fn start(&self) -> App {
        let home = self.hosted.flow.scratch.path().join("home");
        let set = [
            ("HOME", home.as_os_str()),
            self.hosted.flow.runtime.variable(),
            ("OSO_DEV_HOST_ORPHAN_MS", OsStr::new("20000")),
        ];
        let (project, config) = (&self.hosted.flow.project, &self.hosted.flow.config);
        let mut app = App::start_copy_with_config_and_env(&self.oso, project, config, &set);
        app.wait_until_ready();
        app
    }

    /// What `start` starts, it starts with no host: the file is not there meanwhile.
    pub(super) fn with_no_host(&self, start: impl FnOnce()) {
        let host = self.oso.with_file_name("oso-session-host");
        let aside = self.oso.with_file_name("aside-host");
        fs::rename(&host, &aside).unwrap();
        start();
        fs::rename(&aside, &host).unwrap();
    }

    /// What `during` starts, it starts with a host that says nothing until it returns, so that its
    /// sessions are still starting. It ends then, and they run without one. Less than oso waits for a
    /// host's word, 15 seconds.
    pub(super) fn with_a_silent_host(&self, during: impl FnOnce()) {
        self.with_no_host(|| {
            let host = self.oso.with_file_name("oso-session-host");
            let go = self.oso.with_file_name("host-goes");
            let script = format!(
                "#!/bin/sh\nwhile [ ! -e '{}' ]; do sleep 0.1; done\n",
                go.display()
            );
            fs::write(&host, script).unwrap();
            fs::set_permissions(&host, fs::Permissions::from_mode(0o700)).unwrap();
            during();
            fs::write(&go, "").unwrap();
        });
    }

    /// Puts another file in the place of the host's, as an install does, once a host runs.
    pub(super) fn replace_the_host(&self) {
        // A session whose host was too slow to start has none: oso runs it itself.
        (self.hosted.flow.runtime).wait_for_hosts("the session's host", |hosts| hosts.len() == 1);
        let host = self.oso.with_file_name("oso-session-host");
        let next = self.oso.with_file_name("next-host");
        fs::copy(&host, &next).unwrap();
        let path = next.to_str().expect("a path in UTF-8");
        let identifier = "oso-session-host-next";
        output_of(
            "codesign",
            &["--force", "--sign", "-", "--identifier", identifier, path],
        )
        .expect("the copy is signed ad hoc");
        ran_once(&next);
        fs::rename(&next, &host).unwrap();
    }

    /// Starts run `n` of the fake, a session in `project`, whose directory is called `name`, and
    /// sends `message`: its process ID.
    pub(super) fn session(
        &self,
        app: &mut App,
        (project, name): (&Path, &str),
        n: u32,
        message: &str,
    ) -> u32 {
        app.open_file(&project.join("notes.md"));
        trust_restricted(app, name);
        app.wait_for("the project trusted", |state| {
            !modeline(state).contains("restricted")
        });
        app.run_command("claude", None).unwrap();
        app.wait_for("the composer", in_composer);
        send(app, message);
        let pid = self.hosted.flow.wait_for_file(&format!("pid.{n}"));
        pid.trim().parse().unwrap()
    }

    /// Waits until run `n` ended `turns` turns, and its session is idle in `app`.
    fn idle(&self, app: &mut App, n: u32, turns: u32) {
        let ended = self.hosted.flow.wait_for_file(&format!("ended.{n}"));
        assert_eq!(ended.trim(), turns.to_string());
        app.wait_for("the session idle", |state| {
            !modeline(state).contains("working")
        });
    }

    /// The id run `n` started with, and the transcript it would have.
    pub(super) fn id(&self, project: &Path, n: u32, message: &str) -> String {
        let run = self.hosted.flow.wait_for_file(&format!("run.{n}"));
        let id = (run.lines())
            .find_map(|line| line.strip_prefix("arg --session-id="))
            .expect("a session id")
            .to_owned();
        let answered = r#"[{"type":"text","text":"Answered."}]"#;
        (self.hosted).transcript_in(project, &id, message, Some(answered));
        id
    }

    /// The instance the second start of `old`'s restart started, once `old` has exited: called
    /// as the echo area said why the first was stopped.
    pub(super) fn second_start(&self, old: &mut App, go: impl FnOnce()) -> App {
        let runtime = &self.hosted.flow.runtime;
        let before = runtime.instances();
        go();
        let mut new = App::started_by_a_restart_in(runtime.path(), &before);
        assert!(old.wait_for_exit().success(), "the instance going exits");
        new.wait_until_ready();
        new
    }

    /// Run `n` resumed session `id`, whose first process `pid` has gone.
    fn resumed(&self, n: u32, id: &str, pid: u32) {
        let run = self.hosted.flow.wait_for_file(&format!("run.{n}"));
        assert!(run.contains(&format!("arg --resume={id}")), "{run}");
        assert!(gone_within(pid, Duration::from_secs(5)), "{pid} runs on");
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_whose_host_was_replaced_is_resumed_and_the_other_goes_over() {
    let flow = Copied::new("hosted-replaced");
    let project = flow.hosted.flow.project.clone();
    let other = flow.hosted.flow.scratch.path().join("other");
    fs::create_dir(&other).unwrap();
    git_init(&other);
    fs::write(other.join("notes.md"), "notes\n").unwrap();

    let mut old = flow.start();
    let replaced = flow.session(&mut old, (&project, "proj"), 1, "one");
    flow.idle(&mut old, 1, 1);
    let id = flow.id(&project, 1, "one");
    flow.replace_the_host();
    let carried = flow.session(&mut old, (&other, "other"), 2, "two");
    flow.idle(&mut old, 2, 1);
    flow.id(&other, 2, "two");

    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    echo_says(
        &mut old,
        "oso-restart: the new oso cannot attach *claude: proj*, so it ends and resumes there",
    );
    let mut new = flow.second_start(&mut old, || {});

    flow.resumed(3, &id, replaced);
    let of_new = flow
        .hosted
        .flow
        .runtime
        .wait_for_hosts("both hosts", |hosts| {
            hosts.len() == 2 && hosts.iter().all(|host| host.owner == Some(new.pid()))
        });
    assert!(
        !gone_within(carried, Duration::ZERO),
        "the other's claude {carried} ended: {of_new:?}"
    );
    let runs = flow.hosted.flow.scratch.path().join("run.4");
    assert!(!runs.exists(), "the other session started again");
    let _ = new.exchange("exit", None);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_of_a_session_whose_host_was_replaced_is_waited_for_until_c_g_or_its_end() {
    const WAITS: &str = "oso-restart waits for *claude: proj* to be idle, as the new oso cannot \
                         attach it; C-g cancels";
    let flow = Copied::new("hosted-replaced-turn");
    let project = flow.hosted.flow.project.clone();
    let mut old = flow.start();
    let pid = flow.session(&mut old, (&project, "proj"), 1, "hold");
    let id = flow.id(&project, 1, "hold");
    flow.replace_the_host();

    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    echo_says(&mut old, WAITS);
    old.send_keys("C-g");
    old.wait_for("the wait cancelled", |state| {
        !state["echo"].as_str().unwrap_or("").contains("waits for")
    });
    // Nothing starts once nothing may.
    std::thread::sleep(Duration::from_secs(3));
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");
    assert!(!old.exited(), "it restarted");

    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    echo_says(&mut old, WAITS);
    let mut new = flow.second_start(&mut old, || flow.hosted.go());
    flow.resumed(2, &id, pid);
    // Never cut off: its turn ended first.
    assert_eq!(flow.hosted.flow.wait_for_file("ended.1").trim(), "1");
    let _ = new.exchange("exit", None);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn background_work_of_a_session_whose_host_was_replaced_ends_only_once_asked_about() {
    let flow = Copied::new("hosted-replaced-work");
    let project = flow.hosted.flow.project.clone();
    let mut old = flow.start();
    let pid = flow.session(&mut old, (&project, "proj"), 1, "work");
    flow.idle(&mut old, 1, 1);
    let id = flow.id(&project, 1, "work");
    flow.replace_the_host();

    // Not known before the new oso looked: nothing is asked, and everything stays.
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    echo_says(
        &mut old,
        "oso-restart: the new oso cannot attach *claude: proj*, and ending it would end its \
         background work; everything stays here",
    );
    assert!(!gone_within(pid, Duration::ZERO), "its claude {pid} ended");

    // The next asks, and `y` covers it through both starts.
    old.send_keys(&format!("M-x {} RET", keys("oso-restart")));
    old.wait_for("the question", |state| {
        asks(state).is_some_and(|asked| {
            asked.starts_with(
                "background work in *claude: proj* ends, as the new oso cannot attach it; \
                 restart anyway?",
            )
        })
    });
    old.send_keys("y");
    echo_says(&mut old, "so it ends and resumes there");
    let mut new = flow.second_start(&mut old, || {});
    flow.resumed(2, &id, pid);
    let _ = new.exchange("exit", None);
}
