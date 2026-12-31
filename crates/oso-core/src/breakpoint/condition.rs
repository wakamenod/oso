//! The condition of a breakpoint (ADR 0371): what the person typed, for a debugger to work out each time the
//! program passes there.
//!
//! Must not depend on: `buffer`, `editor` or `window`, or a debugger; nothing here reads what it means.

use std::sync::Arc;

/// The most bytes of a condition.
const MAX_BYTES: usize = 1024;

/// A breakpoint's condition: one line of at most 1,024 bytes, with no control character. It can hold a secret,
/// so no `Debug` output has it.
#[derive(Clone, PartialEq, Eq)]
pub struct Condition(Arc<str>);

impl Condition {
    /// `text` without the blanks around it, `None` if it is no condition.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        let good = !text.is_empty()
            && text.len() <= MAX_BYTES
            && !text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'));
        good.then(|| Self(text.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Condition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Condition({} bytes)", self.0.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_condition_is_one_line_within_its_bound_and_not_in_debug_output() {
        let of = |text: &str| Condition::new(text).map(|of| of.as_str().to_owned());
        assert_eq!(of("  i == 5 \n").as_deref(), Some("i == 5"));
        for bad in ["", "  ", "a\nb", "a\tb", "a\u{2028}b"] {
            assert_eq!(of(bad), None, "{bad:?}");
        }
        assert!(of(&"x".repeat(MAX_BYTES)).is_some());
        assert_eq!(of(&"x".repeat(MAX_BYTES + 1)), None);
        let secret = Condition::new("pin == 4711").unwrap();
        assert_eq!(format!("{secret:?}"), "Condition(11 bytes)");
    }
}
