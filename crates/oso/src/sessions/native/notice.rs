//! What a native session told the person, as the block at the end of its transcript (ADR 0393): a request's
//! form in another colour, as it waits for no answer. Its title is oso's words, and under it stands what the
//! agent said.
//!
//! Must not depend on: the theme, the editor or the UI; a plain function over the notice.
//!
//! - The mark and the title say how it ended, so that no colour is needed to read it, nor to tell it from a
//!   request.
//! - Seen, its ground and its bar go, and its title is quiet: it is news no more.

use super::render::{Face, Rendered};

/// What a session told the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// One line, as [`crate::sessions::tells::words`] made it.
    pub words: String,
    pub failed: bool,
    /// The person saw it.
    pub seen: bool,
}

/// `notice` of a session on `agent`, a blank line above it.
pub fn block(notice: &Notice, agent: &str) -> Rendered {
    let mut out = Rendered::default();
    out.put("\n", None);
    let mark = if notice.failed { "✗ " } else { "✓ " };
    let after = if notice.failed { ": failed" } else { "" };
    if notice.seen {
        out.put(&format!("{mark}{agent} told you{after}\n"), Some(Face::Dim));
        out.put(&format!("  {}\n", notice.words), None);
        return out;
    }
    let marked = if notice.failed {
        Face::TellFailed
    } else {
        Face::TellTitle
    };
    out.put(mark, Some(marked));
    out.put(&format!("{agent} tells you"), Some(Face::TellTitle));
    out.put(after, Some(marked));
    out.put("\n", Some(Face::TellTitle));
    out.put(&format!("  {}\n", notice.words), Some(Face::TellBody));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(failed: bool, seen: bool) -> Rendered {
        let notice = Notice {
            words: "The dist is ready, 14 min".to_owned(),
            failed,
            seen,
        };
        block(&notice, "Claude")
    }

    fn faces(out: &Rendered) -> Vec<(&str, Face)> {
        (out.faces.iter())
            .map(|(range, face)| (&out.text[range.clone()], *face))
            .collect()
    }

    #[test]
    fn it_has_a_title_of_osos_and_the_agents_words_under_it() {
        let out = of(false, false);
        assert_eq!(
            out.text,
            "\n✓ Claude tells you\n  The dist is ready, 14 min\n"
        );
        let wanted = [
            ("✓ ", Face::TellTitle),
            ("Claude tells you", Face::TellTitle),
            ("\n", Face::TellTitle),
            ("  The dist is ready, 14 min\n", Face::TellBody),
        ];
        assert_eq!(faces(&out), wanted);
    }

    #[test]
    fn a_failure_says_so_in_its_mark_and_in_a_word() {
        let out = of(true, false);
        assert!(out.text.starts_with("\n✗ Claude tells you: failed\n"));
        let red: Vec<_> = (faces(&out).into_iter())
            .filter(|(_, face)| *face == Face::TellFailed)
            .map(|(text, _)| text)
            .collect();
        assert_eq!(red, ["✗ ", ": failed"]);
    }

    #[test]
    fn once_seen_it_is_quiet_and_keeps_its_words() {
        for (failed, title) in [
            (false, "✓ Claude told you"),
            (true, "✗ Claude told you: failed"),
        ] {
            let out = of(failed, true);
            assert_eq!(
                out.text,
                format!("\n{title}\n  The dist is ready, 14 min\n")
            );
            assert!(out.faces.iter().all(|(_, face)| *face == Face::Dim));
        }
    }
}
