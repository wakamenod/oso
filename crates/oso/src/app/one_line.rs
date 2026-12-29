//! Text of others on one plain line, as oso's questions and prompts show it: a site's, a session's
//! or a device's name.
//!
//! Must not depend on: whose text it is.

use oso_core::display_map::cell::is_invisible;

/// Another's text, as a site's or an agent's name, on one line, as a prompt's label shows it: no control, bidi or invisible
/// character, white space folded, at most [`MOST_SAID`] characters, with `…` past them.
pub(in crate::app) fn one_line(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for c in text.chars().filter(|&c| !is_invisible(c)) {
        let c = if c.is_control() || c.is_whitespace() {
            ' '
        } else {
            c
        };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        if count == MOST_SAID {
            out.push('…');
            break;
        }
        out.push(c);
        count += 1;
    }
    out.trim_end().to_owned()
}

/// The most characters of such a text a prompt's label shows.
const MOST_SAID: usize = 300;
