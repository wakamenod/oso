//! What becomes of a clipboard write a terminal's program sent (OSC 52, OSC 5522, OSC 1337
//! `Copy`; ADR 0120, Q8 as amended): it always goes to the kill ring, and to the OS clipboard
//! too when the person's input came to that terminal at most 2 s before the write was
//! parsed. A write that came without it takes the place of the program's last such write while
//! that is still the newest kill, so a program that writes again and again holds one entry.
//! The person's input is what they type or press there: keys, an input method's text, and
//! mouse button presses and releases sent to the program, as a `tmux` or `vim` copy by mouse
//! ends in one. A paste, the wheel and what oso sends itself (the floating terminal's `cd`, a
//! session's sends) are not.
//!
//! Must not depend on: `app`, the clipboard or the kill ring; this decides, and the app acts.

use std::time::{Duration, Instant};

use oso_term::{Button, PointerAction};

/// How long after the person's input a program's write still reaches the OS clipboard.
pub(crate) const PERSON_INPUT_WINDOW: Duration = Duration::from_secs(2);

/// One terminal's part of the rule.
#[derive(Debug, Default)]
pub(crate) struct ProgramCopy {
    /// When the person's input last went to the terminal.
    person_input: Option<Instant>,
    /// The kill entry the program's last write without the person's input made, which its
    /// next such write takes the place of while it is still the newest.
    unasked: Option<u64>,
}

/// What to do with one write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// It goes to the OS clipboard too.
    pub to_clipboard: bool,
    /// The kill entry it takes the place of, if that is still the newest.
    pub replacing: Option<u64>,
}

impl ProgramCopy {
    /// The person's input went to the terminal `at`.
    pub(crate) fn person_input(&mut self, at: Instant) {
        self.person_input = Some(at);
    }

    /// The pointer report `action` went to the program `at`: a button pressed or let go is the
    /// person's input; the wheel and motion are not.
    pub(crate) fn pointer(&mut self, action: PointerAction, at: Instant) {
        if let PointerAction::Press(button) | PointerAction::Release(button) = action
            && !matches!(
                button,
                Button::WheelUp | Button::WheelDown | Button::WheelLeft | Button::WheelRight
            )
        {
            self.person_input(at);
        }
    }

    /// What becomes of a write the terminal's thread parsed `at`.
    pub(crate) fn judge(&self, at: Instant) -> Verdict {
        let to_clipboard = self
            .person_input
            .and_then(|input| at.checked_duration_since(input))
            .is_some_and(|since| since <= PERSON_INPUT_WINDOW);
        Verdict {
            to_clipboard,
            replacing: if to_clipboard { None } else { self.unasked },
        }
    }

    /// The write `verdict` was given made the kill entry `entry`.
    pub(crate) fn wrote(&mut self, verdict: Verdict, entry: Option<u64>) {
        self.unasked = if verdict.to_clipboard { None } else { entry };
    }
}

/// What the echo area says of a write of `bytes` bytes from the terminal `name`.
pub(crate) fn said(name: &str, bytes: usize, to_clipboard: bool) -> String {
    if to_clipboard {
        format!("Copied {bytes} bytes from {name} to the kill ring and the clipboard")
    } else {
        // Short enough for an echo area of 100 columns with a terminal's usual name.
        format!("Copied {bytes} bytes from {name} to the kill ring only: no key there in 2 s")
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{PERSON_INPUT_WINDOW, ProgramCopy, Verdict};

    #[test]
    fn a_write_within_2_s_of_the_persons_input_reaches_the_clipboard() {
        let start = Instant::now();
        let mut copy = ProgramCopy::default();
        assert!(!copy.judge(start).to_clipboard, "no input yet");
        copy.person_input(start);
        assert!(copy.judge(start).to_clipboard);
        assert!(copy.judge(start + PERSON_INPUT_WINDOW).to_clipboard);
        let late = start + PERSON_INPUT_WINDOW + Duration::from_millis(1);
        assert!(!copy.judge(late).to_clipboard);
        // A write parsed before the input came is not the input's.
        let later = start + Duration::from_secs(5);
        copy.person_input(later);
        assert!(!copy.judge(later - Duration::from_millis(1)).to_clipboard);
    }

    #[test]
    fn a_button_is_the_persons_input_and_the_wheel_and_motion_are_not() {
        use oso_term::{Button, PointerAction};
        let at = Instant::now();
        for action in [
            PointerAction::Motion,
            PointerAction::Press(Button::WheelUp),
            PointerAction::Press(Button::WheelRight),
        ] {
            let mut copy = ProgramCopy::default();
            copy.pointer(action, at);
            assert!(!copy.judge(at).to_clipboard, "{action:?}");
        }
        for action in [
            PointerAction::Press(Button::Left),
            PointerAction::Release(Button::Middle),
        ] {
            let mut copy = ProgramCopy::default();
            copy.pointer(action, at);
            assert!(copy.judge(at).to_clipboard, "{action:?}");
        }
    }

    #[test]
    fn only_a_write_without_input_takes_the_place_of_the_last_such_one() {
        let start = Instant::now();
        let mut copy = ProgramCopy::default();
        let first = copy.judge(start);
        assert_eq!(first.replacing, None);
        copy.wrote(first, Some(7));
        let second = copy.judge(start);
        assert_eq!(
            second,
            Verdict {
                to_clipboard: false,
                replacing: Some(7)
            }
        );
        copy.wrote(second, Some(8));
        copy.person_input(start);
        let asked = copy.judge(start);
        assert_eq!(asked.replacing, None, "the person's copy replaces nothing");
        copy.wrote(asked, Some(9));
        let late = start + Duration::from_secs(3);
        assert_eq!(copy.judge(late).replacing, None, "the person's copy stays");
    }
}
