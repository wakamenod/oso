//! LaTeX's heads: `\section` and its kin, and an environment's `\begin`.
//!
//! Must not depend on: `window` or `word`; it reads the bytes of one line.

use super::{Ends, Head};

/// A sectioning command, or the start of an environment, which sits below all of them.
pub(super) fn latex(text: &[u8], indent: usize) -> Option<Head> {
    const SECTIONS: &[&[u8]] = &[
        b"part",
        b"chapter",
        b"section",
        b"subsection",
        b"subsubsection",
        b"paragraph",
        b"subparagraph",
    ];
    let command = text.strip_prefix(b"\\")?;
    if let Some(rest) = command.strip_prefix(b"begin{") {
        let close = rest.iter().position(|&b| b == b'}')?;
        return (close > 0).then(|| Head {
            indent,
            level: SECTIONS.len(),
            ends: Ends::Env(rest[..close].into()),
        });
    }
    let name = command
        .iter()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    let level = SECTIONS
        .iter()
        .position(|section| *section == &command[..name])?;
    let rest = &command[name..];
    let rest = rest.strip_prefix(b"*").unwrap_or(rest);
    matches!(rest.first(), Some(b'{' | b'[')).then_some(Head {
        indent,
        level,
        ends: Ends::Level,
    })
}
