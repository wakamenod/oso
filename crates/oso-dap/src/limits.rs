//! The bounds on what an adapter sends (ADR 0371), beside those of the framing and the JSON, which
//! are `oso_lsp::limits`': a message of 16 MiB, nested 127 deep, of a million values.
//!
//! Must not depend on: anything else in the crate.

use oso_core::display_map::cell::is_invisible;

/// The most bytes of the name of a command, an event or a reason; a longer one is no known one.
pub const WORD_BYTES_MAX: usize = 64;
/// The most breakpoints of one file, as `oso-core` keeps of a buffer.
pub const BREAKPOINTS_MAX: usize = 1000;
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
/// The longest path read of a source; a longer one is no path.
pub const PATH_BYTES_MAX: usize = 4 << 10;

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
