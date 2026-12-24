//! Where no completion is asked for in a Dockerfile (ADR 0349): in a `FROM`, as docker-langserver
//! looks an image's tags up on Docker Hub there, which would send the image's name out.
//!
//! Must not depend on: the servers, the editor or a tree; it reads the text itself.
//!
//! - It errs toward `true`. It reads up from the cursor's line over the lines that may join it, by
//!   `\` or a backtick whatever `# escape=` says, and over blank lines and comments between; one
//!   that may start a `FROM` ends the matter. So a heredoc's line that starts with `FROM` counts.
//! - It reads at most [`REACH`] bytes back. An instruction that starts farther away counts.

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;

/// The most bytes read before the cursor.
const REACH: usize = 64 << 10;
/// The most bytes kept of what follows a line, and read after the cursor: more than
/// `ONBUILD FROM` takes.
const HEAD: usize = 64;

/// Whether `offset` of `text`, a Dockerfile's, may be in a `FROM` instruction.
pub(super) fn may_be_in_from(text: &Rope, offset: usize) -> bool {
    let offset = text.clip_offset(offset, Bias::Left);
    let start = text.clip_offset(offset.saturating_sub(REACH), Bias::Left);
    let end = text.clip_offset(offset.saturating_add(HEAD), Bias::Left);
    let read = |range| text.chunks_in_range(range).collect::<String>();
    let mut before = read(start..offset);
    // The rest of the cursor's line: the word there may be a `FROM`'s start.
    let rest = read(offset..end);
    before.push_str(rest.split(['\n', '\r']).next().unwrap_or_default());

    let mut after = String::new();
    let mut lines = before.split(['\n', '\r']).rev().enumerate().peekable();
    while let Some((up, line)) = lines.next() {
        if lines.peek().is_none() && start > 0 {
            // A line cut at the reach.
            return true;
        }
        let body = line.trim_matches(is_blank);
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        if up > 0 && !body.ends_with(is_escape) {
            return false;
        }
        let body = body.trim_end_matches(is_escape);
        let joined = format!("{}{after}", &body[..body.floor_char_boundary(HEAD)]);
        if starts_from(body) || starts_from(&joined) {
            return true;
        }
        after = joined;
        after.truncate(after.floor_char_boundary(HEAD));
    }
    false
}

/// What joins a line to the next at its end, whichever the file says.
fn is_escape(c: char) -> bool {
    matches!(c, '\\' | '`')
}

/// A blank, or a byte order mark.
fn is_blank(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// Whether `text` starts with the word `FROM`, in any case, after an `ONBUILD` too.
fn starts_from(text: &str) -> bool {
    let after_onbuild = word(text, "ONBUILD").map(|rest| rest.trim_start_matches(is_blank));
    word(after_onbuild.unwrap_or(text), "FROM").is_some()
}

/// What follows `name`, in any case, if `text` starts with that word and not a longer one.
fn word<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let (start, rest) = text.split_at_checked(name.len())?;
    let ends = !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
    (ends && start.eq_ignore_ascii_case(name)).then_some(rest)
}

#[cfg(test)]
mod tests;
