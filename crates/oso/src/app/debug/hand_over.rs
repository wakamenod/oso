//! What the person may hand of a program that stands to a session by `@stack` and `@variables` (ADR 0371,
//! ADR 0373): what its window shows, as text, put together anew at each change of it.
//!
//! Must not depend on: sessions or a composer, which read it from the editor.
//!
//! - Only what is known of the stop that the program stands at goes: nothing while it runs, and nothing
//!   while calls or values are asked for.
//! - A value that is not open says so. What the window does not show does not go.

use std::path::{Path, PathBuf};

use oso_core::editor::{Handed, HandedStop, SendExcerpt};
use oso_dap::session::State;

use super::names::readable;
use super::stack::{Head, Stack};
use crate::app::App;

/// The most calls or values that go, as of diagnostics.
pub(super) const MAX_ROWS: usize = 100;
/// The most characters of a name or a value that go.
const MAX_CHARS: usize = 200;

const ASKS: &str = "The debugger is still asked where the program stands";
const RUNS: &str = "The program is running: @stack and @variables need it to stand";

/// `text`, or its first characters and a word that it was cut.
pub(super) fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_CHARS) {
        Some((at, _)) => format!("{}\u{2026} (cut)", &text[..at]),
        None => text.to_owned(),
    }
}

impl App {
    /// Puts together what may go of the program of `root`, for the editor to give when it is named.
    pub(super) fn hand_stop_over(&mut self, root: &Path) {
        let live = (self.debugger.live.iter()).find(|live| live.root() == root);
        let calls = (self.debugger.windows.iter()).find(|calls| calls.root == root);
        let stop = live.zip(calls).map(|(live, calls)| {
            if let Some(why) = why_not(live.state(), live.known_and_left()) {
                return Err(why);
            }
            let (stack, values, wanted) = calls.shows();
            match &stack.head {
                Head::Stands(_) => Ok(HandedStop {
                    place: place(stack),
                    stack: stack_text(stack, root),
                    variables: values.handed(wanted),
                }),
                _ => Err(ASKS),
            }
        });
        self.editor.hand_debugged(root, stop);
    }
}

/// Why nothing may go of a program that is as `state` says, whose calls are known of the first of these stops and
/// which was asked to go on from the second.
fn why_not(state: &State, (known, left): (Option<u64>, Option<u64>)) -> Option<&'static str> {
    match state {
        State::Standing(stand) if left == Some(stand.number) => Some(RUNS),
        State::Standing(stand) if known == Some(stand.number) => None,
        State::Standing(_) => Some(ASKS),
        State::Starting => Some("The program is starting"),
        State::Running => Some(RUNS),
        State::Ending(_) | State::Ended(_) => Some("The program is ending"),
    }
}

/// The line of the call looked at, in the text built from, as the window has it.
fn place(stack: &Stack) -> Option<SendExcerpt> {
    let (path, row) = stack.calls.get(stack.chosen)?.place.clone()?;
    Some(excerpt(path, row + 1))
}

fn excerpt(path: PathBuf, line: usize) -> SendExcerpt {
    SendExcerpt {
        path: Some(path),
        buffer: String::new(),
        first: line,
        last: line,
        text: None,
    }
}

/// The calls of the project, the innermost first, those outside it counted where they are.
fn stack_text(stack: &Stack, root: &Path) -> Result<Handed, &'static str> {
    let (mut text, mut count, mut outside) = (String::new(), 0, 0);
    let close = |text: &mut String, outside: &mut usize| {
        let s = if *outside == 1 { "" } else { "s" };
        if *outside > 0 {
            *text += &format!("({outside} call{s} outside the project)\n");
        }
        *outside = 0;
    };
    for call in &stack.calls {
        if !call.inside {
            outside += 1;
            continue;
        }
        count += 1;
        if count > MAX_ROWS {
            continue;
        }
        close(&mut text, &mut outside);
        text += &cut(&readable(&call.name));
        if let Some((path, row)) = &call.place {
            let path = path.strip_prefix(root).unwrap_or(path);
            text += &format!("  {}:{}", path.display(), row + 1);
        }
        text.push('\n');
    }
    if count == 0 {
        return Err("This thread is in no call of the project");
    }
    if count > MAX_ROWS {
        text += &format!("and {} more\n", count - MAX_ROWS);
    } else {
        close(&mut text, &mut outside);
    }
    if stack.more {
        text += "(the debugger has more calls)\n";
    }
    let said = match count {
        1 => "1 call".to_owned(),
        count if count > MAX_ROWS => format!("{MAX_ROWS} of {count} calls"),
        count => format!("{count} calls"),
    };
    Ok(Handed { said, text })
}

#[cfg(test)]
mod tests {
    use oso_dap::answer::{Stopped, Why};
    use oso_dap::session::Stand;

    use super::super::stack::Call;
    use super::*;

    fn call(name: &str, inside: bool, row: usize) -> Call {
        Call {
            name: name.into(),
            frame: 1,
            place: Some((PathBuf::from("/work/src/a.c"), row)),
            source: None,
            inside,
        }
    }

    #[test]
    fn the_calls_go_with_their_lines_and_those_outside_are_counted() {
        let mut stack = Stack::default();
        let calls = vec![
            call("wait", false, 1),
            call("wake", false, 2),
            call("shop::pack::h73e36946bc72b308", true, 31),
            call("start", false, 3),
        ];
        stack.stopped("step", calls, false);
        let handed = stack_text(&stack, Path::new("/work")).unwrap();
        assert_eq!(
            handed.text,
            "(2 calls outside the project)\nshop::pack  src/a.c:32\n(1 call outside the project)\n"
        );
        assert_eq!(handed.said, "1 call");
        assert_eq!(place(&stack).unwrap().first, 32);

        stack.stopped("", vec![call("wait", false, 1)], false);
        assert!(stack_text(&stack, Path::new("/work")).is_err());
        let many = (0..250).map(|row| call("again", true, row)).collect();
        stack.stopped("", many, true);
        let handed = stack_text(&stack, Path::new("/work")).unwrap();
        assert_eq!(handed.said, "100 of 250 calls");
        assert!(
            handed
                .text
                .contains("and 150 more\n(the debugger has more calls)")
        );
    }

    #[test]
    fn nothing_goes_of_a_stop_that_is_not_known_or_that_was_left() {
        let stands = State::Standing(Stand {
            number: 4,
            stopped: Stopped {
                why: Why::Step,
                words: None,
                kind: None,
                thread: Some(1),
                hit: Vec::new(),
            },
        });
        assert_eq!(why_not(&stands, (Some(4), None)), None);
        // A step refused at an earlier stop holds nothing.
        assert_eq!(why_not(&stands, (Some(4), Some(3))), None);
        assert_eq!(why_not(&stands, (Some(3), None)), Some(ASKS));
        assert_eq!(why_not(&stands, (Some(4), Some(4))), Some(RUNS));
        assert_eq!(why_not(&State::Running, (Some(4), None)), Some(RUNS));
    }

    #[test]
    fn a_long_name_is_cut_between_characters_and_says_so() {
        assert_eq!(cut("short"), "short");
        let long = cut(&"\u{3042}".repeat(MAX_CHARS + 1));
        assert_eq!(long.chars().count(), MAX_CHARS + 7);
        assert!(long.ends_with("\u{2026} (cut)"));
    }
}
