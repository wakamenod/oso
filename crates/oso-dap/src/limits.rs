//! The bounds on what an adapter sends (ADR 0371), beside those of the framing and the JSON, which
//! are `oso_lsp::limits`': a message of 16 MiB, nested 127 deep, of a million values.
//!
//! Must not depend on: anything else in the crate.

use std::time::Duration;

use oso_core::display_map::cell::is_invisible;

/// The most bytes of the name of a command, an event or a reason; a longer one is no known one.
pub const WORD_BYTES_MAX: usize = 64;
/// The most breakpoints of one file, as `oso-core` keeps of a buffer.
pub const BREAKPOINTS_MAX: usize = 1000;
/// The most filters for exceptions read of what an adapter can do; the rest are dropped.
pub const FILTERS_MAX: usize = 64;
/// The most breakpoints read of a stop; the rest are dropped.
pub const HIT_MAX: usize = 64;
/// The most threads read of an answer; the rest are dropped.
pub const THREADS_MAX: usize = 1000;
/// The most frames asked for at once, and read of an answer.
pub const FRAMES_MAX: usize = 50;
/// The most scopes read of a frame.
pub const SCOPES_MAX: usize = 32;
/// The most variables asked for at once, and read of an answer.
pub const VARIABLES_MAX: usize = 100;
/// The most bytes shown of a name: a thread's, a frame's, a scope's or a variable's.
pub const NAME_BYTES_MAX: usize = 256;
/// The most bytes shown of a variable's type.
pub const TYPE_BYTES_MAX: usize = 1 << 10;
/// The most bytes shown of a variable's value.
pub const VALUE_BYTES_MAX: usize = 4 << 10;
/// The most bytes shown of what an adapter says for the person: why it failed or stopped.
pub const WORDS_BYTES_MAX: usize = 4 << 10;
/// The most bytes of an expression that the person typed.
pub const EXPRESSION_BYTES_MAX: usize = 1 << 10;
/// The longest path read of a source; a longer one is no path.
pub const PATH_BYTES_MAX: usize = 4 << 10;

/// The most files whose breakpoints a session holds.
pub const FILES_MAX: usize = 1000;
/// The most questions about a stop that wait for their answers at once.
pub const ASKS_MAX: usize = 64;
/// The most messages that wait to be written; past it the adapter does not read, and the session ends.
pub const WRITES_MAX: usize = 2048;
/// The most messages read that the session has not looked at yet; the reader then waits, and so does
/// an adapter that writes on.
pub const READS_MAX: usize = 4;
/// The window in which an adapter's messages are counted, but for a program's output.
pub const FLOOD_WINDOW: Duration = Duration::from_secs(10);
/// The most of them within [`FLOOD_WINDOW`]; past it the session ends.
pub const FLOOD_MESSAGES_MAX: usize = 10_000;
/// The most bytes of output that wait for the UI; the oldest go.
pub const OUTPUT_BYTES_MAX: usize = 8 << 20;
/// The most changed breakpoints that wait for the UI; the rest are let go.
pub const MOVED_MAX: usize = 1000;
/// The most refused requests told to the UI at once.
pub const REFUSED_MAX: usize = 16;
/// The most bytes kept of an adapter's error stream, the last ones.
pub const ERRORS_BYTES_MAX: usize = 256 << 10;
/// The most lines of it that are told at the end, the last ones.
pub const ERROR_LINES_MAX: usize = 20;
/// The most processes noted as an adapter's, itself left out.
pub const PROCESSES_MAX: usize = 256;

// The waits reach a session as `session::Waits`, whose `Default` is these; tests pass shorter ones.

/// How long `initialize` may take.
pub const INITIALIZE_WAIT: Duration = Duration::from_secs(60);
/// How long an adapter that connects to oso has to do so.
pub const CALL_WAIT: Duration = Duration::from_secs(60);
/// How long an answer about a stop may take, and a pause.
pub const ANSWER_WAIT: Duration = Duration::from_secs(10);
/// How long each step of the end may take: the adapter's answer to `disconnect`, its own end once its
/// input is closed, its end after `SIGTERM`, and after `SIGKILL`.
pub const END_WAIT: Duration = Duration::from_secs(5);
/// How often the session looks whether its adapter still runs, as something else may hold its output
/// open.
pub const ALIVE_INTERVAL: Duration = Duration::from_millis(500);
/// How often at most the session looks for the processes that its adapter started, but at the end. One
/// put off is made up for within [`ALIVE_INTERVAL`].
pub const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// `text` as one line of at most `max` bytes, `…` at its end if it was cut, with each character that
/// no eye sees written out, `\n` and `\u{202e}` as examples. So no value can break a row, hide a
/// part of itself or turn it round.
pub fn shown(text: &str, max: usize) -> String {
    const CUT: char = '…';
    // What is written out is longer than what came, so the bound is on what goes out.
    let mut out = String::with_capacity(text.len().min(max));
    let mut whole = 0;
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || is_invisible(c) => out.extend(c.escape_unicode()),
            c => out.push(c),
        }
        if out.len() > max {
            out.truncate(whole);
            if max >= CUT.len_utf8() {
                out.push(CUT);
            }
            return out;
        }
        // The last end from which there is still room for the mark.
        if out.len() + CUT.len_utf8() <= max {
            whole = out.len();
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests;
