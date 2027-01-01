//! How a shell command of the person's shows (ADR 0374): its row once it ended, and those that run,
//! or wait for the turn to end, at the transcript's end.
//!
//! Must not depend on: the editor or the UI.

use std::ops::Range;

use super::{Face, Rendered, blank_mark};
use crate::sessions::native::doing::took;
use crate::sessions::native::rows::{Goes, How, Shelled};

/// Puts `shelled`'s lines.
pub(super) fn shelled_row(out: &mut Rendered, shelled: &Shelled) {
    let mut mark = if shelled.run { "run " } else { "! " };
    for line in shelled.command.lines() {
        out.put(blank_mark(mark, line.is_empty()), Some(Face::Dim));
        out.put(line, Some(Face::Target));
        out.put("\n", None);
        mark = "  ";
    }
    if shelled.more && !shelled.run {
        out.put("  … RET shows all it wrote\n", Some(Face::Dim));
    }
    for line in &shelled.lines {
        let before = if line.is_empty() { "" } else { "  " };
        out.put(&format!("{before}{line}\n"), Some(Face::Dim));
    }
    if shelled.more && shelled.run {
        out.put("  … more goes, RET shows the run\n", Some(Face::Dim));
    }
    let (said, face) = match &shelled.how {
        How::Running => (
            "running · d stops it · output goes later".to_owned(),
            Face::Running,
        ),
        How::Stopping => ("stopping · d kills it".to_owned(), Face::Running),
        How::Ended { well, said, millis } => (
            format!("{said} · {}{}", took(*millis), goes(shelled.goes)),
            if *well { Face::Dim } else { Face::Error },
        ),
    };
    out.put(&format!("  {said}\n"), Some(face));
}

/// What is said of an output that goes to the session, or may.
fn goes(goes: Goes) -> &'static str {
    match goes {
        Goes::No => "",
        Goes::Next => " · goes next · d takes it out",
        Goes::Held => " · may hold a secret · + sends it",
        Goes::Out => " · not sent · + sends it",
    }
}

/// The lines of `commands`, which stand at the transcript's end, the first after a blank line if
/// `gap`, and where each command's are.
pub fn shelled_rows<'a>(
    commands: impl Iterator<Item = &'a Shelled>,
    gap: bool,
) -> (Rendered, Vec<(u64, Range<usize>)>) {
    let mut out = Rendered::default();
    let mut places = Vec::new();
    for (at, shelled) in commands.enumerate() {
        let start = out.text.len();
        if gap || at > 0 {
            out.put("\n", None);
        }
        shelled_row(&mut out, shelled);
        places.push((shelled.number, start..out.text.len()));
    }
    (out, places)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_shows_its_last_lines_and_how_it_ended() {
        let mut ls = Shelled::new(1, "for f in *; do\n  echo $f\ndone".into());
        ls.wrote((1..=20).rev().map(|n| n.to_string()));
        let mut test = Shelled::new(2, "cargo test".into());
        test.wrote(std::iter::once("no".to_owned()));
        test.how = How::Ended {
            well: false,
            said: "exit 101".into(),
            millis: 3200,
        };
        let (out, places) = shelled_rows([&ls, &test].into_iter(), true);
        let twelve: String = (9..=20).map(|n| format!("  {n}\n")).collect();
        let first = format!(
            "\n! for f in *; do\n    echo $f\n  done\n  … RET shows all it wrote\n{twelve}  \
             running · d stops it · output goes later\n"
        );
        assert_eq!(&out.text[places[0].1.clone()], first);
        assert_eq!(
            &out.text[places[1].1.clone()],
            "\n! cargo test\n  no\n  exit 101 · 3.2 s\n"
        );
        assert_eq!((places[0].0, places[1].0), (1, 2));
    }

    #[test]
    fn a_run_shows_the_first_lines_of_what_goes() {
        let how = || How::Ended {
            well: false,
            said: "exit 101".into(),
            millis: 3200,
        };
        let lines = |count| (1..=count).map(|n: usize| n.to_string());
        let mut run = Shelled::of_run("cargo test".into(), lines(2), how());
        run.goes = Goes::Next;
        let drawn = |run| shelled_rows([run].into_iter(), false).0.text;
        assert_eq!(
            drawn(&run),
            "run cargo test\n  1\n  2\n  exit 101 · 3.2 s · goes next · d takes it out\n"
        );
        let long = drawn(&Shelled::of_run("make".into(), lines(40), how()));
        assert!(long.starts_with("run make\n  1\n  2\n"), "{long}");
        let end = "\n  12\n  … more goes, RET shows the run\n  exit 101 · 3.2 s\n";
        assert!(long.ends_with(end), "{long}");
    }

    #[test]
    fn a_long_line_is_cut() {
        let mut cat = Shelled::new(1, "cat".into());
        cat.wrote(std::iter::once("あ".repeat(500)));
        assert_eq!(cat.lines[0].chars().count(), 401);
        assert!(!cat.more);
    }
}
