//! How a session of opencode's starts (ADR 0341, step 6.6): `opencode acp`, with oso's
//! configuration and plugin for this process alone, and pipes for its stream.
//!
//! Must not depend on: `app` or the UI thread; it runs on the session's start thread.
//!
//! - **It spawns a process:** the person's own `opencode`, found as their `claude` is, never
//!   installed or updated by oso.
//! - **It does not start unless oso can be asked:** the sessions' socket listens first, which this
//!   thread waits for, so that the UI thread never does.
//! - **It starts through its session host** where the order says so (ADR 0341, step 7.4). If the host fails, a new
//!   session starts without one; a resume does not, as what the host started may still run in its conversation.
//! - It has no Remote Control.
//! - **A resume** (step 7.1) opens the conversation there is already, by a load where its earlier turns are
//!   to be shown (step 7.2), writes it nothing, and starts under what gates it now. Claude Code's registry of
//!   live sessions knows none of opencode's, so it is not asked.
//! - **A worker of a space's** (step 9.4) reads the directories its start named unasked, those that passed the checks
//!   Claude Code's pass.
//! - What gates a native session gates it too, looked at again just before (`still_gated`).

#[cfg(unix)]
pub mod earlier;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oso_core::buffer::BufferId;
use oso_platform::process::{self, Executable, Sink, Source, Spawn};

#[cfg(unix)]
use super::runs::{start_blob, through_host};
use super::{Kind, NativeOrder, Order, Started};
use crate::sessions::driver::opencode::config::{
    self, ARGUMENTS, FLAGS_VARIABLE, Parts, Permissions, SET, Tools,
};
use crate::sessions::driver::opencode::plugin;
use crate::sessions::driver::opencode::reader::Reader;
use crate::sessions::driver::talk::Talk;
use crate::sessions::identity::SessionId;
use crate::sessions::launch::{self, Launch};
use crate::sessions::stream::{Stream, leads};

/// How long a start waits for the sessions' socket.
const SOCKET_WAIT: Duration = Duration::from_secs(5);

/// The sessions' socket, once it listens: where it is, or why it does not.
#[derive(Debug)]
pub struct Listening(pub Receiver<Result<PathBuf, String>>);

impl Listening {
    /// Where the socket is, within `wait`.
    ///
    /// # Errors
    ///
    /// Why nothing could ask the person.
    fn wait(&self, wait: Duration) -> Result<PathBuf, String> {
        let why = match self.0.recv_timeout(wait) {
            Ok(Ok(path)) => return Ok(path),
            Ok(Err(why)) => why,
            Err(RecvTimeoutError::Timeout) => "it took too long".to_owned(),
            Err(RecvTimeoutError::Disconnected) => "it was given up".to_owned(),
        };
        Err(format!(
            "opencode could not ask you anything, as oso's socket for sessions did not start: {why}"
        ))
    }
}

/// What a start of opencode's needs beside a native one's.
#[derive(Debug)]
pub struct Opencode {
    /// `[sessions] opencode`, an absolute path.
    pub program: Option<PathBuf>,
    pub socket: Listening,
    pub permissions: Permissions,
    pub tools: Tools,
    /// The conversation it resumes, as opencode names it.
    pub conversation: Option<String>,
    /// Whether opencode sends that conversation's earlier turns, as the rows hold none of them.
    pub earlier: bool,
}

/// What is said of a session on opencode where it does not start.
const NOT_MEASURED: &str = "oso starts opencode only on macOS so far, as it is not tested with it on \
                            this system; [sessions] driver = \"claude\" starts Claude Code";

/// Why no session starts on opencode on `os`, as `std::env::consts::OS` names it, if none does: how its
/// processes end and what asks was measured on macOS alone (ADR 0341, step 6).
pub fn refused_on(os: &str) -> Option<&'static str> {
    (os != "macos").then_some(NOT_MEASURED)
}

/// The program that starts session `id` as `order` says, in `shell`, and the variables oso sets
/// for it, `gated` by a space or not, with the directories it also `reads`, each checked just now. The
/// plugin's file is made ready first, in oso's state directory.
///
/// # Errors
///
/// Why it does not start.
pub(super) fn launch_of(
    order: &Order,
    opencode: &Opencode,
    id: &SessionId,
    shell: &Executable,
    (gated, reads): (bool, &[PathBuf]),
) -> Result<(Launch, Vec<(String, OsString)>), String> {
    let failed = |why: &str| format!("The session did not start: {why}");
    if let Some(why) = refused_on(std::env::consts::OS) {
        return Err(failed(why));
    }
    // The app asks for no other: a fork or a space's start would run without what it needs.
    let kind = match order.kind {
        Kind::New => opencode.conversation.is_none(),
        Kind::Resume(_) => opencode.conversation.is_some(),
        Kind::Fork(_) => false,
    };
    let in_space = (order.space.as_ref()).is_some_and(|space| space.in_space_directory);
    if !kind || in_space || gated {
        return Err(failed(
            "on opencode, oso only starts a session or resumes one, outside a space's directory",
        ));
    }
    let program = launch::configured_opencode(opencode.program.as_deref())?;
    let oso =
        std::env::current_exe().map_err(|e| failed(&format!("oso cannot find itself: {e}")))?;
    let state = (order.state.as_deref()).ok_or_else(|| failed("oso has no state directory"))?;
    let plugin = plugin::ready(state)
        .map_err(|e| failed(&format!("oso's plugin for opencode is not in place: {e}")))?;
    let socket = opencode
        .socket
        .wait(SOCKET_WAIT)
        .map_err(|why| failed(&why))?;
    let set = config::variables(&Parts {
        oso: &oso,
        oso_pid: std::process::id(),
        session: id,
        plugin: &plugin,
        socket: &socket,
        permissions: opencode.permissions,
        tools: opencode.tools,
        reads,
    })
    .map_err(|_| failed("a path oso gives opencode is not UTF-8"))?;
    let args = ARGUMENTS.map(OsString::from).to_vec();
    let launch = launch::launch_opencode(shell, program.as_ref(), args, order.project.as_deref())
        .map_err(|e| failed(&e.to_string()))?;
    Ok((launch, set))
}

/// Starts it in `directory`, with `set` beside what it inherits, and `brief` as its first message,
/// which goes once the session is open and the plugin's word stands.
pub(super) fn start(
    launch: &Launch,
    (directory, project): (&Path, Option<&Path>),
    set: &[(String, OsString)],
    brief: Option<String>,
    given: NativeOrder,
) -> std::io::Result<(BufferId, Started)> {
    // opencode is told it in JSON: another spelling could be another directory.
    let told = (directory.to_str()).ok_or_else(|| {
        std::io::Error::other("its directory's name is not UTF-8, which opencode cannot be told")
    })?;
    let names = launch::opencode_inherit(&given.settings.env, &given.env, &SET);
    let inherit: Vec<&str> = names.iter().map(String::as_str).collect();
    let passed = given.settings.env.iter().chain(&given.env);
    let passed = (passed.into_iter().any(|name| name == FLAGS_VARIABLE))
        .then(|| std::env::var_os(FLAGS_VARIABLE));
    let flags = config::flags(passed.flatten());
    let set: Vec<(&str, &OsStr)> = (set.iter())
        .map(|(name, value)| (name.as_str(), value.as_os_str()))
        .chain([(FLAGS_VARIABLE, flags.as_os_str())])
        .collect();
    // The first message goes through the reader, not as the stream's own.
    #[cfg(unix)]
    let resumes = (given.opencode.as_ref()).is_some_and(|opencode| opencode.conversation.is_some());
    let earlier = (given.opencode.as_ref()).is_some_and(|opencode| opencode.earlier);
    let hooked =
        (given.opencode.as_ref()).is_some_and(|opencode| opencode.permissions == Permissions::Ask);
    let conversation = (given.opencode.as_ref()).and_then(|opencode| opencode.conversation.clone());
    #[cfg(unix)]
    let hosted = {
        let blob = start_blob(&set, &given, brief.as_deref());
        through_host(
            launch,
            (directory, project),
            (&inherit, &set),
            &blob,
            given.host,
        )
    };
    let reader = Reader::new(told.to_owned(), conversation)
        .with_earlier(earlier)
        .hooked(hooked)
        .starting(brief);
    let talk = Talk::Opencode(Arc::new(Mutex::new(reader)));
    let out = leads::looking(directory, project, given.out);
    #[cfg(unix)]
    match hosted {
        Ok(Some(connected)) => {
            let stream = Stream::through(talk, connected, None, out)?;
            return Ok((given.buffer, Started::Native(stream)));
        }
        Ok(None) => {}
        // What the host started may still run, in the same conversation.
        Err(e) if resumes => {
            return Err(std::io::Error::other(format!(
                "its host did not start it ({e}). Resume it again"
            )));
        }
        Err(e) => log::warn!("the session's host did not start it, so oso does: {e}"),
    }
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
        // The project's path is among them: none of them reaches the log.
        args_logged: false,
    })?;
    let stream = Stream::run(talk, child, None, out)?;
    Ok((given.buffer, Started::Native(stream)))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::{Listening, refused_on};

    /// Where opencode was not measured nothing starts, and the reason names what does start.
    #[test]
    fn opencode_starts_on_macos_alone() {
        assert_eq!(refused_on("macos"), None);
        for os in ["linux", "windows", "freebsd"] {
            let why = refused_on(os).unwrap();
            assert!(why.contains("only on macOS"), "{why}");
            assert!(why.contains("driver = \"claude\""), "{why}");
        }
    }

    /// Nothing starts that could not ask the person: no path, and the reason.
    #[test]
    fn a_start_waits_for_the_socket_and_without_it_says_why() {
        let said = |sent: Option<Result<PathBuf, String>>, held: bool| {
            let (sender, receiver) = mpsc::channel();
            if let Some(sent) = sent {
                sender.send(sent).unwrap();
            }
            let _held = held.then_some(sender);
            Listening(receiver).wait(Duration::from_millis(20))
        };
        let path = PathBuf::from("/run/1-session.sock");
        assert_eq!(said(Some(Ok(path.clone())), true), Ok(path));
        for (sent, held, why) in [
            (Some(Err("no room".to_owned())), true, "no room"),
            (None, true, "it took too long"),
            (None, false, "it was given up"),
        ] {
            let refused = said(sent, held).unwrap_err();
            assert_eq!(
                refused,
                format!(
                    "opencode could not ask you anything, as oso's socket for sessions did not \
                     start: {why}"
                )
            );
        }
    }
}
