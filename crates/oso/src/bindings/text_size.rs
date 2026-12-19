//! Default key bindings of the commands that zoom the frame's text (ADR 0324): Emacs's `C-x C-`
//! ones, which there scale a buffer, and Meta's, which on macOS is Command.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run. `M--` and `M-0` go on a prefix argument already
/// begun instead ([`super::prefix::BEGUN`]). The keys of one press are also in
/// `terminal::route::zoom_key`.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-x C-+", "text-scale-increase"),
    ("C-x C-=", "text-scale-increase"),
    ("C-x C--", "text-scale-decrease"),
    ("C-x C-0", "text-scale-reset"),
    ("M-+", "text-scale-increase"),
    ("M-=", "text-scale-increase"),
    ("M--", "text-scale-decrease"),
    ("M-0", "text-scale-reset"),
];

/// The commands that zoom, whose keys of one press run whatever is open.
pub const COMMANDS: [&str; 3] = [
    "text-scale-increase",
    "text-scale-decrease",
    "text-scale-reset",
];

#[cfg(test)]
mod tests {
    use oso_core::key::KeySequence;

    use super::{BINDINGS, COMMANDS};
    use crate::terminal::route::zoom_key;

    #[test]
    fn the_keys_kept_are_the_ones_of_one_press_and_each_runs_a_command_that_zooms() {
        for (keys, command) in BINDINGS {
            let sequence: KeySequence = keys.parse().unwrap();
            assert!(COMMANDS.contains(command));
            let alone = matches!(&sequence.0[..], [key] if zoom_key(*key));
            assert_eq!(alone, sequence.0.len() == 1, "{keys}");
        }
        for other in ["M-1", "C--", "s-=", "C-M-0", "M-x"] {
            assert!(!zoom_key(other.parse().unwrap()), "{other}");
        }
    }
}
