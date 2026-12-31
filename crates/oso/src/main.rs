//! The oso binary and tip crate: commands, default keymaps and the glue
//! that wires `oso-core`, `oso-render` and `oso-platform` to the window
//! (ADR 0004).
//!
//! Must not depend on: wgpu or OS bindings directly; they stay in the library
//! crates (ADR 0038).

mod app;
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
use emergency::Emergency;

const USAGE: &str = "usage: oso [--no-config] [FILE]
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
    let (file, read_config) = match parse_args(args) {
        Ok(Invocation::Help) => exit_with_usage(None),
        Ok(Invocation::Open { file, config }) => (file, config),
        Err(message) => exit_with_usage(Some(&message)),
    };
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
        // Loading starts before the window exists, so the file is read while
        // the GPU starts up.
        if let Some(file) = file {
            app.open(file);
        }
        app
    });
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

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
enum Invocation {
    Help,
    /// Open the editor, visiting a file if one is given, with the user configuration file unless
    /// `--no-config` says not to (ADR 0108).
    Open {
        file: Option<PathBuf>,
        config: bool,
    },
}

/// Parses `oso [--no-config] [FILE]`. `--` ends the options, so a file named `-x` can be
/// opened as `oso -- -x`.
fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Invocation, String> {
    let mut file = None;
    let mut config = true;
    let mut options = true;
    for arg in args {
        if options && arg == "--" {
            options = false;
        } else if options && (arg == "-h" || arg == "--help") {
            return Ok(Invocation::Help);
        } else if options && arg == "--no-config" {
            config = false;
        } else if options && arg.to_string_lossy().starts_with('-') && arg != "-" {
            return Err(format!("unknown option {}", arg.to_string_lossy()));
        } else if file.is_some() {
            return Err("only one file can be opened".into());
        } else {
            file = Some(PathBuf::from(arg));
        }
    }
    Ok(Invocation::Open { file, config })
}

#[cfg(test)]
mod tests {
    use super::{Invocation, parse_args};
    use std::path::PathBuf;

    fn parse(args: &[&str]) -> Result<Invocation, String> {
        parse_args(args.iter().map(Into::into))
    }

    fn open(file: Option<&str>, config: bool) -> Result<Invocation, String> {
        Ok(Invocation::Open {
            file: file.map(PathBuf::from),
            config,
        })
    }

    #[test]
    fn parses_an_optional_file() {
        assert_eq!(parse(&[]), open(None, true));
        assert_eq!(parse(&["notes.md"]), open(Some("notes.md"), true));
        assert_eq!(parse(&["--", "-x"]), open(Some("-x"), true));
        assert_eq!(parse(&["--help"]), Ok(Invocation::Help));
    }

    #[test]
    fn no_config_starts_with_the_defaults_in_every_build() {
        assert_eq!(parse(&["--no-config"]), open(None, false));
        assert_eq!(parse(&["--no-config", "a"]), open(Some("a"), false));
        assert_eq!(
            parse(&["--", "--no-config"]),
            open(Some("--no-config"), true)
        );
    }

    #[test]
    fn rejects_options_and_extra_files() {
        assert_eq!(parse(&["-q"]), Err("unknown option -q".into()));
        assert_eq!(
            parse(&["a", "b"]),
            Err("only one file can be opened".into())
        );
    }
}
