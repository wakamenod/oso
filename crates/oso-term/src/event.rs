//! What a terminal tells the host besides its grid: the events its sequences raise, already
//! judged by the policy, and how it ended (ADR 0120).
//!
//! Must not depend on: the engine or the thread.

use std::io;
use std::process::ExitStatus;
use std::time::Instant;

/// One thing a terminal reports, in the order it happened. Text in it has been cleaned of
/// control, bidi and invisible characters and cut to 256 bytes, except a clipboard write.
#[derive(Debug)]
pub enum Event {
    /// OSC 0, 1 or 2.
    Title(String),
    Bell,
    /// The working directory as the program sent it: OSC 7's `file:` URI, or a plain path
    /// from OSC 9;9 or OSC 1337 `CurrentDir`. At most 4 KiB, UTF-8, no control characters;
    /// whether it names a local directory is the host's to check.
    Directory(String),
    /// OSC 9 or 777.
    Notification {
        title: String,
        body: String,
    },
    /// OSC 9;4.
    Progress(Progress),
    /// OSC 133.
    Prompt(Prompt),
    /// An OSC 52, OSC 5522 or OSC 1337 `Copy` write, for the kill ring, and for the OS
    /// clipboard if the person's input came to the terminal shortly before (ADR 0120, Q8).
    ClipboardWrite {
        /// The text, at most 1 MiB.
        text: String,
        /// When the terminal's thread parsed it: a snapshot may be held back (a synchronized
        /// update) or taken late (a terminal no window shows), so the host times it by this.
        at: Instant,
    },
    /// A paste of `lines` lines (as `str::lines` counts them, CR and CRLF read as LF) was not
    /// sent: it was not allowed lines, and the program had bracketed paste off when its
    /// thread wrote it, as when the program turned the mode off after the UI asked.
    PasteRefused {
        lines: usize,
    },
    /// What [`crate::Terminal::send_unless_busy`] queued was not sent: when its thread came to
    /// write it, the program read a password or a job held the foreground.
    NotSent(Busy),
    /// The terminal ended; nothing follows.
    Ended(End),
}

/// OSC 9;4's states, with the percent where one was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Remove,
    Set(u8),
    Error(Option<u8>),
    Indeterminate,
    Paused(Option<u8>),
}

/// What kept [`crate::Terminal::send_unless_busy`]'s bytes from the program, as its thread saw
/// it just before it would have written them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    /// The program reads a password, or the PTY's flags could not be read.
    Password,
    /// A job other than the child holds the terminal's foreground.
    Job,
}

/// OSC 133's marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// `A`: a prompt starts.
    Start,
    /// `B`: the prompt's input starts.
    Input,
    /// `C`: a command's output starts.
    Output { command: Option<String> },
    /// `D`: the command ended.
    End { exit: Option<i32> },
}

/// How a terminal ended.
#[derive(Debug)]
pub enum End {
    /// The child exited, with this status.
    Exited(ExitStatus),
    /// The terminal's end came without a status: the child outlived its terminal by more
    /// than 2 s, or its handle was dropped.
    Closed,
    /// The terminal could not start, or its thread failed.
    Failed(io::Error),
}
