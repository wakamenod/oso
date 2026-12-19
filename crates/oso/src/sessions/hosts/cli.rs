//! `oso hosts` (ADR 0312, section 8, step 6b), in every build: from a shell, while no oso
//! runs or while one does, it lists the native sessions' hosts in oso's private directory, and
//! `oso hosts stop PID…` or `--all` stops them. It opens no window, and never attaches, reads a
//! stream or writes a line.
//!
//! Must not depend on: `app` or a window; it looks at the hosts and signals the ones the person
//! says `y` to.
//!
//! - A stop asks `y` on the terminal for each host, and is refused with no terminal to ask on.
//! - It is refused for a host this process runs under, and so under its `claude` (ADR 0312,
//!   section 4): a session never stops its own host so.
//! - A host is stopped by `SIGTERM`, only while it is still the process that started when its
//!   look said (`super::stop`), and only one proven a host (`Seen::stoppable`).

use std::io::{self, BufRead, IsTerminal as _, Write};

use super::{ENDS_BY_ITSELF, Known, Seen, about, look_all, row, state_dir, stop, under};

/// The word that runs this instead of the editor.
const NAME: &str = "hosts";

const USAGE: &str = "usage: oso hosts                list the native sessions' hosts
       oso hosts stop PID...    stop these hosts, each after a question
       oso hosts stop --all     stop every host, each after a question";

/// What `oso hosts` was asked.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    List,
    Stop(Vec<u32>),
    StopAll,
}

/// Runs `oso hosts` if oso was started as it: its exit status.
pub(crate) fn main_if_requested() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|first| first != NAME) {
        return None;
    }
    let rest: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    let (out, errors) = (&mut io::stdout().lock(), &mut io::stderr().lock());
    let Some(asked) = parse(&rest) else {
        let _ = writeln!(errors, "{USAGE}");
        return Some(2);
    };
    let Some(program) = crate::sessions::stream::host::beside() else {
        let _ = writeln!(errors, "oso hosts: oso's own executable could not be found");
        return Some(1);
    };
    let seen = match look_all(crate::sessions::stream::host::versions(), &program) {
        Ok(seen) => seen,
        // No private directory: no host has run.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            let _ = writeln!(
                errors,
                "oso hosts: the private directory could not be read: {e}"
            );
            return Some(1);
        }
    };
    let known = Known {
        state_dir: state_dir().ok(),
        ..Known::default()
    };
    let pids = match asked {
        Asked::List => return Some(list(&seen, &known, out)),
        Asked::Stop(pids) => pids,
        Asked::StopAll => seen.iter().map(|seen| seen.pid).collect(),
    };
    let mut person = Person {
        terminal: io::stdin().is_terminal() && io::stderr().is_terminal(),
        input: io::stdin().lock(),
    };
    Some(stop_these(&pids, &seen, &known, &mut person, errors))
}

/// What the words after `hosts` ask, or `None` for a usage that is not.
fn parse(args: &[String]) -> Option<Asked> {
    match args {
        [] => Some(Asked::List),
        [stop, all] if stop == "stop" && all == "--all" => Some(Asked::StopAll),
        [stop, pids @ ..] if stop == "stop" && !pids.is_empty() => pids
            .iter()
            .map(|pid| pid.parse().ok().filter(|&pid| pid > 1))
            .collect::<Option<Vec<u32>>>()
            .map(Asked::Stop),
        _ => None,
    }
}

fn list(seen: &[Seen], known: &Known, out: &mut impl Write) -> i32 {
    let text = if seen.is_empty() {
        "No session hosts.\n".to_owned()
    } else {
        seen.iter().map(|seen| row(seen, known) + "\n").collect()
    };
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// Who answers a stop's question.
trait Answers {
    /// Whether there is a terminal to ask on.
    fn can_ask(&self) -> bool;
    /// Whether the answer to the question just asked is yes.
    fn yes(&mut self) -> bool;
}

/// The person, at the terminal's standard input.
struct Person<R> {
    terminal: bool,
    input: R,
}

impl<R: BufRead> Answers for Person<R> {
    fn can_ask(&self) -> bool {
        self.terminal
    }

    fn yes(&mut self) -> bool {
        let mut line = String::new();
        self.input.read_line(&mut line).is_ok()
            && matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    }
}

/// Stops each of `pids` the person says `y` to, of the hosts `seen`; the exit status: 0 when
/// every one asked about was stopped or kept by the person's word, 1 otherwise.
fn stop_these(
    pids: &[u32],
    seen: &[Seen],
    known: &Known,
    person: &mut impl Answers,
    say: &mut impl Write,
) -> i32 {
    if pids.is_empty() {
        let _ = writeln!(say, "No session hosts.");
        return 0;
    }
    if !person.can_ask() {
        let _ = writeln!(
            say,
            "oso hosts: a stop asks on a terminal, and there is none"
        );
        return 1;
    }
    let mut status = 0;
    for &pid in pids {
        let Some(host) = seen.iter().find(|seen| seen.pid == pid) else {
            let _ = writeln!(say, "oso hosts: {pid} is no session host");
            status = 1;
            continue;
        };
        if under(pid) {
            let _ = writeln!(say, "oso hosts: {pid}: this runs under that host's claude");
            status = 1;
            continue;
        }
        let Some(started) = host.stoppable() else {
            let _ = writeln!(
                say,
                "oso hosts: {pid}: not stopped, as it was not proven a session host, or when it \
                 started could not be read; {ENDS_BY_ITSELF}"
            );
            status = 1;
            continue;
        };
        let _ = write!(
            say,
            "Stop session host {pid} ({})? It ends its claude. [y/N] ",
            about(host, known)
        );
        let _ = say.flush();
        if !person.yes() {
            continue;
        }
        match stop(pid, started) {
            Ok(()) => {
                let _ = writeln!(say, "Stopping {pid}: it ends its claude, then itself.");
            }
            Err(e) => {
                let _ = writeln!(say, "oso hosts: {pid} was not stopped: {e}");
                status = 1;
            }
        }
    }
    status
}

#[cfg(test)]
mod tests;
