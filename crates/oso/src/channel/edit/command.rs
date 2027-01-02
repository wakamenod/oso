//! `oso --wait FILE` (ADR 0394): what the command does where an oso takes its files, and where none
//! does.
//!
//! Must not depend on: the socket's words, or the editor: no window opens here.
//!
//! - Its status is 0 once the person is done, 1 when they gave up or oso went, and 2 when nobody
//!   could be asked. `git` goes on only with 0.
//! - **It never hangs where nobody is:** with no terminal, or behind another program in it, it ends at
//!   once, as when an agent's shell runs `git commit` with no message.
//! - Where the person is and no oso of theirs has the terminal, as in `tmux`, it goes on as `vi`, as
//!   git would have. As root it does so before it reads anything of the person's.

use std::ffi::OsString;
use std::path::PathBuf;

use super::{Asked, Waited};
use crate::arguments::Place;

/// Where the plain editor is. Never looked for on `PATH`: a directory there may be a project's.
const PLAIN_EDITORS: [&str; 2] = ["/usr/bin/vi", "/bin/vi"];

/// How the command goes on.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// It ends with this status, and says this first, if anything.
    End(i32, Option<&'static str>),
    /// It goes on as the plain editor.
    PlainEditor,
}

/// How the command goes on: as `root`, with the files that `ask` has an oso take, in a terminal
/// whose keyboard this process has if `in_front`.
pub fn next(root: bool, ask: impl FnOnce() -> Waited, in_front: impl FnOnce() -> bool) -> Next {
    // Nothing of the person's is read as root, not even where their osos listen.
    let waited = if root {
        Waited::Not(Asked::NoOso)
    } else {
        ask()
    };
    match waited {
        Waited::Done => Next::End(0, None),
        Waited::GaveUp => Next::End(1, None),
        Waited::OsoWent => Next::End(1, Some("the oso that had the file has ended")),
        Waited::Not(Asked::Busy) => Next::End(
            2,
            Some("the oso of this terminal could not open it now; try again"),
        ),
        Waited::Not(Asked::TooLate) => Next::End(2, Some(TOO_LATE)),
        Waited::Not(_) if in_front() => Next::PlainEditor,
        Waited::Not(_) => Next::End(2, Some("nobody is at a terminal here to edit the file")),
    }
}

/// What a command in a hosted session's terminal says that came too long after the person's key.
pub const TOO_LATE: &str = "not opened: in a session's terminal, oso opens a file only within 10 s \
                            of your key there. Press the key again.";

/// The plain editor's arguments for `files`, the first at its line.
pub fn plain_arguments(files: &[(PathBuf, Option<Place>)]) -> Vec<OsString> {
    let line = files.first().and_then(|(_, place)| *place);
    let mut args: Vec<OsString> = (line.iter())
        .map(|at| format!("+{}", at.line).into())
        .collect();
    args.push("--".into());
    args.extend(files.iter().map(|(path, _)| path.clone().into()));
    args
}

/// The plain editor, if this system has one.
pub fn plain_editor() -> Option<oso_platform::process::Executable> {
    (PLAIN_EDITORS.iter()).find_map(|path| oso_platform::process::Executable::absolute(*path).ok())
}

#[cfg(test)]
mod tests {
    use super::{Next, next, plain_arguments};
    use crate::arguments::Place;
    use crate::channel::edit::{Asked, Waited};

    fn status(waited: Waited, in_front: bool) -> Option<i32> {
        match next(false, || waited, || in_front) {
            Next::End(status, _) => Some(status),
            Next::PlainEditor => None,
        }
    }

    #[test]
    fn only_a_person_who_is_done_gives_zero() {
        for in_front in [true, false] {
            assert_eq!(status(Waited::Done, in_front), Some(0));
            assert_eq!(status(Waited::GaveUp, in_front), Some(1));
            assert_eq!(status(Waited::OsoWent, in_front), Some(1));
            assert_eq!(status(Waited::Not(Asked::Busy), in_front), Some(2));
            assert_eq!(status(Waited::Not(Asked::TooLate), in_front), Some(2));
        }
    }

    #[test]
    fn with_no_oso_the_plain_editor_runs_only_where_a_person_has_the_terminal() {
        assert_eq!(status(Waited::Not(Asked::NoOso), true), None);
        assert_eq!(status(Waited::Not(Asked::NoOso), false), Some(2));
    }

    #[test]
    fn as_root_no_oso_is_asked() {
        let asked = || panic!("an oso was asked");
        assert_eq!(next(true, asked, || true), Next::PlainEditor);
        let asked = || panic!("an oso was asked");
        assert!(matches!(next(true, asked, || false), Next::End(2, _)));
    }

    #[test]
    fn the_plain_editor_gets_the_first_files_line_and_names_that_are_no_options() {
        let at = |line| Some(Place { line, column: 8 });
        let args = plain_arguments(&[("-a".into(), at(120)), ("b".into(), at(3))]);
        assert_eq!(args, ["+120", "--", "-a", "b"]);
        assert_eq!(plain_arguments(&[("a".into(), None)]), ["--", "a"]);
    }
}
