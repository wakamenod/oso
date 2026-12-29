//! What a shell command wrote, as oso shows it (ADR 0261), and what the echo area says of how
//! it ended.
//!
//! Must not depend on: the editor, threads or processes; these are rules over text.
//!
//! - Output is cleaned by the git log's rule (`vcs::commit::log_lines`): UTF-8 with U+FFFD for
//!   what is not, `\r\n` as `\n`, escape sequences and control characters but tab gone, and
//!   what a carriage return rewrote dropped.
//! - A line longer than [`MAX_LINE`] bytes is broken into lines of at most that.

use crate::vcs::commit::{log_lines, log_rest};

/// The most bytes of a line: a longer one is broken, so that no line costs the UI a frame.
pub(super) const MAX_LINE: usize = 64 * 1024;
/// The most bytes of output said in the echo area: more is shown in a buffer.
const MAX_ECHOED: usize = 1024;
/// The most characters of the command said when an `M-&` ends.
const MAX_COMMAND_SAID: usize = 60;

/// Bytes as they come, made into whole lines to show.
#[derive(Debug, Default)]
pub(in crate::app) struct Decoder {
    /// A line not ended yet.
    partial: Vec<u8>,
}

impl Decoder {
    /// The whole lines that `piece` ends, cleaned; a line past [`MAX_LINE`] is given in parts.
    pub(in crate::app) fn feed(&mut self, piece: &[u8]) -> String {
        let mut out = log_lines(piece, &mut self.partial);
        if self.partial.len() > MAX_LINE {
            out.push_str(&log_rest(&mut self.partial));
        }
        broken(out)
    }

    /// The last line, not ended, cleaned and ended.
    pub(in crate::app) fn finish(&mut self) -> String {
        broken(log_rest(&mut self.partial))
    }
}

/// `text` with each line past [`MAX_LINE`] bytes broken into lines of at most that.
pub(in crate::app) fn broken(text: String) -> String {
    if text.len() <= MAX_LINE || !text.split('\n').any(|line| line.len() > MAX_LINE) {
        return text;
    }
    let mut out = String::with_capacity(text.len() + text.len() / MAX_LINE);
    for (index, mut line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        while line.len() > MAX_LINE {
            let at = line.floor_char_boundary(MAX_LINE);
            out.push_str(&line[..at]);
            out.push('\n');
            line = &line[at..];
        }
        out.push_str(line);
    }
    out
}

/// How a command ended, as the UI thread is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum End {
    /// It exited with this code.
    Code(i32),
    /// A signal ended it, not oso's stop: its name.
    Signal(String),
    /// The person stopped it, or its buffer went.
    Stopped,
    /// `M-!`'s output passed its limit, and it was stopped.
    Cut,
    /// It could not start, or be read: why.
    Failed(String),
}

/// What the echo area says of an `M-!` that wrote nothing.
pub(super) fn no_output(end: &End) -> Option<String> {
    match end {
        End::Code(0) => Some("(Shell command succeeded with no output)".to_owned()),
        End::Code(code) => Some(format!(
            "(Shell command failed with code {code} and no output)"
        )),
        End::Signal(name) => Some(format!("(Shell command killed by signal {name})")),
        End::Stopped | End::Cut | End::Failed(_) => None,
    }
}

/// The one line `text` is, if it fits the echo area: its trailing line break taken off, no
/// other, and at most [`MAX_ECHOED`] bytes.
pub(super) fn one_line(text: &str) -> Option<&str> {
    let line = text.strip_suffix('\n').unwrap_or(text);
    (!line.is_empty() && !line.contains('\n') && line.len() <= MAX_ECHOED).then_some(line)
}

/// What follows a one-line output in the echo area for a failure: `  (exit N)`.
pub(super) fn exit_said(end: &End) -> String {
    match end {
        End::Code(code) if *code != 0 => format!("  (exit {code})"),
        End::Signal(name) => format!("  (signal {name})"),
        _ => String::new(),
    }
}

/// Why a handover refuses while commands run in the buffers `commands` names, and runs of
/// `compile` (ADR 0361) in those `runs` names, each with the keys that stop it. Either may be
/// empty.
pub(in crate::app) fn holds_handover(commands: &str, runs: &str) -> String {
    let command = format!("a shell command runs in {commands}; C-c C-c or C-x k there stops it");
    let run = format!("a run goes on in {runs}; C-c C-k or C-x k there stops it");
    let what = match (commands.is_empty(), runs.is_empty()) {
        (_, true) => command,
        (true, false) => run,
        (false, false) => format!("{command}, and {run}"),
    };
    format!("cannot hand over: {what}")
}

/// The line an `*Async Shell Command*` ends with, in Emacs's words.
pub(in crate::app) fn async_end_line(end: &End) -> String {
    match end {
        End::Code(0) => "Process finished\n".to_owned(),
        End::Code(code) => format!("Process exited abnormally with code {code}\n"),
        End::Signal(name) => format!("Process killed by signal {name}\n"),
        End::Stopped | End::Cut => "Process stopped\n".to_owned(),
        End::Failed(why) => format!("Process could not start: {why}\n"),
    }
}

/// How `end` is said on the row of a composer's command (ADR 0374), and whether it ended well.
pub(in crate::app) fn row_end(end: &End) -> (bool, String) {
    match end {
        End::Code(0) => (true, "done".to_owned()),
        End::Code(code) => (false, format!("exit {code}")),
        End::Signal(name) => (false, format!("killed by {name}")),
        End::Stopped | End::Cut => (false, "stopped".to_owned()),
        End::Failed(why) => (false, format!("could not start: {why}")),
    }
}

/// What the echo area says as an `M-&` ends: `COMMAND: finished.`, the command cut to
/// [`MAX_COMMAND_SAID`] characters.
pub(in crate::app) fn async_end_said(command: &str, end: &End) -> String {
    let command = command.trim();
    let mut said: String = command.chars().take(MAX_COMMAND_SAID).collect();
    if said.len() < command.len() {
        said.push('…');
    }
    let how = match end {
        End::Code(0) => "finished.".to_owned(),
        End::Code(code) => format!("exited abnormally with code {code}."),
        End::Signal(name) => format!("killed by signal {name}."),
        End::Stopped | End::Cut => "stopped.".to_owned(),
        End::Failed(why) => format!("could not start: {why}"),
    };
    format!("{said}: {how}")
}

/// The name of signal `number`, as `kill -l` gives the common ones, else its number.
pub(super) fn signal_name(number: i32) -> String {
    let name = match number {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        6 => "SIGABRT",
        9 => "SIGKILL",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        _ => return number.to_string(),
    };
    name.to_owned()
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
