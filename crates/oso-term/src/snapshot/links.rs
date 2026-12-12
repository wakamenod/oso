//! What an OSC 8 link's target must be for a snapshot or a copy to carry it (ADR 0120, "OSC 52
//! writes and links, as amended"): UTF-8, at most `limits::LINK_MAX` bytes, with no control,
//! bidi or invisible character, so that what the person is shown and what may open are the same
//! text. Anything else is no link, never cut into another target. A terminal's cells and rows
//! share each target they hold.
//!
//! Must not depend on: the engine, the policy or the thread; this judges bytes it is given.

use std::sync::Arc;

use oso_core::display_map::cell::is_invisible;

use crate::limits;

/// How many recent targets a terminal shares: a row's link runs, and the next rows', mostly
/// hold the same few.
const RECENT: usize = 16;

/// The targets a terminal's links hold, the newest last, for each to be made once.
#[derive(Debug, Default)]
pub(crate) struct Targets {
    recent: Vec<Arc<str>>,
}

impl Targets {
    /// The target `bytes` name, shared with an equal one made before, or `None` if they may
    /// not be one.
    pub(crate) fn get(&mut self, bytes: &[u8]) -> Option<Arc<str>> {
        if let Some(at) = self.recent.iter().position(|t| t.as_bytes() == bytes) {
            let target = self.recent.remove(at);
            self.recent.push(Arc::clone(&target));
            return Some(target);
        }
        let target: Arc<str> = Arc::from(target(bytes)?);
        if self.recent.len() == RECENT {
            self.recent.remove(0);
        }
        self.recent.push(Arc::clone(&target));
        Some(target)
    }
}

/// `bytes` as a target, if they may be one.
pub(crate) fn target(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    let clean = !text.is_empty()
        && text.len() <= limits::LINK_MAX
        && !text.chars().any(|c| c.is_control() || is_invisible(c));
    clean.then_some(text)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{Targets, target};
    use crate::limits;

    #[test]
    fn a_target_is_utf_8_bounded_and_free_of_what_would_hide_or_move_text() {
        assert_eq!(
            target(b"https://example.com/a?b=c"),
            Some("https://example.com/a?b=c")
        );
        assert_eq!(
            target("file:///tmp/日本.txt".as_bytes()),
            Some("file:///tmp/日本.txt")
        );
        assert_eq!(target(b""), None);
        assert_eq!(target(b"https://a\xff"), None, "not UTF-8");
        assert_eq!(target(b"https://a\x07b"), None, "a control character");
        assert_eq!(
            target("https://a\u{202e}moc".as_bytes()),
            None,
            "a bidi control"
        );
        assert_eq!(
            target("https://a\u{200b}b".as_bytes()),
            None,
            "a zero-width one"
        );
        let long = format!("https://a/{}", "x".repeat(limits::LINK_MAX));
        assert_eq!(target(long.as_bytes()), None, "too long");
    }

    #[test]
    fn equal_targets_are_shared_and_the_oldest_go() {
        let mut targets = Targets::default();
        let a = targets.get(b"https://a").expect("a target");
        let again = targets.get(b"https://a").expect("a target");
        assert!(Arc::ptr_eq(&a, &again));
        for n in 0..super::RECENT {
            targets.get(format!("https://{n}").as_bytes());
        }
        let later = targets.get(b"https://a").expect("a target");
        assert!(!Arc::ptr_eq(&a, &later), "pushed out by newer ones");
        assert_eq!(targets.get(b"bad\x00"), None);
    }
}
