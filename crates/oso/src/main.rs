//! The oso binary and tip crate: commands, default keymaps and the glue
//! that wires `oso-core`, `oso-render` and `oso-platform` to the window
//! (ADR 0004).
//!
//! Must not depend on: wgpu or OS bindings directly; they stay in the library
//! crates (ADR 0038).

mod app;
mod arguments;
mod bindings;
mod carry;
mod channel;
mod commands;
mod config;
#[cfg(feature = "dev")]
mod dev;
mod dictation;
mod dired;
mod dispatch;
mod emergency;
mod git;
mod grep;
mod keys;
mod launch;
mod lister;
mod loader;
mod loopback;
mod own_file;
mod project;
mod review;
mod saver;
mod sessions;
mod terminal;
mod text;
mod vcs;
mod walk;

use std::ffi::OsString;
use std::path::PathBuf;

use app::App;
#[cfg(feature = "dev")]
use app::UserEvent;
use arguments::Invocation;
use emergency::Emergency;

const USAGE: &str = "usage: oso [--no-config] [FILE...]           open the files, the first one shown; FILE:120:8 or
                                             +120:8 FILE opens one at that line and column
       oso --wait FILE...                    edit the files in the oso of this terminal, and wait
                                             until you are done: an EDITOR for git and others
       oso --version                         print which oso this is
       oso shell-integration bash|zsh|fish   print the script that marks a shell's prompts in
                                             an oso terminal, for its startup file
       oso hosts [stop PID...|stop --all]    list the native sessions' hosts, or stop them";

/// Runs `oso mcp`, the agent channel's bridge (ADR 0085), `oso hook`, the hook a hosted
/// session runs to steer Claude away from its own worktree tools (ADR 0121, Q15), or the one
/// that tells of its commands (ADR 0352), `oso
/// shell-integration`, which prints a shell's integration script (ADR 0203, step 2b), or `oso
/// hosts`, which lists and stops the native sessions' hosts (ADR 0312, step 6b), when oso was
/// started as one: its exit status. None opens a window.
fn helper_if_requested(core_dumps_failed: Option<String>) -> Option<i32> {
    // Hosts run on Unix only.
    #[cfg(unix)]
    let hosts = sessions::hosts::cli::main_if_requested;
    #[cfg(not(unix))]
    let hosts = || None;
    channel::mcp::main_if_requested(core_dumps_failed)
        .or_else(sessions::ran::hook::main_if_requested)
        .or_else(sessions::worktree::steer::main_if_requested)
        .or_else(terminal::integration::main_if_requested)
        .or_else(hosts)
}

/// Runs what oso was started as instead of the editor, if anything, and exits with its
/// status: `oso mcp`, `oso hook`, `oso shell-integration` and `oso hosts`, and `oso ctl` and
/// `oso dev`, which only a dev build has.
fn exit_unless_the_editor(core_dumps_failed: Option<String>) {
    // The agent channel's bridge, in every build; it opens no window (ADR 0085).
    if let Some(status) = helper_if_requested(core_dumps_failed) {
        std::process::exit(status);
    }
    #[cfg(feature = "dev")]
    if let Some(status) = dev::ctl::main_if_requested().or_else(dev::supervisor::main_if_requested)
    {
        std::process::exit(status);
    }
    // Without the dev tools, `oso ctl` and `oso dev` must not open the editor.
    #[cfg(not(feature = "dev"))]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "ctl" || arg == "dev")
    {
        refuse_dev_tool();
    }
}

fn main() {
    let started = std::time::Instant::now();
    // First of all, before any text can be here, also in `oso ctl`. A dump would hold every
    // buffer (ADR 0028).
    let core_dumps = oso_platform::privacy::disable_core_dumps();
    exit_unless_the_editor(core_dumps.as_ref().err().map(ToString::to_string));
    #[cfg(all(feature = "dev", target_os = "macos"))]
    dev::check_state_of_no_window();
    // While this process has one thread, as it sets variables (ADR 0187).
    let launched_as_app = launch::take_login_environment_if_app();
    let Options {
        args,
        emergency_directory,
        hang_after,
        clipboard,
        config_file,
        restart_args,
    } = options(std::env::args_os().skip(1).collect());
    // The new instance of an `oso-restart` takes its end of the pair here, while this process
    // has one thread, so that no child can inherit it (ADR 0133).
    let (args, taking_over) = take_over(args);
    // An instance that a restart or the dev tools start with options is asked for itself.
    let may_hand_over = taking_over.is_none() && restart_args.is_empty();
    let (files, read_config) = match arguments::parse(args) {
        Ok(Invocation::Help) => exit_with_usage(None),
        Ok(Invocation::Version) => exit_with_version(),
        Ok(Invocation::Open { files, config }) => (files, config),
        Ok(Invocation::Wait(files)) => std::process::exit(wait_for(files)),
        Err(message) => exit_with_usage(Some(&message)),
    };
    // Asked of the disk only for a name that ends as a place does, and before the event loop.
    let files: Vec<_> = (files.into_iter())
        .map(|named| named.file(|path| path.symlink_metadata().is_ok()))
        .collect();
    // In a terminal of an oso that runs, that one opens them (ADR 0394).
    if may_hand_over && read_config && !files.is_empty() && handed_over(&files) {
        return;
    }
    let config_source = match (read_config, config_file) {
        (false, _) => config::Source::Nothing,
        (true, Some(file)) => config::Source::File(file),
        (true, None) => config::Source::Home,
    };

    let log_gate = app::LogGate::install();
    if let Err(e) = core_dumps {
        // Only this level reaches a terminal with no `RUST_LOG`.
        log::error!("cannot turn core dumps off: {e}");
    }
    let emergency_directory = emergency_directory.or_else(emergency::default_directory);
    // The theme chosen last is remembered beside the emergency copies (ADR 0089).
    let theme_directory = emergency_directory
        .as_deref()
        .and_then(std::path::Path::parent)
        .map(std::path::Path::to_path_buf);
    // Read while the event loop and the GPU start, and taken as the window opens.
    let theme_read = app::ThemeRead::start(theme_directory.clone());
    let config_reader = config::Reader::start(&config_source);
    let trust_file = config::TrustFile::start(config_source.trust_file());
    // The binary's path now, before an install can replace it.
    let restart =
        carry::going::Start::this_binary(restart_args, read_config, launched_as_app.is_some());
    // And its identity, which a file put in its place is told from (ADR 0133, step 4).
    let own_binary =
        (restart.binary.as_deref()).and_then(|path| carry::notice::Identity::of(path).ok());
    let emergency = Emergency::keeping_records(emergency_directory, emergency::record_directory());
    emergency.install_hook();
    emergency.start_watchdog(hang_after.unwrap_or(emergency::HANG));
    app::run(started, |waker| {
        #[cfg(feature = "dev")]
        let dev = {
            let waker = waker.clone();
            dev::start(move |request| waker.send(UserEvent::Control(request)))
        };
        #[cfg(all(feature = "dev", target_os = "macos"))]
        dev::check_socket_of_no_window(dev.as_ref());
        let mut app = App::new(
            waker,
            started,
            emergency,
            clipboard,
            log_gate,
            theme_directory,
            theme_read,
        );
        app.set_configuration(&config_source, config_reader);
        app.set_restart(restart, own_binary, taking_over);
        app.set_trust_file(trust_file);
        #[cfg(feature = "dev")]
        app.set_dev(dev);
        app.check_emergency_directory();
        app.note_launch(launched_as_app);
        // Loading starts before the window exists, so the files are read while
        // the GPU starts up.
        app.open_files(files);
        app
    });
}

/// `oso --wait`: has the oso of this terminal take the files, and gives the status this command ends
/// with once the person is done with them. Where no oso takes them, it goes on as the plain editor
/// (ADR 0394). No window opens here.
#[expect(
    clippy::disallowed_macros,
    reason = "a command-line tool's words, with no window"
)]
fn wait_for(named: Vec<arguments::Named>) -> i32 {
    use channel::edit::command::{Next, next, plain_arguments, plain_editor};
    use channel::edit::{Asked, Waited, ask_and_wait, wire};
    let there = |path: &std::path::Path| path.symlink_metadata().is_ok();
    let files: Vec<_> = named.into_iter().map(|named| named.file(there)).collect();
    let directory = files.iter().find(|(path, _)| path.is_dir());
    if let Some((path, _)) = directory {
        eprintln!("oso: {} is a directory", path.display());
        return 2;
    }
    let ask = || {
        let files: Option<Vec<_>> = (files.iter())
            .map(|(path, place)| {
                let (path, place) = (std::path::absolute(path).ok()?, *place);
                wire::sayable(&path).then_some(wire::File { path, place })
            })
            .collect();
        files.map_or(Waited::Not(Asked::NoOso), |files| {
            ask_and_wait(&wire::Request {
                files,
                at_terminal: std::io::IsTerminal::is_terminal(&std::io::stdin()),
                waits: true,
            })
        })
    };
    let root = oso_platform::privacy::is_root();
    match next(root, ask, oso_platform::process::pty::has_keyboard) {
        Next::End(status, why) => {
            if let Some(why) = why {
                eprintln!("oso: {why}");
            }
            status
        }
        Next::PlainEditor => {
            let Some(editor) = plain_editor() else {
                eprintln!("oso: no oso has this terminal, and there is no vi");
                return 2;
            };
            let why = editor.take_over(&plain_arguments(&files));
            eprintln!("oso: cannot run {}: {why}", editor.path().display());
            2
        }
    }
}

/// Whether the oso that holds this process's terminal opened `files`, so that no oso need start.
/// One that holds it and cannot take them now ends this command with an error: a second oso would
/// not be what the person asked for.
#[expect(
    clippy::disallowed_macros,
    reason = "a command-line error, printed before logging starts"
)]
fn handed_over(files: &[(PathBuf, Option<arguments::Place>)]) -> bool {
    use channel::edit::{Asked, ask, wire};
    let named: Option<Vec<wire::File>> = (files.iter())
        .map(|(path, place)| {
            let path = std::path::absolute(path).ok()?;
            let place = *place;
            wire::sayable(&path).then_some(wire::File { path, place })
        })
        .collect();
    // A name that is no text goes to an oso of its own, as on a system with no such socket.
    let at_terminal = std::io::IsTerminal::is_terminal(&std::io::stdin());
    match named.map(|files| {
        ask(&wire::Request {
            files,
            at_terminal,
            waits: false,
        })
    }) {
        Some(Asked::Opened) => true,
        Some(Asked::Busy) => {
            eprintln!("oso: the oso of this terminal could not open it now; try again");
            std::process::exit(1);
        }
        Some(Asked::TooLate) => {
            eprintln!("oso: {}", channel::edit::command::TOO_LATE);
            std::process::exit(1);
        }
        Some(Asked::NoOso) | None => false,
    }
}

/// What the command line says before `oso`'s own options: a dev build's options, and those
/// options again for the instance an `oso-restart` starts.
struct Options {
    args: Vec<OsString>,
    emergency_directory: Option<PathBuf>,
    /// How long the UI thread may be in one event before the watchdog writes copies, if not
    /// 5 s (ADR 0279).
    hang_after: Option<std::time::Duration>,
    clipboard: oso_platform::clipboard::Source,
    config_file: Option<PathBuf>,
    restart_args: Vec<OsString>,
}

/// Takes a dev build's options from the front of `args`.
#[cfg(feature = "dev")]
fn options(args: Vec<OsString>) -> Options {
    let (args, emergency_directory) = dev::take_emergency_dir(args);
    let (args, hang_after) = dev::take_hang_after(args);
    let (args, clipboard) = dev::take_clipboard_option(args);
    let (args, config_file) = dev::take_config_file(args);
    let restart_args = dev::restart_args(
        emergency_directory.as_deref(),
        hang_after,
        clipboard,
        config_file.as_deref(),
    );
    Options {
        args,
        emergency_directory,
        hang_after,
        clipboard,
        config_file,
        restart_args,
    }
}

/// A release build has no dev options, and always uses the system's clipboard (ADR 0074).
#[cfg(not(feature = "dev"))]
fn options(args: Vec<OsString>) -> Options {
    Options {
        args,
        emergency_directory: None,
        hang_after: None,
        clipboard: oso_platform::clipboard::Source::System,
        config_file: None,
        restart_args: Vec::new(),
    }
}

/// Takes `--take-over` from the front of `args`, and with it the pair this process inherited
/// from the instance that started it with `oso-restart`, whose id is the second value: it
/// must be this process's parent (ADR 0133). Without a pair from the parent, exits with an
/// error, having opened nothing.
#[expect(
    clippy::disallowed_macros,
    reason = "a command-line error, printed before logging starts"
)]
fn take_over(mut args: Vec<OsString>) -> (Vec<OsString>, Option<carry::coming::Inherited>) {
    if args
        .first()
        .is_none_or(|arg| arg != carry::going::TAKE_OVER)
    {
        return (args, None);
    }
    args.remove(0);
    match carry::coming::inherited_pair() {
        Ok(taken) => (args, Some(taken)),
        Err(why) => {
            eprintln!(
                "oso: {} needs the pair from a running oso: {why}",
                carry::going::TAKE_OVER
            );
            std::process::exit(2);
        }
    }
}

/// Exits with an error: `oso ctl` and `oso dev` need a dev build.
#[cfg(not(feature = "dev"))]
#[expect(
    clippy::disallowed_macros,
    reason = "a command-line error, printed before logging starts"
)]
fn refuse_dev_tool() -> ! {
    eprintln!("oso ctl and oso dev need a dev build (cargo run -p oso --features dev)");
    std::process::exit(2);
}

/// The number of the dist this oso is, if it is one (ADR 0212). Reads two small files of its app.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
fn dist() -> Option<u32> {
    oso_browser::update::dist_number(&oso_browser::update::own_bundle()?)
}

/// Only the app for macOS is made as a dist.
#[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
const fn dist() -> Option<u32> {
    None
}

/// Prints which oso this is and exits: the version and build, then the program's file.
#[expect(
    clippy::disallowed_macros,
    reason = "command-line output, printed before logging starts"
)]
fn exit_with_version() -> ! {
    println!("{}", arguments::version(dist(), cfg!(feature = "dev")));
    if let Ok(program) = std::env::current_exe() {
        println!("{}", program.display());
    }
    std::process::exit(0);
}

/// Prints the usage, after an error if there is one, and exits: with
/// status 0 for `--help`, 2 for an error.
#[expect(
    clippy::disallowed_macros,
    reason = "command-line output, printed before logging starts"
)]
fn exit_with_usage(error: Option<&str>) -> ! {
    match error {
        None => {
            println!("{USAGE}");
            std::process::exit(0);
        }
        Some(message) => {
            eprintln!("oso: {message}\n{USAGE}");
            std::process::exit(2);
        }
    }
}
