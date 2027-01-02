//! Starts real dev instances, drives them over the control socket and keeps a
//! scratch directory of generated files, for the end-to-end flows (ADR 0037,
//! ADR 0049).
//!
//! Must not depend on: the app's internals or winit; an instance is reached only
//! through its process and its socket, and is always addressed by process ID,
//! so that an instance the user has running is never touched.
//!
//! An instance is stopped when dropped, also while a test panics, and its log
//! is then printed, which `cargo test` shows for a failed test. Failure
//! messages name what was expected and never quote buffer text.

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::{ControlDir, ControlStream, Socket};
use oso_platform::privacy::STATE_DIR_VARIABLE;
use oso_platform::process::{
    Carried, Child, Executable, Signal, Sink, Source, Spawn, spawn, start_time,
};
use serde_json::{Value, json};

use crate::png::Png;
use crate::start_times::{self, Times};

/// The text of the secret-pattern files, which must not leave the editor. A fake
/// one: these tests never read a real key.
pub const FAKE_SECRET: &str = "FAKE-E2E-NOT-A-REAL-SECRET";

/// How long anything awaited may take. Generous, since CI draws in software.
const TIMEOUT: Duration = Duration::from_secs(30);

/// How long an instance may take to show the surface of its window. The UI thread
/// creates it, which has taken over 10 s in software on CI.
const SURFACE_TIMEOUT: Duration = Duration::from_secs(60);

/// What `get-state` comes back with when the UI thread does not answer within the server's
/// limit. The server's words, which a test cannot import. Should they change, a slow start
/// fails again, and no freeze goes unnoticed.
const NO_REPLY: &str = "get-state: the editor did not reply in time";

/// What a flow fails with once input came to its window that it did not send.
const FROM_OUTSIDE: &str =
    "a key from outside the test reached the window, or a click or the wheel";

/// How long an instance may take to exit when asked, while cleaning up.
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);

/// How often to look at something awaited.
const POLL: Duration = Duration::from_millis(20);

/// What an osascript run throws when the system does not list the instance yet, which it
/// does a little after launch.
#[cfg(target_os = "macos")]
const NOT_LISTED_YET: &str = "the system does not list the instance yet";

/// How long an instance may take to be listed by the system, and how often to look again.
#[cfg(target_os = "macos")]
const LISTED_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(target_os = "macos")]
const LISTED_POLL: Duration = Duration::from_millis(100);

/// How much of an instance's log to keep: the end of it.
const LOG_BYTES: usize = 64 * 1024;

/// The launchd label of the AutoFill helper that AppKit starts for an instance once its
/// window has the focus. An instance that quits while the helper is still starting leaves
/// WindowServer with more Mach ports than one that waits for it: about 0.5 against 0.1 a
/// launch, measured on macOS 26. Thousands of launches a day, for weeks, ran WindowServer out
/// of ports, so an instance is let quit only once its helper has started.
#[cfg(target_os = "macos")]
const AUTOFILL_HELPER: &str = "com.apple.SafariPlatformSupport.Helper";

/// How long after its launch an instance may still start the AutoFill helper. AppKit has
/// started it within 0.4 s of the app's check-in.
#[cfg(target_os = "macos")]
const AUTOFILL_START: Duration = Duration::from_secs(1);

/// The longest one wait for the AutoFill helper takes, whatever it does.
#[cfg(target_os = "macos")]
const AUTOFILL_TIMEOUT: Duration = Duration::from_secs(2);

/// Set, every instance the flows start shows no window (ADR 0381). `just e2e-two` sets it for the
/// flows `hidden_flows.txt` names.
const NO_WINDOW: &str = "OSO_DEV_NO_WINDOW";

/// What an instance needs beyond the base set of `oso_platform::process`: its
/// log filter, and how to reach the display and the control directory. The same
/// as for `oso dev`, whose code a test cannot import.
const INSTANCE_ENV: [&str; 8] = [
    NO_WINDOW,
    "RUST_LOG",
    "RUST_BACKTRACE",
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XDG_SESSION_TYPE",
];

/// Under a Wayland compositor, panics if its socket is not where `WAYLAND_DISPLAY` says,
/// before an instance would fail to connect to it, so that the first flow to see it says
/// so. Elsewhere it checks nothing.
fn compositor_is_there() {
    use std::os::unix::fs::FileTypeExt;
    let Some(display) = std::env::var_os("WAYLAND_DISPLAY") else {
        return;
    };
    let display = PathBuf::from(display);
    let socket = if display.is_absolute() {
        display
    } else {
        let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") else {
            return;
        };
        PathBuf::from(runtime).join(display)
    };
    match fs::symlink_metadata(&socket) {
        Ok(meta) if meta.file_type().is_socket() => {}
        Ok(_) => panic!(
            "the compositor's socket {} is no socket now",
            socket.display()
        ),
        Err(e) => panic!("the compositor's socket {} is gone: {e}", socket.display()),
    }
}

/// The variable that names another directory the binaries a flow runs are in, for
/// `just e2e-remote`, which builds them on one Mac and runs them on another, where the paths
/// cargo built them at are not. Only the binaries' own names are read from it.
const BIN_DIR_VARIABLE: &str = "OSO_E2E_BIN_DIR";

/// The variable that names the runtime directory, which holds the control directory.
const RUNTIME_VARIABLE: &str = "XDG_RUNTIME_DIR";

/// Where to run the binary cargo built at `built`, given as `env!("CARGO_BIN_EXE_<name>")`:
/// there, or under the same name in the absolute directory [`BIN_DIR_VARIABLE`] names. Panics
/// if that is not an absolute directory, or has no such file.
pub fn bin(built: &str) -> PathBuf {
    let built = Path::new(built);
    let Some(dir) = std::env::var_os(BIN_DIR_VARIABLE) else {
        return built.to_path_buf();
    };
    let dir = PathBuf::from(dir);
    assert!(
        dir.is_absolute() && dir.is_dir(),
        "{BIN_DIR_VARIABLE} is not an absolute directory"
    );
    let name = built.file_name().expect("cargo names the binary");
    let path = dir.join(name);
    assert!(
        path.is_file(),
        "{BIN_DIR_VARIABLE} has no {}",
        Path::new(name).display()
    );
    path
}

/// The dev build cargo built for this test.
fn oso() -> Executable {
    Executable::absolute(bin(env!("CARGO_BIN_EXE_oso")))
        .expect("cargo builds the binary for this test")
}

/// The path of the binary the flows run, for one that a flow types.
pub fn oso_program() -> PathBuf {
    bin(env!("CARGO_BIN_EXE_oso"))
}

/// Starts an instance in `cwd` with no window system to reach, waits for it to exit, and
/// returns its status and what it wrote to stderr. Linux only: there, no display variable
/// and no runtime directory leave winit nothing to connect to.
#[cfg(target_os = "linux")]
pub fn start_without_a_window_system(cwd: &Path) -> (ExitStatus, String) {
    let args: Vec<OsString> = vec!["--clipboard".into(), "memory".into(), "--no-config".into()];
    let mut child = spawn(&Spawn {
        executable: &oso(),
        args: &args,
        cwd: Some(cwd),
        project: None,
        inherit: &["RUST_LOG", "RUST_BACKTRACE"],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .expect("cannot start the instance");
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("cannot wait for the instance") {
            break status;
        }
        assert!(started.elapsed() < TIMEOUT, "the instance did not exit");
        thread::sleep(POLL);
    };
    let mut log = String::new();
    let _ = stderr.read_to_string(&mut log);
    (status, log)
}

/// A running dev instance.
pub struct App {
    reader: BufReader<ControlStream>,
    writer: ControlStream,
    next_id: u64,
    /// Whether a state has shown the surface. From then on, no reply is a freeze.
    surface_seen: bool,
    dir: ControlDir,
    /// The directory it was started in, unless another instance started it.
    cwd: Option<PathBuf>,
    /// The screenshots it took, which a failed flow keeps ([`keep_screenshots`]).
    shots: Vec<PathBuf>,
    /// Just before it was spawned, or when the harness reached one it did not start.
    spawned: Instant,
    /// How long it took so far, for one the harness started ([`start_times`]).
    times: Option<Times>,
    /// Dropped after everything else, once `drop` has asked it to exit.
    process: Process,
}

impl App {
    /// Starts an instance, visiting `file` if given, running in `cwd`, and
    /// connects to its socket. Its emergency copies go in `cwd`, whatever happens to
    /// it, and never among the real ones, its clipboard is in memory, and it reads no
    /// configuration file.
    pub fn start(file: Option<&Path>, cwd: &Path) -> Self {
        Self::launch(&oso(), file, cwd, None, &[], None)
    }

    /// [`App::start`], with `named` after the harness's own options, as a person names several
    /// files and places (ADR 0394).
    pub fn start_naming(named: &[&str], cwd: &Path) -> Self {
        let mut args = Self::options(cwd, None, None);
        args.extend(named.iter().map(OsString::from));
        Self::run(&oso(), &args, cwd, &[])
    }

    /// An instance started with nothing but the files `named`, as a person types `oso FILE`, and
    /// with none of the harness's options (ADR 0394). Its home, its configuration and its state
    /// are `home`'s, and on macOS it shows no window.
    pub fn start_as_typed(named: &[&Path], home: &Path) -> Self {
        let args: Vec<OsString> = named.iter().map(OsString::from).collect();
        let state = home.join("state");
        let set = [
            ("HOME", home.as_os_str()),
            ("XDG_CONFIG_HOME", home.as_os_str()),
            (STATE_DIR_VARIABLE, state.as_os_str()),
            ("OSO_DEV_NO_WINDOW", std::ffi::OsStr::new("1")),
        ];
        Self::run(&oso(), &args, home, &set)
    }

    /// [`App::start`], with the watchdog taking an event that runs for `hang_after` for a
    /// hang, not one of 5 s (ADR 0279).
    pub fn start_with_hang_after(cwd: &Path, hang_after: Duration) -> Self {
        Self::launch(&oso(), None, cwd, None, &[], Some(hang_after))
    }

    /// [`App::start`], reading the configuration from `config` (ADR 0108).
    pub fn start_with_config(file: Option<&Path>, cwd: &Path, config: &Path) -> Self {
        Self::launch(&oso(), file, cwd, Some(config), &[], None)
    }

    /// [`App::start_with_config`], with the variables `set` set in the instance's
    /// environment, such as a `HOME` of the test's own.
    pub fn start_with_config_and_env(
        cwd: &Path,
        config: &Path,
        set: &[(&str, &std::ffi::OsStr)],
    ) -> Self {
        Self::launch(&oso(), None, cwd, Some(config), set, None)
    }

    /// [`App::start_with_config_and_env`], visiting `file`.
    pub fn start_with_file_config_and_env(
        file: &Path,
        cwd: &Path,
        config: &Path,
        set: &[(&str, &std::ffi::OsStr)],
    ) -> Self {
        Self::launch(&oso(), Some(file), cwd, Some(config), set, None)
    }

    /// [`App::start_with_config_and_env`], of the copy `oso` of the binary, whose host beside it
    /// a flow replaces.
    #[cfg(target_os = "macos")]
    pub fn start_copy_with_config_and_env(
        oso: &Path,
        cwd: &Path,
        config: &Path,
        set: &[(&str, &std::ffi::OsStr)],
    ) -> Self {
        let oso = Executable::absolute(oso.to_owned()).expect("the copy is there");
        Self::launch(&oso, None, cwd, Some(config), set, None)
    }

    fn launch(
        oso: &Executable,
        file: Option<&Path>,
        cwd: &Path,
        config: Option<&Path>,
        set: &[(&str, &std::ffi::OsStr)],
        hang_after: Option<Duration>,
    ) -> Self {
        let mut args = Self::options(cwd, config, hang_after);
        args.extend(
            file.iter()
                .flat_map(|file| [OsString::from("--"), file.into()]),
        );
        Self::run(oso, &args, cwd, set)
    }

    /// The options every instance of a flow gets, before the files it names.
    fn options(cwd: &Path, config: Option<&Path>, hang_after: Option<Duration>) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["--emergency-dir".into(), emergency_dir(cwd).into()];
        if let Some(limit) = hang_after {
            args.extend(["--hang-after".into(), limit.as_millis().to_string().into()]);
        }
        // Never the person's clipboard (ADR 0074).
        args.extend(["--clipboard".into(), "memory".into()]);
        // Never the person's configuration either (ADR 0108).
        match config {
            Some(config) => args.extend(["--config".into(), config.as_os_str().to_owned()]),
            None => args.push("--no-config".into()),
        }
        args
    }

    /// Starts `oso` with `args` and connects to its socket.
    fn run(
        oso: &Executable,
        args: &[OsString],
        cwd: &Path,
        set: &[(&str, &std::ffi::OsStr)],
    ) -> Self {
        let spawned = Instant::now();
        let mut process = Process::start(oso, args, cwd, set);
        let (dir, stream) = process.connect();
        stream
            .set_read_timeout(Some(TIMEOUT))
            .expect("cannot set a timeout");
        stream
            .set_write_timeout(Some(TIMEOUT))
            .expect("cannot set a timeout");
        let reader = BufReader::new(stream.try_clone().expect("cannot use the socket"));
        let mut app = Self {
            reader,
            writer: stream,
            next_id: 1,
            surface_seen: false,
            dir,
            cwd: Some(cwd.to_owned()),
            shots: Vec::new(),
            spawned,
            times: None,
            process,
        };
        let version = app.call("version", None);
        assert_eq!(
            version["pid"],
            app.pid(),
            "the socket leads to another instance"
        );
        app.times = Some(Times {
            answers: spawned.elapsed(),
            window: None,
            quit: None,
        });
        app
    }

    /// The instance that `old` started with `oso-restart` (ADR 0133): the one whose socket
    /// appears in the control directory beside those in `before`, which `sockets` listed
    /// before the restart. It is not the harness's child, so its exit status is not known.
    pub fn started_by_a_restart(before: &[u32]) -> Self {
        Self::restarted(None, before)
    }

    /// As [`App::started_by_a_restart`], for an instance of a flow with a runtime directory of
    /// its own, which inherited the directory `runtime` the flow gave the instance before it
    /// (ADR 0312, steps 7a and 7b): the one whose socket appears in that directory's control
    /// directory beside those in `before`, which `sockets_in` listed there before the restart.
    /// Its start time, read once it answered there, tells it from a later process with its ID:
    /// the end kills it only while it is still that process.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only the hosted flows use it, on macOS")
    )]
    pub fn started_by_a_restart_in(runtime: &Path, before: &[u32]) -> Self {
        Self::restarted(Some(runtime), before)
    }

    /// The instance that `old` started with `oso-restart`, in the control directory `old` has:
    /// [`App::started_by_a_restart_in`] the runtime directory its flow gave it, if any, else
    /// [`App::started_by_a_restart`]. `before` is what [`App::instances_beside`] said of `old`
    /// before the restart.
    pub fn started_by_a_restart_of(old: &App, before: &[u32]) -> Self {
        Self::restarted(old.process.runtime.as_deref(), before)
    }

    /// The instances listening in this one's control directory now, by their IDs: in the
    /// runtime directory its flow gave it, or this process's. What a restart's new instance is
    /// told from ([`App::started_by_a_restart_of`]).
    pub fn instances_beside(&self) -> Vec<u32> {
        (self.process.control_dir()).map_or_else(|_| Vec::new(), |dir| sockets_in(&dir))
    }

    /// The instance a restart started, in `runtime`'s control directory or this process's.
    fn restarted(runtime: Option<&Path>, before: &[u32]) -> Self {
        let started = Instant::now();
        let (dir, pid, stream) = loop {
            assert!(
                started.elapsed() < TIMEOUT,
                "no new instance listened within {TIMEOUT:?}"
            );
            let dir = match runtime {
                Some(runtime) if runtime.join("oso").is_dir() => {
                    ControlDir::at(runtime.join("oso"))
                }
                Some(_) => Err(std::io::ErrorKind::NotFound.into()),
                None => ControlDir::open_existing(),
            };
            if let Ok(dir) = dir {
                let new = sockets_in(&dir)
                    .into_iter()
                    .find(|pid| !before.contains(pid));
                if let Some(pid) = new
                    && let Ok((_, stream)) = dir.connect(Socket::Dev, Some(pid))
                {
                    break (dir, pid, stream);
                }
            }
            thread::sleep(POLL);
        };
        stream
            .set_read_timeout(Some(TIMEOUT))
            .expect("cannot set a timeout");
        stream
            .set_write_timeout(Some(TIMEOUT))
            .expect("cannot set a timeout");
        let reader = BufReader::new(stream.try_clone().expect("cannot use the socket"));
        let mut app = Self {
            reader,
            writer: stream,
            next_id: 1,
            surface_seen: false,
            dir,
            cwd: None,
            shots: Vec::new(),
            spawned: Instant::now(),
            times: None,
            process: Process {
                child: None,
                pid,
                runtime: runtime.map(Path::to_path_buf),
                known_since: None,
                log: Arc::new(Mutex::new(Vec::new())),
                log_reader: None,
                typed_in: false,
                #[cfg(target_os = "macos")]
                started: Instant::now(),
                #[cfg(target_os = "macos")]
                helper_awaited: false,
            },
        };
        assert_eq!(app.call("version", None)["pid"], pid);
        // In a hosted flow, read once it said it is `pid` on its socket in the flow's own
        // directory: what the end may kill.
        if runtime.is_some() {
            app.process.known_since = start_time(pid).ok().flatten();
        }
        app
    }

    /// Whether the instance has exited, for one the harness did not start too.
    pub fn exited(&mut self) -> bool {
        self.process.exited()
    }

    /// Turns the visual aids off, for a flow that reads pixels: the current line's band would
    /// fill the cursor's row (ADR 0097). Each says so in the echo area.
    pub fn visual_aids_off(&mut self) {
        for aid in ["global-hl-line-mode", "global-whitespace-mode"] {
            self.run_command(aid, Some(0))
                .unwrap_or_else(|e| panic!("{aid}: {e}"));
        }
    }

    /// The instance's process ID.
    pub fn pid(&self) -> u32 {
        self.process.pid
    }

    /// The instance's control directory, which holds its sockets: in the runtime directory its
    /// flow gave it, or this process's.
    pub fn control_dir(&self) -> std::io::Result<ControlDir> {
        self.process.control_dir()
    }

    /// Asks this instance, and only it, to quit as another app or the Dock does: `terminate`, a
    /// quit Apple event with no reason, which oso's own layer takes as a person's (ADR 0084).
    /// Returns what osascript said when it could not send it.
    #[cfg(target_os = "macos")]
    pub fn ask_to_quit(&mut self) -> Result<(), String> {
        self.process.let_the_autofill_helper_start();
        self.run_for_this_instance("app.terminate;")
    }

    /// Runs [`App::this_instance_script`] and then `rest` in one osascript run. The system
    /// lists a new instance a little after it has started, so a run that found nothing at the
    /// process ID is tried again, for a while; that one has sent nothing yet. Any other
    /// failure, a path that is not the binary's included, ends it at once.
    #[cfg(target_os = "macos")]
    fn run_for_this_instance(&self, rest: &str) -> Result<(), String> {
        let script = format!("{}\n{rest}", self.this_instance_script());
        let started = Instant::now();
        loop {
            match run_osascript(&script) {
                Err(said)
                    if said.contains(NOT_LISTED_YET) && started.elapsed() < LISTED_TIMEOUT =>
                {
                    thread::sleep(LISTED_POLL);
                }
                done => return done,
            }
        }
    }

    /// JavaScript for Automation that sets `app` to this instance's `NSRunningApplication`, and
    /// `pid` to its process ID, or throws unless the app there runs the binary this test
    /// launched, so that a script that goes on can reach no other app.
    #[cfg(target_os = "macos")]
    fn this_instance_script(&self) -> String {
        let pid = self.pid();
        assert!(
            pid > 0 && pid != std::process::id(),
            "not a child's process ID: {pid}"
        );
        let binary = fs::canonicalize(bin(env!("CARGO_BIN_EXE_oso"))).expect("the binary is there");
        let expected = serde_json::Value::from(binary.to_str().expect("a path in UTF-8"));
        format!(
            "ObjC.import('AppKit');
            const pid = {pid};
            const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(pid);
            const resolved = (url) => url.URLByResolvingSymlinksInPath.path.js;
            const launched = resolved($.NSURL.fileURLWithPath({expected}));
            if (app.isNil()) {{
                throw new Error('{NOT_LISTED_YET}');
            }}
            if (resolved(app.executableURL) !== launched) {{
                throw new Error('not the instance this test launched');
            }}"
        )
    }

    /// Asks this instance, and only it, to quit as the end of the session does: a quit Apple
    /// event with a logout reason (`keyAEQuitReason`), which oso never refuses (ADR 0084).
    /// The event goes to this instance's process ID, after osascript has checked that the
    /// app there runs the binary this test launched ([`App::this_instance_script`]), so that
    /// it can never reach the login window or another app, where a logout reason could end
    /// the session. Returns what osascript said when it could not send it.
    #[cfg(target_os = "macos")]
    pub fn ask_to_quit_for_logout(&mut self) -> Result<(), String> {
        self.process.let_the_autofill_helper_start();
        // 'aevt' 'quit' to `pid` alone, with the reason 'why?' = 'logo' as an attribute, as
        // the system sends it, and no reply awaited.
        self.run_for_this_instance(
            "const target = $.NSAppleEventDescriptor.descriptorWithProcessIdentifier(pid);
            const quit = $.NSAppleEventDescriptor
                .appleEventWithEventClassEventIDTargetDescriptorReturnIDTransactionID(
                    0x61657674, 0x71756974, target, -1, 0);
            quit.setAttributeDescriptorForKeyword(
                $.NSAppleEventDescriptor.descriptorWithTypeCode(0x6c6f676f), 0x7768793f);
            quit.sendEventWithOptionsTimeoutError(1, 10, null);",
        )
    }

    /// Where the instance's socket is while it runs.
    pub fn socket(&self) -> PathBuf {
        self.dir.path().join(format!("{}.sock", self.pid()))
    }

    /// Sends one request and returns the whole response line. An `Err` means
    /// no response came: the instance hung up, or took too long.
    pub fn exchange(&mut self, method: &str, params: Option<Value>) -> Result<String, String> {
        if may_quit(method, params.as_ref()) {
            self.process.let_the_autofill_helper_start();
        }
        let id = self.next_id;
        self.next_id += 1;
        let mut request = json!({ "id": id, "method": method });
        if let Some(params) = params {
            request["params"] = params;
        }
        writeln!(self.writer, "{request}").map_err(|e| format!("{method}: {e}"))?;
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) => Err(format!("{method}: the instance hung up")),
            Ok(_) => Ok(line),
            Err(e) => Err(format!("{method}: {e}")),
        }
    }

    /// Sends one request on a connection of its own, with `fds` passed along, as `oso dev`
    /// passes terminals' masters (ADR 0120, step 11), and returns its result and the
    /// descriptors that came with the reply.
    pub fn call_passing(
        &mut self,
        method: &str,
        params: Option<Value>,
        fds: &[std::os::fd::OwnedFd],
    ) -> Result<(Value, Vec<std::os::fd::OwnedFd>), String> {
        use std::os::fd::AsFd;
        let failed = |e: std::io::Error| format!("{method}: {e}");
        let (_, mut stream) = self
            .dir
            .connect(Socket::Dev, Some(self.pid()))
            .map_err(failed)?;
        stream.set_read_timeout(Some(TIMEOUT)).map_err(failed)?;
        let mut request = json!({ "id": 1, "method": method });
        if let Some(params) = params {
            request["params"] = params;
        }
        let line = format!("{request}\n");
        let borrowed: Vec<_> = fds.iter().map(AsFd::as_fd).collect();
        if borrowed.is_empty() {
            stream.write_all(line.as_bytes()).map_err(failed)?;
        } else {
            stream
                .send_with_fds(line.as_bytes(), &borrowed)
                .map_err(failed)?;
        }
        let mut got = Vec::new();
        let mut response = Vec::new();
        let mut buf = [0u8; 64 * 1024];
        while response.last() != Some(&b'\n') {
            let n = stream.recv_with_fds(&mut buf, &mut got).map_err(failed)?;
            if n == 0 {
                return Err(format!("{method}: the instance hung up"));
            }
            response.extend_from_slice(&buf[..n]);
        }
        let line = String::from_utf8_lossy(&response);
        let result = response_result(&line).map_err(|message| format!("{method}: {message}"))?;
        Ok((result, got))
    }

    /// Sends one request and returns its result, or the error it came back
    /// with. Panics if no response came.
    pub fn try_call(&mut self, method: &str, params: Option<Value>) -> Result<Value, String> {
        let line = self
            .exchange(method, params)
            .unwrap_or_else(|e| panic!("{e}"));
        response_result(&line).map_err(|message| format!("{method}: {message}"))
    }

    /// Sends one request and returns its result. Panics on an error response.
    pub fn call(&mut self, method: &str, params: Option<Value>) -> Value {
        self.try_call(method, params)
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Sends keys in Emacs notation. The keys have been handled when it returns.
    pub fn send_keys(&mut self, keys: &str) {
        // Looks for a key from outside first, which would make these mean something else.
        self.state();
        self.call("send-keys", Some(json!({ "keys": keys })));
    }

    /// Runs a command by name. The command has run when it returns.
    pub fn run_command(&mut self, name: &str, arg: Option<i64>) -> Result<Value, String> {
        self.try_call("run-command", Some(json!({ "name": name, "arg": arg })))
    }

    /// Visits a file in the selected window.
    pub fn open_file(&mut self, path: &Path) {
        let path = path.to_str().expect("scratch paths are UTF-8");
        self.call("open-file", Some(json!({ "path": path })));
    }

    /// Shows a buffer by its id.
    pub fn show_buffer(&mut self, id: &Value) {
        self.call("show-buffer", Some(json!({ "buffer": id })));
    }

    /// The result of `get-state`.
    ///
    /// Input from outside the flow, such as a key typed as its window took the keyboard, fails
    /// it at once, not once it waited for what its own keys then never did. A password may have
    /// been typed, and CI's log is public: nothing says what was or how much, and the failed flow
    /// shows neither its log nor its screenshots.
    pub fn state(&mut self) -> Value {
        let state = self.call("get-state", None);
        assert!(!from_outside(&state), "{FROM_OUTSIDE}");
        state
    }

    /// Asks for the state until `done` holds of it, and returns that state.
    /// `what` names it if it never does, and one that times out says where the time went:
    /// see [`App::timeout_report`].
    pub fn wait_for(&mut self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        let started = Instant::now();
        let mut watch = Watch::default();
        loop {
            if let Some(Ok(Some(status))) = self.process.child.as_mut().map(Child::try_wait) {
                panic!("the instance exited with {status} while waiting for {what}");
            }
            let asked = Instant::now();
            let state = self.state();
            watch.note(&state, started, asked.elapsed());
            if done(&state) {
                return state;
            }
            if started.elapsed() >= TIMEOUT {
                panic!(
                    "no {what} after {TIMEOUT:?}; the last state had surface {} and loading {}\n{}",
                    state["surface"],
                    state["buffer"]["loading"],
                    self.timeout_report(&state, started, &watch),
                );
            }
            thread::sleep(POLL);
        }
    }

    /// What a wait that timed out can say of where the time went, for a flake that waited on
    /// a program oso started, such as a fake `claude`: how fast the states came, when each
    /// terminal first showed and first had text, how it stands, the scratch directory's
    /// executables and when each was written, the instance's processes and the load. And which
    /// buffer is current, the header's text, the echo area's and what each window shows, and each
    /// prompt as the state gives it, its rows too, or that the state
    /// withholds it. Otherwise names counts and states only, never a terminal's text, nor a buffer's
    /// but for what the echo area quotes of it, and the
    /// scratch directory, the temporary one and the home as `<scratch>`, `<temp>` and `~`.
    fn timeout_report(&self, state: &Value, started: Instant, watch: &Watch) -> String {
        use std::fmt::Write as _;
        let scratch = self.cwd.as_deref().and_then(scratch_of);
        let tidy = |text: &str| tidy_paths(text, scratch);
        let ago = |at: Duration| format!("{:.1}s ago", (started.elapsed() - at).as_secs_f64());
        let mut report = String::from("--- where the wait went ---\n");
        let _ = writeln!(
            report,
            "now {}; the wait began {}, read {} states, the slowest in {:?}",
            utc_now(),
            ago(Duration::ZERO),
            watch.states,
            watch.slowest,
        );
        let buffer = &state["buffer"];
        let _ = writeln!(
            report,
            "current: {}, secret {}",
            tidy(&buffer["name"].to_string()),
            buffer["secret"],
        );
        let _ = write!(report, "{}", tidy(&shown_report(state)));
        for prompt in state["prompts"].as_array().into_iter().flatten() {
            let _ = writeln!(report, "{}", tidy(&prompt_report(prompt)));
        }
        for terminal in state["terminals"].as_array().into_iter().flatten() {
            let name = terminal_name(terminal);
            let seen = watch.terminals.iter().find(|seen| seen.name == name);
            let rows = terminal["rows"].as_array();
            let _ = writeln!(
                report,
                "terminal {}: first in a state {}, first text {}; started {}, running {}, \
                 ended {}, {} of {} rows with text",
                tidy(&name),
                seen.map_or("never".to_owned(), |seen| ago(seen.at)),
                seen.and_then(|seen| seen.text)
                    .map_or("never".to_owned(), ago),
                terminal["started"],
                terminal["running"],
                tidy(&terminal["ended"].to_string()),
                rows.map_or(0, |rows| rows.iter().filter(|row| has_text(row)).count()),
                rows.map_or(0, Vec::len),
            );
        }
        if let Some(scratch) = scratch {
            for line in executables(scratch) {
                let _ = writeln!(report, "{}", tidy(&line));
            }
        }
        let _ = writeln!(
            report,
            "the instance's processes (pid ppid stat elapsed args):"
        );
        for line in descendants(self.pid()) {
            let _ = writeln!(report, "  {}", tidy(&line));
        }
        let _ = writeln!(
            report,
            "{}; {} CPUs",
            load_average(),
            thread::available_parallelism().map_or(0, std::num::NonZero::get),
        );
        report.push_str("--- end of where the wait went ---");
        report
    }

    /// Waits for the window, and for the file shown to finish loading, after
    /// which it is judged and its text can be read. Returns that state.
    pub fn wait_until_ready(&mut self) -> Value {
        self.wait_for_surface();
        self.wait_for("window with a loaded buffer", |state| {
            !state["surface"].is_null() && state["buffer"]["loading"].is_null()
        })
    }

    /// Waits for a state that shows the surface, unless one has. Creating it can hold the
    /// UI thread for longer than the server waits, so here a request with no reply is tried
    /// again. This is the only place: once the surface is there, no reply fails the flow
    /// as a freeze, in `wait_until_ready` too.
    fn wait_for_surface(&mut self) {
        if self.surface_seen {
            return;
        }
        let started = Instant::now();
        loop {
            if let Some(Ok(Some(status))) = self.process.child.as_mut().map(Child::try_wait) {
                panic!("the instance exited with {status} while waiting for its window");
            }
            let last = match self.try_call("get-state", None) {
                Ok(state) if !state["surface"].is_null() => {
                    self.surface_seen = true;
                    if let Some(times) = &mut self.times {
                        times.window = Some(self.spawned.elapsed());
                    }
                    return;
                }
                Ok(_) => "showed no surface",
                Err(e) if e == NO_REPLY => "had no reply, so the UI thread is stuck or very slow",
                Err(e) => panic!("{e}"),
            };
            assert!(
                started.elapsed() < SURFACE_TIMEOUT,
                "no window after {SURFACE_TIMEOUT:?}; the last get-state {last}"
            );
            thread::sleep(POLL);
        }
    }

    /// Takes a screenshot and reads it back.
    pub fn screenshot(&mut self) -> Png {
        let shot = self.call("screenshot", None);
        let path = shot["path"].as_str().expect("a screenshot has a path");
        self.shots.push(PathBuf::from(path));
        let png = Png::read(Path::new(path)).unwrap_or_else(|e| panic!("the screenshot: {e}"));
        assert_eq!(
            (shot["width"].as_u64(), shot["height"].as_u64()),
            (Some(u64::from(png.width)), Some(u64::from(png.height))),
            "the reply and the file disagree on the size",
        );
        png
    }

    /// Waits for the process to end, and returns how it ended.
    pub fn wait_for_exit(&mut self) -> ExitStatus {
        let started = Instant::now();
        loop {
            let child = self
                .process
                .child
                .as_mut()
                .expect("an instance the harness started");
            if let Some(status) = child.try_wait().expect("cannot look at the instance") {
                return status;
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "the instance did not exit within {TIMEOUT:?}"
            );
            thread::sleep(POLL);
        }
    }

    /// Runs `oso ctl --pid PID` with `args`, and returns its exit status and
    /// standard output.
    pub fn ctl(&self, args: &[&str]) -> (ExitStatus, String) {
        let pid = self.pid().to_string();
        let args: Vec<OsString> = ["ctl", "--pid", &pid]
            .iter()
            .chain(args)
            .map(OsString::from)
            .collect();
        let (inherit, set) = self.process.client_env();
        let mut child = spawn(&Spawn {
            executable: &oso(),
            args: &args,
            cwd: None,
            project: None,
            inherit,
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &set,
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .expect("cannot start oso ctl");
        let mut output = String::new();
        child
            .stdout
            .take()
            .expect("stdout is piped")
            .read_to_string(&mut output)
            .expect("cannot read what oso ctl printed");
        (child.wait().expect("cannot wait for oso ctl"), output)
    }

    /// Starts `oso mcp --pid PID`, reading its requests from `requests`, as a child's stdin
    /// is closed (ADR 0085). Its standard output is piped.
    pub fn mcp(&self, requests: &Path) -> Child {
        self.mcp_claiming(requests, None)
    }

    /// [`App::mcp`], with `OSO_SESSION` set to `session`, as a hosted session's bridge has it
    /// (ADR 0121).
    pub fn mcp_claiming(&self, requests: &Path, session: Option<&str>) -> Child {
        let (inherit, mut set) = self.process.client_env();
        set.extend(session.map(|id| ("OSO_SESSION", std::ffi::OsStr::new(id))));
        let pid = self.pid().to_string();
        let args: Vec<OsString> = vec![
            "mcp".into(),
            "--pid".into(),
            pid.into(),
            "--requests".into(),
            requests.into(),
        ];
        spawn(&Spawn {
            executable: &oso(),
            args: &args,
            cwd: None,
            project: None,
            inherit,
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &set,
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .expect("cannot start oso mcp")
    }

    /// Sends `first` on this connection and at once `second` on a new one, so that
    /// both are likely to be queued together, and returns each response line. A
    /// line is empty if the instance hung up first.
    pub fn race(&mut self, first: &Value, second: &Value) -> (String, String) {
        let (_, other) = self
            .dir
            .connect(Socket::Dev, Some(self.pid()))
            .expect("cannot make a second connection");
        other
            .set_read_timeout(Some(TIMEOUT))
            .expect("cannot set a timeout");
        let mut reader = BufReader::new(other.try_clone().expect("cannot use the socket"));
        let mut writer = other;
        let _ = self.writer.write_all(format!("{first}\n").as_bytes());
        let _ = writer.write_all(format!("{second}\n").as_bytes());
        let (mut first_line, mut second_line) = (String::new(), String::new());
        let _ = self.reader.read_line(&mut first_line);
        let _ = reader.read_line(&mut second_line);
        (first_line, second_line)
    }

    /// Kills the instance with `SIGKILL`, as a crash ends it, and waits for it (ADR 0312, step
    /// 7a): only the harness's own child, by the handle it spawned. What it leaves in its
    /// control directory is removed as the instance goes.
    #[cfg(target_os = "macos")]
    pub fn crash(mut self) {
        let child =
            (self.process.child.as_mut()).expect("only an instance the harness started is crashed");
        child.kill().expect("cannot kill the instance");
        let _ = child.wait();
    }

    /// Stops the instance and returns the end of its log, whole and raw. For
    /// looking at, not for quoting in a failure message.
    pub fn stop_and_read_log(&mut self) -> String {
        let _ = self.exchange("exit", None);
        self.wait_for_exit();
        if let Some(reader) = self.process.log_reader.take() {
            let _ = reader.join();
        }
        let log = self
            .process
            .log
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&log).into_owned()
    }
}

impl Drop for App {
    /// Asks the instance to exit, so that it removes its socket and screenshots: those of a
    /// failed flow are kept first, unless something from outside was typed, which they may show.
    /// `Process` kills it if it has not by the end of this.
    fn drop(&mut self) {
        if thread::panicking() {
            let state = (self.exchange("get-state", None)).and_then(|line| response_result(&line));
            self.process.typed_in = state.is_ok_and(|state| from_outside(&state));
            if !self.process.typed_in {
                keep_screenshots(&self.shots);
            }
        }
        // Before it exits: a host is its child only while it runs.
        #[cfg(target_os = "macos")]
        let stray = self.process.hosts_with_no_runtime();
        let running = !self.process.exited();
        let ending = Instant::now();
        self.process.let_the_autofill_helper_start();
        let _ = writeln!(self.writer, r#"{{"method":"exit"}}"#);
        let started = Instant::now();
        while started.elapsed() < EXIT_TIMEOUT && !self.process.exited() {
            thread::sleep(POLL);
        }
        if let Some(mut times) = self.times.take() {
            times.quit = running.then(|| ending.elapsed());
            start_times::note(times);
        }
        #[cfg(target_os = "macos")]
        end_stray_hosts(self.process.pid, &stray);
    }
}

/// Ends the session hosts `stray` that the instance `pid` started with no runtime directory of
/// its flow's ([`Process::hosts_with_no_runtime`]), each with `SIGTERM` while it is still the
/// process that started then, and fails the flow: every flow that may start a native session
/// gives its instances a runtime directory of its own (`session_hosts::Runtime`), or sets
/// `[sessions] host = false` (ADR 0312, step 7b).
#[cfg(target_os = "macos")]
#[expect(
    clippy::disallowed_macros,
    reason = "a test's output, which `cargo test` captures"
)]
fn end_stray_hosts(pid: u32, stray: &[(u32, SystemTime)]) {
    if stray.is_empty() {
        return;
    }
    for &(host, started) in stray {
        let _ = Carried::new(host, started).signal(Signal::Terminate);
    }
    let said = format!(
        "the instance {pid} started the session hosts {stray:?} with no runtime directory of its \
         flow's: give the flow a `session_hosts::Runtime`, or `[sessions] host = false`"
    );
    // A second panic while one unwinds would abort the whole run.
    if thread::panicking() {
        eprintln!("{said}");
    } else {
        panic!("{said}");
    }
}

/// The variable naming the directory a failed flow's screenshots are copied to, which CI
/// uploads (ADR 0049). Unset, they go with the instance.
const ARTIFACTS: &str = "OSO_E2E_ARTIFACTS";

/// The most screenshots a failed flow keeps: its last.
const KEPT_SCREENSHOTS: usize = 20;

/// Copies a failed flow's last screenshots under the directory [`ARTIFACTS`] names, if it
/// names one. Best effort: a flow that failed must still show its own failure, not this one's.
#[expect(
    clippy::disallowed_macros,
    reason = "a test's output, which `cargo test` captures"
)]
fn keep_screenshots(shots: &[PathBuf]) {
    let Some(root) = std::env::var_os(ARTIFACTS) else {
        return;
    };
    let test = thread::current().name().unwrap_or("unnamed").to_owned();
    match copy_screenshots(Path::new(&root), &test, shots) {
        Ok(Some((dir, kept))) => {
            eprintln!(
                "kept {kept} of {} screenshots in {}",
                shots.len(),
                dir.display()
            );
        }
        Ok(None) => {}
        Err(e) => eprintln!("cannot keep the screenshots: {e}"),
    }
}

/// Copies the last [`KEPT_SCREENSHOTS`] of `shots` into a directory under `root` named after
/// `test`, numbered in the order they were taken; one that is gone is skipped. Gives the
/// directory and how many it holds, or `None` with no screenshot to keep.
fn copy_screenshots(
    root: &Path,
    test: &str,
    shots: &[PathBuf],
) -> std::io::Result<Option<(PathBuf, usize)>> {
    if shots.is_empty() {
        return Ok(None);
    }
    let dir = root.join(test.replace("::", "-"));
    fs::create_dir_all(&dir)?;
    let first = shots.len().saturating_sub(KEPT_SCREENSHOTS);
    let kept = shots
        .iter()
        .enumerate()
        .skip(first)
        .filter(|(n, shot)| fs::copy(shot, dir.join(format!("{n:03}.png"))).is_ok())
        .count();
    Ok(Some((dir, kept)))
}

/// Where an instance running in `cwd` puts its emergency copies.
pub fn emergency_dir(cwd: &Path) -> PathBuf {
    cwd.join("state").join("emergency")
}

/// Has git leave out the state an instance running in `repo` keeps there, which a person's
/// repository never holds, so that a review or a status of `repo` shows only what the flow
/// changed: a review lists a folder before the files beside it (ADR 0122), and `state/` would
/// come first. Call it before the flow adds the repository's files.
pub fn ignore_state(repo: &Path) {
    let info = repo.join(".git").join("info");
    fs::create_dir_all(&info).unwrap();
    let mut exclude = (fs::OpenOptions::new().create(true).append(true))
        .open(info.join("exclude"))
        .unwrap();
    exclude.write_all(b"/state/\n").unwrap();
}

/// The process of an instance and its log, whether or not it has been reached. One that
/// another instance started with `oso-restart` is not the harness's child (ADR 0133).
struct Process {
    child: Option<Child>,
    pid: u32,
    /// The runtime directory its flow gave it, which holds its control directory; else the
    /// one this process has (ADR 0312, steps 7a and 7b).
    runtime: Option<PathBuf>,
    /// When the process started, for one the harness did not start and found in a hosted
    /// flow's runtime directory: the end kills only that process.
    known_since: Option<SystemTime>,
    log: Arc<Mutex<Vec<u8>>>,
    log_reader: Option<JoinHandle<()>>,
    /// Something from outside the flow was typed, so its log, which has a line for some keys, is
    /// not shown.
    typed_in: bool,
    /// When the harness started it or first reached it.
    #[cfg(target_os = "macos")]
    started: Instant,
    /// Whether [`Process::let_the_autofill_helper_start`] has waited already.
    #[cfg(target_os = "macos")]
    helper_awaited: bool,
}

impl Process {
    fn start(
        oso: &Executable,
        args: &[OsString],
        cwd: &Path,
        set: &[(&str, &std::ffi::OsStr)],
    ) -> Self {
        compositor_is_there();
        // Its state in the flow's own directory, beside its emergency copies, never the
        // person's: the sessions it remembers, its spaces and its reviews' copies (ADR 0146).
        // Instances a flow starts in one directory share it, as a restart's two do.
        let state = cwd.join("state");
        let mut set = set.to_vec();
        if !set.iter().any(|(name, _)| *name == STATE_DIR_VARIABLE) {
            set.push((STATE_DIR_VARIABLE, state.as_os_str()));
        }
        let set = set.as_slice();
        let runtime = (set.iter())
            .find(|(name, _)| *name == RUNTIME_VARIABLE)
            .map(|(_, path)| PathBuf::from(path));
        let mut child = spawn(&Spawn {
            executable: oso,
            args,
            cwd: Some(cwd),
            project: None,
            inherit: &INSTANCE_ENV,
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Piped,
            own_process_group: false,
            own_session: false,
            set,
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .expect("cannot start the instance");
        let log = Arc::new(Mutex::new(Vec::new()));
        let stderr = child.stderr.take().expect("stderr is piped");
        let log_reader = {
            let log = Arc::clone(&log);
            thread::spawn(move || keep_log(stderr, &log))
        };
        Self {
            pid: child.id(),
            child: Some(child),
            runtime,
            known_since: None,
            log,
            log_reader: Some(log_reader),
            typed_in: false,
            #[cfg(target_os = "macos")]
            started: Instant::now(),
            #[cfg(target_os = "macos")]
            helper_awaited: false,
        }
    }

    /// Waits, before the instance is asked to quit, until the AutoFill helper AppKit started
    /// for it has signalled that it is ready, or until it is clear that none is coming: the
    /// instance is past [`AUTOFILL_START`] with no helper. Takes [`AUTOFILL_TIMEOUT`] at most,
    /// and nothing after the first time.
    #[cfg(target_os = "macos")]
    fn let_the_autofill_helper_start(&mut self) {
        // With no window there is none that takes the focus, so AppKit starts no helper.
        if std::env::var_os(NO_WINDOW).is_some() {
            return;
        }
        if std::mem::replace(&mut self.helper_awaited, true) {
            return;
        }
        let started = Instant::now();
        while started.elapsed() < AUTOFILL_TIMEOUT {
            // Fails once the instance is gone.
            let Ok(services) = output_of("launchctl", &["print", &format!("pid/{}", self.pid)])
            else {
                return;
            };
            match autofill_helper(&services) {
                Some(helper) if helper_is_ready(helper) => return,
                Some(_) => {}
                None if self.started.elapsed() >= AUTOFILL_START => return,
                None => {}
            }
            thread::sleep(POLL);
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn let_the_autofill_helper_start(&mut self) {}

    /// Whether it has exited.
    fn exited(&mut self) -> bool {
        self.ended().is_some()
    }

    /// How it ended, once it has: its status, a signal among them, or only that it is gone
    /// when it is not this process's child.
    fn ended(&mut self) -> Option<String> {
        match &mut self.child {
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => Some(status.to_string()),
                _ => None,
            },
            None => (!process_exists(self.pid)).then(|| "gone".to_owned()),
        }
    }

    /// Connects to the instance's socket, and panics if it exits or never
    /// listens.
    fn connect(&mut self) -> (ControlDir, ControlStream) {
        let pid = self.pid;
        let started = Instant::now();
        loop {
            if let Some(ended) = self.ended() {
                panic!("the instance {pid} exited before listening: {ended}");
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "the instance did not listen within {TIMEOUT:?}"
            );
            // The directory may not exist yet, on a first run.
            if let Ok(dir) = self.control_dir()
                && let Ok((_, stream)) = dir.connect(Socket::Dev, Some(pid))
            {
                return (dir, stream);
            }
            thread::sleep(POLL);
        }
    }

    /// The session hosts it has as its children now, each with its start time, if its flow
    /// gave it no runtime directory of its own: their sockets are in this process's control
    /// directory, which may be the person's. A host's name is its executable's, and only
    /// `oso-session-host` is looked for.
    #[cfg(target_os = "macos")]
    fn hosts_with_no_runtime(&self) -> Vec<(u32, SystemTime)> {
        if self.runtime.is_some() {
            return Vec::new();
        }
        let pid = self.pid.to_string();
        // `pgrep` fails when none matches.
        let Ok(listed) = output_of("pgrep", &["-P", &pid, "-x", "oso-session-host"]) else {
            return Vec::new();
        };
        (listed.lines())
            .filter_map(|line| {
                let host = line.trim().parse().ok()?;
                Some((host, start_time(host).ok()??))
            })
            .collect()
    }

    /// Its control directory, once there: in the runtime directory a hosted flow gave it, or
    /// this process's.
    fn control_dir(&self) -> std::io::Result<ControlDir> {
        match &self.runtime {
            Some(runtime) if runtime.join("oso").is_dir() => ControlDir::at(runtime.join("oso")),
            Some(_) => Err(std::io::ErrorKind::NotFound.into()),
            None => ControlDir::open_existing(),
        }
    }

    /// What a client of its sockets inherits and is set, to find them.
    fn client_env(
        &self,
    ) -> (
        &'static [&'static str],
        Vec<(&'static str, &std::ffi::OsStr)>,
    ) {
        match &self.runtime {
            Some(runtime) => (&[], vec![(RUNTIME_VARIABLE, runtime.as_os_str())]),
            None => (&[RUNTIME_VARIABLE], Vec::new()),
        }
    }
}

impl Drop for Process {
    /// Kills the instance if it is still there, removes what it left, and shows
    /// the log of a failed test. `cargo test` hides that of a passing one.
    fn drop(&mut self) {
        // Does nothing if it has exited.
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        } else if let Some(started) = self.known_since {
            // Only the process found in the flow's own runtime directory, while it is still
            // that one.
            let _ = Carried::new(self.pid, started).signal(Signal::Kill);
        } else if self.runtime.is_none() && process_exists(self.pid) {
            kill(self.pid);
        }
        let pid = self.pid;
        if let Ok(dir) = self.control_dir() {
            remove_files_of(pid, dir.path());
        }
        // After the instance is gone, so that the whole log shows.
        if let Some(reader) = self.log_reader.take() {
            let _ = reader.join();
        }
        if thread::panicking() {
            if self.typed_in {
                let withheld = format!("withheld: {FROM_OUTSIDE}\n").into_bytes();
                *self.log.lock().unwrap_or_else(PoisonError::into_inner) = withheld;
            }
            print_log(pid, &self.log);
        }
    }
}

/// Removes the socket and files of the instance `pid` from the control
/// directory, and nobody else's. An instance that exited cleanly has none left.
fn remove_files_of(pid: u32, dir: &Path) {
    let (socket, prefix) = (format!("{pid}.sock"), format!("{pid}-"));
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if *name == *socket || name.starts_with(&prefix) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Prints a log, without the fake secret in case a bug put it there.
#[expect(
    clippy::disallowed_macros,
    reason = "a test's output, which `cargo test` captures"
)]
fn print_log(pid: u32, log: &Mutex<Vec<u8>>) {
    let log = log.lock().unwrap_or_else(PoisonError::into_inner);
    let log = String::from_utf8_lossy(&log).replace(FAKE_SECRET, "[the fake secret]");
    eprintln!("--- the log of instance {pid} ---\n{log}--- end of the log ---");
}

/// Reads a log until the instance closes it, keeping the end.
fn keep_log(stderr: impl Read, log: &Mutex<Vec<u8>>) {
    let mut reader = BufReader::new(stderr);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
        log.append(&mut line);
        if log.len() > LOG_BYTES {
            let extra = log.len() - LOG_BYTES;
            log.drain(..extra);
        }
    }
}

/// Whether `state` says that the window system brought the instance a key, text, a click or a
/// turn of the wheel, which no flow has it bring: a flow's input goes through the dev socket.
fn from_outside(state: &Value) -> bool {
    state["window_input"] == true
}

/// The result in a response line, or its error message. Keeps the line itself
/// out of the message, since it can hold buffer text.
fn response_result(line: &str) -> Result<Value, String> {
    let mut response: Value =
        serde_json::from_str(line).map_err(|e| format!("not a JSON response: {e}"))?;
    if let Some(message) = response["error"]["message"].as_str() {
        return Err(message.to_owned());
    }
    match response.get_mut("result") {
        Some(result) => Ok(result.take()),
        None => Err("a response with neither a result nor an error".to_owned()),
    }
}

/// A directory for one test's files, removed when dropped. Everything in it is
/// generated by the test.
pub struct Scratch {
    path: PathBuf,
}

impl Scratch {
    /// A new directory named after the test, with no links in its path.
    pub fn new(test: &str) -> Self {
        let name = format!("oso-e2e-{}-{test}", std::process::id());
        let temp = fs::canonicalize(std::env::temp_dir()).expect("no temporary directory");
        let path = temp.join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).expect("cannot create the scratch directory");
        // So that what a private directory checks does not depend on the umask.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
            .expect("cannot set the scratch directory's mode");
        Self { path }
    }

    /// The directory's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes a file at `name`, relative to the directory, creating the
    /// directories on the way, and returns its path.
    pub fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path.join(name);
        let parent = path.parent().expect("a file has a parent");
        fs::create_dir_all(parent).expect("cannot create a scratch directory");
        fs::write(&path, bytes).expect("cannot write a scratch file");
        path
    }

    /// Makes a symbolic link at `name`, relative to the directory, to `target`,
    /// and returns its path.
    pub fn symlink(&self, name: &str, target: &Path) -> PathBuf {
        let path = self.path.join(name);
        std::os::unix::fs::symlink(target, &path).expect("cannot make a symbolic link");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Runs `script` as JavaScript for Automation. Returns what osascript said when it failed:
/// the script's own error, which quotes no text of an instance.
#[cfg(target_os = "macos")]
fn run_osascript(script: &str) -> Result<(), String> {
    let osascript = Executable::from_path("osascript", None).expect("osascript is on PATH");
    let args = ["-l".into(), "JavaScript".into(), "-e".into(), script.into()];
    let output = spawn(&Spawn {
        executable: &osascript,
        args: &args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .and_then(Child::wait_with_output)
    .expect("cannot run osascript");
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(format!("{}: {}", output.status, said.trim()))
}

/// The instances whose dev sockets are in the control directory, by process ID.
pub fn sockets() -> Vec<u32> {
    ControlDir::open_existing().map_or_else(|_| Vec::new(), |dir| sockets_in(&dir))
}

/// The instances whose sockets are in the control directory `dir`, by their IDs.
pub fn sockets_in(dir: &ControlDir) -> Vec<u32> {
    let Ok(entries) = fs::read_dir(dir.path()) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            name.strip_suffix(".sock")?.parse().ok()
        })
        .collect()
}

/// Kills the process `pid`, which the harness did not start.
fn kill(pid: u32) {
    let kill = Executable::from_path("kill", None).expect("kill is on PATH");
    let args = ["-9".into(), pid.to_string().into()];
    let _ = spawn(&Spawn {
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
    .and_then(|mut child| child.wait());
}

/// Whether a request may end the instance: `exit`, or the keys and command that quit, which
/// may also only ask first.
fn may_quit(method: &str, params: Option<&Value>) -> bool {
    let param = |name: &str| {
        params
            .and_then(|params| params[name].as_str())
            .unwrap_or_default()
    };
    match method {
        "exit" => true,
        "send-keys" => param("keys").contains("C-x C-c"),
        "run-command" => param("name") == "save-buffers-kill-terminal",
        _ => false,
    }
}

/// The process ID of the running AutoFill helper in what `launchctl print pid/<instance>`
/// printed: the line of its `services` block that names it starts with the ID.
#[cfg(target_os = "macos")]
fn autofill_helper(printed: &str) -> Option<u32> {
    printed
        .lines()
        .skip_while(|line| line.trim() != "services = {")
        .take_while(|line| line.trim() != "}")
        .find_map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next()?.parse().ok().filter(|&pid: &u32| pid > 0)?;
            (words.last()? == AUTOFILL_HELPER).then_some(pid)
        })
}

/// Whether the helper `pid` has told LaunchServices that it is ready, which it does once it
/// has its WindowServer connection.
#[cfg(target_os = "macos")]
fn helper_is_ready(pid: u32) -> bool {
    output_of(
        "lsappinfo",
        &[
            "info",
            "-only",
            "LSApplicationHasSignalledItIsReady",
            &pid.to_string(),
        ],
    )
    .is_ok_and(|said| said.contains("=true"))
}

/// Where the selected window's cells are on the surface in `state`, in physical pixels: its
/// columns and its rows, from the grid's origin and cell (ADR 0246). A card's edge lies outside
/// them, the padding away (ADR 0298), so what is drawn there is the window's own.
pub fn window_px(state: &Value) -> (std::ops::Range<u32>, std::ops::Range<u32>) {
    let windows = state["windows"].as_array().expect("windows are listed");
    let window = (windows.iter())
        .find(|window| window["selected"] == true)
        .unwrap_or(&windows[0]);
    let grid = &state["grid"];
    let at = |key: &str, axis: usize| grid[key][axis].as_f64().expect("the grid's pixels");
    let area = &window["area"];
    let cells = |key: &str| area[key].as_f64().expect("a window's area");
    // Whole pixels: the origin's and a cell's are whole on the surface.
    let px = |axis: usize, start: f64, length: f64| {
        let (origin, cell) = (at("origin", axis), at("cell", axis));
        (origin + start * cell) as u32..(origin + (start + length) * cell) as u32
    };
    (
        px(0, cells("column"), cells("columns")),
        px(1, cells("row"), cells("rows")),
    )
}

/// Whether a process with this ID exists, as `ps` sees it.
pub fn process_exists(pid: u32) -> bool {
    let ps = Executable::from_path("ps", None).expect("ps is on PATH");
    let args = ["-p".into(), pid.to_string().into()];
    let status = spawn(&Spawn {
        executable: &ps,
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
    .and_then(|mut child| child.wait())
    .expect("cannot run ps");
    status.success()
}

/// What a wait has seen, for [`App::timeout_report`]: how many states it read, the slowest,
/// and when each terminal first showed in one and first had text.
#[derive(Default)]
struct Watch {
    states: u32,
    slowest: Duration,
    terminals: Vec<Seen>,
}

/// When a terminal first showed in a state and first had text, since the wait began.
struct Seen {
    name: String,
    at: Duration,
    text: Option<Duration>,
}

impl Watch {
    /// Notes `state`, read in `took`, of a wait that began at `started`.
    fn note(&mut self, state: &Value, started: Instant, took: Duration) {
        self.states += 1;
        self.slowest = self.slowest.max(took);
        let at = started.elapsed();
        for terminal in state["terminals"].as_array().into_iter().flatten() {
            let name = terminal_name(terminal);
            let index = match self.terminals.iter().position(|seen| seen.name == name) {
                Some(index) => index,
                None => {
                    self.terminals.push(Seen {
                        name,
                        at,
                        text: None,
                    });
                    self.terminals.len() - 1
                }
            };
            let seen = &mut self.terminals[index];
            if seen.text.is_none()
                && terminal["rows"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(has_text))
            {
                seen.text = Some(at);
            }
        }
    }
}

/// A terminal's buffer name, or its id if it has none.
fn terminal_name(terminal: &Value) -> String {
    terminal["name"]
        .as_str()
        .map_or_else(|| format!("#{}", terminal["id"]), str::to_owned)
}

fn has_text(row: &Value) -> bool {
    row.as_str().is_some_and(|row| !row.trim().is_empty())
}

/// The scratch directory `cwd` is in, or is: the nearest named as [`Scratch::new`] names one.
fn scratch_of(cwd: &Path) -> Option<&Path> {
    cwd.ancestors().find(|dir| {
        dir.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("oso-e2e-"))
    })
}

/// What `state` has of the selected window's header and of the echo area, or that it withholds them, and the
/// buffer that each window shows, a line each: by its name, or by its number where it is one of oso's own, as a
/// run's output or a log is, which the state does not name.
fn shown_report(state: &Value) -> String {
    let mut report = String::new();
    for (what, key) in [("header", "modeline"), ("echo area", "echo")] {
        let said = match &state[key] {
            Value::Null => "withheld".to_owned(),
            said => said.to_string(),
        };
        report.push_str(&format!("{what}: {said}\n"));
    }
    for window in state["windows"].as_array().into_iter().flatten() {
        let shown = (state["buffers"].as_array().into_iter().flatten())
            .find(|buffer| buffer["id"] == window["buffer"])
            .map_or_else(
                || format!("oso's own buffer {}", window["buffer"]),
                |buffer| buffer["name"].to_string(),
            );
        let selected = if window["selected"] == true {
            ", selected"
        } else {
            ""
        };
        report.push_str(&format!(
            "window {}: {shown}, {} rows of {} columns{selected}\n",
            window["id"], window["rows"], window["columns"],
        ));
    }
    report
}

/// What a wait that timed out says of `prompt`. One that was open, or opened, while a buffer
/// that may hold secrets or a file not judged yet was shown has no label in the state for as
/// long as it is open (ADR 0076), and no rows to wait for.
fn prompt_report(prompt: &Value) -> String {
    let mut report = format!("prompt {} {}", prompt["depth"], prompt["kind"]);
    if prompt["prompt"].is_null() {
        report.push_str(": withheld, as it was open beside a secret or a file not judged yet");
        return report;
    }
    for key in ["prompt", "text", "message", "completion"] {
        report.push_str(&format!(", {key} {}", prompt[key]));
    }
    report
}

/// `text` with the scratch directory, the temporary one and the home written as `<scratch>`,
/// `<temp>` and `~`, so that a report names no directory of the person's.
fn tidy_paths(text: &str, scratch: Option<&Path>) -> String {
    let mut text = text.to_owned();
    let temp = fs::canonicalize(std::env::temp_dir()).ok();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let named = [(scratch, "<scratch>"), (temp.as_deref(), "<temp>")];
    for (dir, name) in named
        .into_iter()
        .chain([(home.as_deref(), "~")])
        .filter_map(|(dir, name)| Some((dir?.to_str()?, name)))
        .filter(|(dir, _)| dir.len() > 1)
    {
        text = text.replace(dir, name);
    }
    text
}

/// The executable files at the top of `scratch` and one directory down, such as a fake
/// `claude` or `gh`: each with its size and how long ago it was written.
fn executables(scratch: &Path) -> Vec<String> {
    let top = fs::read_dir(scratch).into_iter().flatten().flatten();
    let entries: Vec<fs::DirEntry> = top
        .flat_map(|entry| {
            let below = entry
                .file_type()
                .is_ok_and(|kind| kind.is_dir())
                .then(|| fs::read_dir(entry.path()).into_iter().flatten().flatten());
            std::iter::once(entry).chain(below.into_iter().flatten())
        })
        .collect();
    entries
        .iter()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then_some(())?;
            let age = meta.modified().ok()?.elapsed().unwrap_or_default();
            Some(format!(
                "executable {}: {} bytes, mode {:o}, written {:.1}s ago",
                entry.path().display(),
                meta.len(),
                meta.permissions().mode() & 0o7777,
                age.as_secs_f64(),
            ))
        })
        .take(20)
        .collect()
}

/// The processes under `pid`, as `ps` lists them: process ID, parent's, state, time since
/// it started and arguments, each line cut at 200 characters.
fn descendants(pid: u32) -> Vec<String> {
    let listing = match output_of("ps", &["-A", "-ww", "-o", "pid=,ppid=,stat=,etime=,args="]) {
        Ok(listing) => listing,
        Err(e) => return vec![format!("no ps listing: {e}")],
    };
    let rows: Vec<(u32, u32, &str)> = listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let parent = fields.next()?.parse().ok()?;
            Some((pid, parent, line.trim()))
        })
        .collect();
    let mut under = vec![pid];
    let mut lines = Vec::new();
    let mut index = 0;
    while let Some(&parent) = under.get(index) {
        for &(child, _, line) in rows.iter().filter(|(_, of, _)| *of == parent) {
            under.push(child);
            lines.push(line.chars().take(200).collect());
        }
        index += 1;
    }
    if lines.is_empty() {
        lines.push("none".to_owned());
    }
    lines
}

/// The machine's load averages, as `uptime` gives them.
fn load_average() -> String {
    match output_of("uptime", &[]) {
        Ok(said) => said
            .find("load average")
            .map_or_else(|| said.trim().to_owned(), |at| said[at..].trim().to_owned()),
        Err(e) => format!("no load average: {e}"),
    }
}

/// The time now in UTC, as an instance's log writes it, to the millisecond.
fn utc_now() -> String {
    utc(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default())
}

/// The UTC time `now` after the UNIX epoch, as [`utc_now`] writes it.
fn utc(now: Duration) -> String {
    let secs = now.as_secs();
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Days to a civil date (Howard Hinnant's algorithm), for days after 1970.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        now.subsec_millis(),
    )
}

/// What `program`, found on `PATH`, prints with `args`, or why it could not be run.
pub fn output_of(program: &str, args: &[&str]) -> Result<String, String> {
    let executable = Executable::from_path(program, None).map_err(|e| e.to_string())?;
    output_of_executable(&executable, args)
}

/// What `executable` prints with `args`, or why it could not be run.
pub fn output_of_executable(executable: &Executable, args: &[&str]) -> Result<String, String> {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let output = spawn(&Spawn {
        executable,
        args: &args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .and_then(Child::wait_with_output)
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(output.status.to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[test]
fn a_report_writes_the_time_as_the_log_does_and_names_no_directory() {
    assert_eq!(
        utc(Duration::from_millis(1_795_313_805_042)),
        "2026-11-22T02:16:45.042Z"
    );
    assert_eq!(utc(Duration::ZERO), "1970-01-01T00:00:00.000Z");
    assert_eq!(
        utc(Duration::from_secs(951_782_400)),
        "2000-02-29T00:00:00.000Z"
    );
    let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
    let scratch = temp.join("oso-e2e-1-report");
    let text = format!(
        "{} {} {}",
        scratch.join("fake-claude").display(),
        temp.join("other").display(),
        scratch_of(&scratch.join("proj")).unwrap().display(),
    );
    assert_eq!(
        tidy_paths(&text, Some(&scratch)),
        "<scratch>/fake-claude <temp>/other <scratch>"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn the_autofill_helper_is_read_from_the_services_block_only() {
    let printed = "pid/123 = {
\tendpoints = {
\t\t       0    A   D   com.apple.SafariPlatformSupport.Helper
\t\t 0xf8ffb    M   A   com.apple.SafariPlatformSupport.Helper
\t}

\tservices = {
\t\t   31351      - \tcom.apple.SafariPlatformSupport.Helper
\t\t   31352      - \tcom.apple.DictionaryServiceHelper
\t}
}";
    assert_eq!(autofill_helper(printed), Some(31351));
    let starting = printed.replace(
        "   31351      - \tcom.apple.SafariPlatformSupport.Helper\n",
        "",
    );
    assert_eq!(autofill_helper(&starting), None);
    assert!(may_quit("exit", None));
    assert!(may_quit("send-keys", Some(&json!({ "keys": "C-x C-c" }))));
    assert!(!may_quit("send-keys", Some(&json!({ "keys": "C-x C-s" }))));
}

#[test]
fn input_from_outside_the_flow_is_what_the_state_says_came_to_the_window() {
    assert!(from_outside(&json!({ "window_input": true })));
    assert!(!from_outside(&json!({ "window_input": false })));
}

#[test]
fn a_failed_flow_keeps_its_last_screenshots_in_order() {
    let scratch = Scratch::new("keep-screenshots");
    let shots: Vec<PathBuf> = (0..KEPT_SCREENSHOTS + 3)
        .map(|n| scratch.write(&format!("taken/{n}.png"), format!("shot {n}").as_bytes()))
        .collect();
    // One the instance no longer has is skipped.
    fs::remove_file(&shots[KEPT_SCREENSHOTS]).unwrap();
    let root = scratch.path().join("artifacts");
    let (dir, kept) = copy_screenshots(&root, "folds::a_flow", &shots)
        .unwrap()
        .expect("screenshots to keep");
    assert_eq!(dir, root.join("folds-a_flow"));
    assert_eq!(kept, KEPT_SCREENSHOTS - 1);
    assert!(!dir.join("002.png").exists(), "the first ones go");
    assert_eq!(fs::read(dir.join("003.png")).unwrap(), b"shot 3");
    let last = KEPT_SCREENSHOTS + 2;
    assert_eq!(
        fs::read(dir.join(format!("{last:03}.png"))).unwrap(),
        format!("shot {last}").as_bytes()
    );
    assert_eq!(copy_screenshots(&root, "none", &[]).unwrap(), None);
    assert!(!root.join("none").exists(), "no directory for none");
}

#[test]
fn a_timeout_says_the_header_the_echo_area_and_what_each_window_shows() {
    let mut state = json!({
        "modeline": "-- a.rs  1:0  run 0:42",
        "echo": "",
        "text": { "rows": ["text of the buffer"] },
        "buffers": [{ "id": 1, "name": "a.rs" }],
        "windows": [
            { "id": 1, "buffer": 1, "selected": true, "rows": 16, "columns": 100 },
            { "id": 2, "buffer": 7, "selected": false, "rows": 15, "columns": 100 },
        ],
    });
    let windows = "window 1: \"a.rs\", 16 rows of 100 columns, selected\n\
         window 2: oso's own buffer 7, 15 rows of 100 columns\n";
    assert_eq!(
        shown_report(&state),
        format!("header: \"-- a.rs  1:0  run 0:42\"\necho area: \"\"\n{windows}")
    );
    // As the state is while a buffer that may hold a secret shows, or a line that agents are not told stands.
    for key in ["modeline", "echo"] {
        state.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(
        shown_report(&state),
        format!("header: withheld\necho area: withheld\n{windows}")
    );
}
