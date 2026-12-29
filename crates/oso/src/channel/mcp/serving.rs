//! `oso mcp`'s command line, and its loop: each request line of stdin answered on stdout, and,
//! between them, the end of the connection to oso and the tries to make it again.
//!
//! Must not depend on: `app`, `dispatch` or the editor, as the bridge itself.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Write};
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Instant;

use oso_platform::control::Socket;
use serde_json::Value;

use super::connecting::{self, Target, connect};
use super::stdin::{Input, QUEUED, spawn_reader};
use super::{Bridge, Connect, MAX_LINE, SESSION_VARIABLE, error, follower, say};

/// Runs `oso mcp` if the command line asks for it, and returns its exit status. `core_dumps`
/// is why turning core dumps off failed, if it did: the bridge holds text it reads.
pub fn main_if_requested(core_dumps: Option<String>) -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|first| first != "mcp") {
        return None;
    }
    if let Some(why) = core_dumps {
        say(&format!("core dumps stay on: {why}"));
    }
    Some(run(args.collect()))
}

/// The options, and serving until stdin ends.
fn run(args: Vec<OsString>) -> i32 {
    let mut pid = None;
    let (mut asks, mut claims) = (false, false);
    #[cfg(feature = "dev")]
    let mut requests: Option<std::path::PathBuf> = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--pid") => match args.next().and_then(|n| n.to_str()?.parse().ok()) {
                Some(n) => pid = Some(n),
                None => return usage("--pid needs a process ID"),
            },
            // A native session's bridge, which claims its session's slots early (ADR 0195).
            Some("--claim") => claims = true,
            // A native session's bridge, whose `claude` asks the person through it, until
            // ADR 0195's S3.
            Some("--permission") => asks = true,
            // The end-to-end flows give requests in a file: a child's stdin is closed.
            #[cfg(feature = "dev")]
            Some("--requests") => match args.next() {
                Some(path) => requests = Some(path.into()),
                None => return usage("--requests needs a file"),
            },
            _ => return usage(&format!("unknown option {arg:?}")),
        }
    }
    let mut target = Target::new(pid);
    // A session's id is short ASCII; anything else names none.
    let session = std::env::var(SESSION_VARIABLE)
        .ok()
        .filter(|id| id.len() <= crate::channel::protocol::MAX_SESSION);
    let mut bridge =
        Bridge::new(Box::new(move || connect(&mut target, Socket::Agent))).for_session(session);
    // A call caught in a restart of the instance `--pid` names is held for its successor.
    if let Some(pid) = pid {
        bridge = bridge
            .holding_with(Box::new(move || connecting::restart_likely(pid)))
            .connecting_again(Box::new(move |was| {
                follower(pid).is_some_and(|next| Some(next) != was)
            }));
    }
    // Only the instance `--pid` names hosts the session the bridge asks for.
    if asks || claims {
        let Some(pid) = pid else {
            return usage("--claim and --permission need --pid");
        };
        let mut target = Target::new(Some(pid));
        let connect: Connect = Box::new(move || connect(&mut target, Socket::Session));
        bridge = match asks {
            true => bridge.with_permission(connect),
            false => bridge.with_claim(connect),
        };
    }
    #[cfg(feature = "dev")]
    if let Some(path) = requests {
        return match std::fs::File::open(&path) {
            Ok(file) => serve(
                &mut bridge,
                Box::new(BufReader::new(file)),
                false,
                io::stdout().lock(),
            ),
            Err(e) => usage(&format!("cannot read {}: {e}", path.display())),
        };
    }
    serve(
        &mut bridge,
        Box::new(BufReader::new(io::stdin())),
        true,
        io::stdout().lock(),
    )
}

fn usage(why: &str) -> i32 {
    say(&format!("{why}\nusage: oso mcp [--pid PID [--claim]]"));
    2
}

/// Answers each request line of `input` on `output`, until `input` ends.
pub(super) fn serve<W: Write>(
    bridge: &mut Bridge,
    input: Box<dyn BufRead + Send>,
    end_is_gone: bool,
    mut output: W,
) -> i32 {
    let (inputs, lines) = match spawn_reader(input, Arc::clone(&bridge.interrupt), end_is_gone) {
        Ok(channel) => channel,
        Err(e) => {
            say(&format!("cannot start reading stdin: {e}"));
            return 1;
        }
    };
    bridge.inputs = Some(inputs);
    loop {
        let input = match bridge.again.due_in(Instant::now()) {
            None => lines.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(due) => lines.recv_timeout(due),
        };
        let response = match input {
            Err(RecvTimeoutError::Timeout) => {
                bridge.connect_again(Instant::now());
                continue;
            }
            Ok(Input::Ended(number)) => {
                bridge.connection_ended(number, Instant::now());
                continue;
            }
            Ok(Input::Line(text)) if text.is_empty() => continue,
            Ok(Input::Line(text)) => bridge.respond(&text),
            Ok(Input::TooLong) => {
                let message = format!("a request line is longer than {MAX_LINE} bytes");
                Some(error(&Value::Null, -32700, &message))
            }
            Ok(Input::End) | Err(_) => return 0,
        };
        let dropped = bridge.interrupt.take_dropped().into_iter().map(|id| {
            let message =
                format!("{QUEUED} requests wait already; send this again once one is answered");
            error(&id, -32000, &message)
        });
        for response in response.into_iter().chain(dropped) {
            if writeln!(output, "{response}")
                .and_then(|()| output.flush())
                .is_err()
            {
                return 0;
            }
        }
        // The agent has the reply that tells it to end its turn (ADR 0151, step 2).
        if let Some(id) = bridge.moved.take() {
            bridge.stop_parent_once_idle(&id);
        }
    }
}
