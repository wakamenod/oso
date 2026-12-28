//! `oso hook ran --pid PID`: the hook that tells oso of a worker's commands (ADR 0352, section 5).
//! `sessions::settings` installs it for a session that another session started, in Claude Code's own interface.
//!
//! Must not depend on: `app`, `dispatch` or the file system, but for the socket the channel's client opens; it
//! starts nothing.
//!
//! - **It only tells:** it prints nothing on its standard output, and ends with status 0 whatever fails, so
//!   that it can change no call. Claude Code runs it in the background.
//! - It names no session: oso knows it by its parent.

use std::ffi::OsString;
use std::io::{self, Read, Write as _};
use std::time::{SystemTime, UNIX_EPOCH};

use super::line;
use crate::channel::ran::tell;
use crate::sessions::driver::hooks;
use crate::sessions::report::record::{Told, What};

/// The arguments after oso's own path that run the hook; oso's process id follows.
pub const HOOK: [&str; 3] = ["hook", "ran", "--pid"];

/// The most bytes of hook input read. More is told as not read.
const MAX_INPUT: usize = 8 << 20;

/// Runs the hook if oso's arguments ask for it, and returns its exit status.
pub fn main_if_requested() -> Option<i32> {
    let now = SystemTime::now();
    let pid = asked(std::env::args_os().skip(1))?;
    let Some(pid) = pid else {
        let _ = writeln!(io::stderr(), "usage: oso {} PID", HOOK.join(" "));
        // Not 2, with which a hook denies the call.
        return Some(1);
    };
    let at = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let at = u64::try_from(at.as_millis()).unwrap_or(u64::MAX);
    // With no oso there, nothing hears it, and nobody reads what a hook says.
    if let Some(what) = heard(io::stdin().lock()) {
        let _ = tell(pid, &line::write(&Told { at, what }));
    }
    Some(0)
}

/// Whether `args` ask for this hook, and if so, for which oso.
fn asked(args: impl Iterator<Item = OsString>) -> Option<Option<u32>> {
    let args: Vec<_> = args.take(HOOK.len() + 2).collect();
    if args.len() < 2 || args[0] != HOOK[0] || args[1] != HOOK[1] {
        return None;
    }
    let pid = match args.as_slice() {
        [_, _, flag, pid] if flag == HOOK[2] => pid.to_str().and_then(|pid| pid.parse().ok()),
        _ => None,
    };
    Some(pid)
}

/// What `input` tells, `None` if nothing.
fn heard(input: impl Read) -> Option<What> {
    let mut bytes = Vec::new();
    // One byte more tells one that is too long.
    let read = (input.take(MAX_INPUT as u64 + 1)).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > MAX_INPUT {
        return Some(What::Unread);
    }
    hooks::told(&bytes)
}

#[cfg(test)]
mod tests {
    use super::{HOOK, MAX_INPUT, What, asked, heard};

    #[test]
    fn it_runs_only_when_it_is_asked_for_by_its_own_name() {
        let asks = |line: &str| asked(line.split_whitespace().map(Into::into));
        assert_eq!(asks(&format!("{} 77", HOOK.join(" "))), Some(Some(77)));
        for wrong in [
            "hook ran",
            "hook ran 77",
            "hook ran --pid x",
            "hook ran --pid 77 78",
        ] {
            assert_eq!(asks(wrong), Some(None), "{wrong}");
        }
        for other in ["", "hook", "hook deny-worktree", "mcp ran", "file.txt"] {
            assert_eq!(asks(other), None, "{other}");
        }
    }

    #[test]
    fn an_input_too_long_is_told_as_not_read() {
        let mut input = br#"{"hook_event_name":"Stop"}"#.to_vec();
        input.resize(MAX_INPUT, b' ');
        assert_eq!(heard(input.as_slice()), None);
        input.push(b' ');
        assert_eq!(heard(input.as_slice()), Some(What::Unread));
    }
}
