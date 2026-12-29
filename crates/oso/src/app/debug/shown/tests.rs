//! What is kept of an adapter's words on breakpoints.
//!
//! Must not depend on: an adapter.

use super::*;

/// The file of the breakpoints, with a drive on Windows, where a path without one is not absolute.
fn file() -> PathBuf {
    PathBuf::from(if cfg!(windows) { "C:/w/a.c" } else { "/w/a.c" })
}

fn placed(id: i64, verified: bool, row: Option<u32>, words: Option<&str>) -> answer::Placed {
    answer::Placed {
        id: Some(id),
        verified,
        row,
        words: words.map(str::to_owned),
    }
}

fn fates(rows: &[u32], told: Result<Vec<answer::Placed>, String>) -> Fates {
    let mut fates = Fates::default();
    let file = FileBreakpoints::new(&file(), rows).unwrap();
    fates.placed(&file, &told);
    fates
}

fn why(fates: &Fates, row: usize) -> Option<String> {
    fates.refused(&Editor::default(), &file(), row)
}

#[test]
fn a_breakpoint_is_placed_only_where_the_program_stops_on_its_own_line() {
    let told = vec![
        placed(1, true, Some(3), None),
        placed(2, true, Some(9), Some("moved")),
        placed(3, false, None, Some("no code\nhere")),
        placed(4, true, None, None),
    ];
    let fates = fates(&[3, 7, 11, 12, 20], Ok(told));
    assert_eq!(why(&fates, 3), None);
    let elsewhere = "the program stops at line 10 instead";
    assert_eq!(why(&fates, 7).as_deref(), Some(elsewhere));
    // One line, whatever the adapter sends.
    assert_eq!(why(&fates, 11).as_deref(), Some("no code\\nhere"));
    assert_eq!(why(&fates, 12), None);
    // Asked for, and not told of.
    let unsaid = "the debugger does not say why";
    assert_eq!(why(&fates, 20).as_deref(), Some(unsaid));
    // Not sent.
    assert_eq!(why(&fates, 21), None);
}

#[test]
fn a_file_refused_whole_says_so_at_each_of_its_breakpoints() {
    let fates = fates(&[1, 2], Err("no such file".into()));
    assert_eq!(why(&fates, 1).as_deref(), Some("no such file"));
    assert_eq!(why(&fates, 2).as_deref(), Some("no such file"));
}

#[test]
fn a_later_word_on_a_breakpoint_takes_the_place_of_the_first() {
    let told = vec![placed(1, false, None, Some("pending"))];
    let mut fates = fates(&[3], Ok(told));
    assert_eq!(why(&fates, 3).as_deref(), Some("pending"));
    let before = fates.changed;
    fates.moved(&placed(1, true, Some(3), None));
    assert_eq!(why(&fates, 3), None);
    assert!(fates.changed > before);
    // One that is not known changes nothing.
    let before = fates.changed;
    fates.moved(&placed(9, false, None, None));
    assert_eq!(fates.changed, before);
}
