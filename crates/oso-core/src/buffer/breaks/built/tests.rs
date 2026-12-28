//! Tests of the text built from through edits, undo, a load, a file changed on disk, a text that may
//! hold secrets and each bound (ADR 0371).
//!
//! Must not depend on: `window`, `editor` or `command`, or real files; stamps are made up.

use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use proptest::prelude::*;

use super::*;
use crate::buffer::Baseline;
use crate::buffer::breaks::tests::{CODE, edit, loaded};
use crate::load::LoadSnapshot;
use crate::undo::Direction;

fn there(row: usize) -> Result<LineAt, Unplaced> {
    Ok(LineAt { row, there: true })
}

/// Keeps the text as the one built from, or says why not.
fn keep(buffer: &mut Buffer) -> Result<(), Unplaced> {
    if let Some(stamp) = buffer.keep_built(usize::MAX) {
        assert_eq!(as_built(buffer, 0), Err(Unplaced::Unchecked));
        buffer.built_file_seen(stamp, on_disk(1), on_disk(1));
    }
    buffer.breaks.known().map(|_| ())
}

fn as_built(buffer: &Buffer, row: usize) -> Result<usize, Unplaced> {
    buffer.lines_as_built(&[row])[0]
}

fn since_built(buffer: &Buffer, row: usize) -> Result<LineAt, Unplaced> {
    buffer.lines_since_built(&[row]).map(|at| at[0])
}

/// The file as written at `second`.
fn stamp(second: u64) -> FileStamp {
    FileStamp {
        modified: UNIX_EPOCH + Duration::from_secs(second),
        len: 1,
        mode: 0,
        identity: None,
    }
}

fn on_disk(second: u64) -> DiskState {
    DiskState::File(stamp(second))
}

/// A buffer of `text`, as its file was read at second 1.
fn read(text: &str) -> Buffer {
    let mut buffer = Buffer::from_text("t", text);
    wrote(&mut buffer, 1);
    buffer
}

/// oso wrote the buffer's text at `second`.
fn wrote(buffer: &mut Buffer, second: u64) {
    buffer.set_baseline(Baseline {
        location: PathBuf::from("/w/t"),
        file: Some(stamp(second)),
    });
    buffer.mark_saved(buffer.content_id());
}

#[test]
fn a_line_is_found_in_the_text_built_and_back() {
    let mut buffer = read(CODE);
    assert_eq!(as_built(&buffer, 1), Err(Unplaced::NoText));
    assert_eq!(keep(&mut buffer), Ok(()));
    edit(&mut buffer, &[(9..9, "    zero();\n")]);
    edit(&mut buffer, &[(0..0, "// a\n")]);
    assert_eq!(since_built(&buffer, 1), there(3));
    assert_eq!(as_built(&buffer, 3), Ok(1));
    assert_eq!(as_built(&buffer, 2), Err(Unplaced::Changed), "it is new");
    buffer.cross_whole(Direction::Undo).unwrap();
    assert_eq!(since_built(&buffer, 1), there(2));
    assert_eq!(keep(&mut buffer), Err(Unplaced::Unsaved));
    assert_eq!(since_built(&buffer, 1), Err(Unplaced::Unsaved));
}

#[test]
fn a_text_that_may_hold_secrets_or_is_osos_is_not_kept() {
    let mut buffer = read(CODE);
    assert_eq!(keep(&mut buffer), Ok(()));
    buffer.toggle_breakpoint(1);
    buffer.treat_as_secret();
    assert_eq!(as_built(&buffer, 1), Err(Unplaced::Secret));
    assert_eq!(keep(&mut buffer), Err(Unplaced::Secret));
    assert_eq!(buffer.breakpoints(), [1], "a row tells nothing of the text");
    let mut unjudged = Buffer::visiting(PathBuf::from("/tmp/a.rs"));
    unjudged.apply_load(loaded(CODE));
    wrote(&mut unjudged, 1);
    assert_eq!(
        keep(&mut unjudged),
        Err(Unplaced::Secret),
        "nobody judged it yet"
    );
    let mut internal = Buffer::internal("*list*");
    assert_eq!(keep(&mut internal), Err(Unplaced::NoText));
}

/// Past the bound no line is guessed: the text built from is let go, and why is said. The
/// breakpoints themselves stay on their lines, as those are found by what they read.
#[test]
fn after_more_edits_than_are_kept_no_line_is_guessed() {
    // Splices apart: one at each line's start.
    let lines = 4097;
    let code: String = (0..lines).map(|row| format!("line {row}\n")).collect();
    let mut buffer = read(&code);
    assert_eq!(keep(&mut buffer), Ok(()));
    buffer.toggle_breakpoint(100);
    let starts: Vec<usize> = (0..lines)
        .map(|row| buffer.text().line_start(row))
        .collect();
    let edits: Vec<(std::ops::Range<usize>, &str)> = (starts.iter())
        .map(|start| (*start..*start, "\n"))
        .collect();
    edit(&mut buffer, &edits[1..]);
    assert_eq!(since_built(&buffer, 100), there(200), "4,096 are kept");
    edit(&mut buffer, &[(0..0, "\n")]);
    assert_eq!(since_built(&buffer, 100), Err(Unplaced::TooManyEdits));
    assert_eq!(as_built(&buffer, 200), Err(Unplaced::TooManyEdits));
    assert_eq!(buffer.breakpoints(), [201]);
    // A crossing past the bound says so too.
    let mut buffer = read(&code);
    edit(&mut buffer, &edits);
    buffer.mark_saved(buffer.content_id());
    assert_eq!(keep(&mut buffer), Ok(()));
    buffer.cross_whole(Direction::Undo).unwrap();
    assert_eq!(as_built(&buffer, 100), Err(Unplaced::TooManyEdits));
}

#[test]
fn a_text_with_no_room_for_it_is_not_kept() {
    let mut buffer = read(CODE);
    assert_eq!(buffer.keep_built(CODE.len() - 1), None);
    assert_eq!(as_built(&buffer, 0), Err(Unplaced::NoRoom));
    assert!(buffer.keep_built(CODE.len()).is_some());
    assert_eq!(buffer.built_len(), Some(CODE.len()));
    let mut large = read(&"a\n".repeat(MAX_BUILT / 2));
    assert!(large.keep_built(usize::MAX).is_some());
    assert_eq!(large.built_len(), Some(MAX_BUILT));
    let mut larger = read(&"a\n".repeat(MAX_BUILT / 2 + 1));
    assert_eq!(larger.keep_built(usize::MAX), None);
    assert_eq!(as_built(&larger, 0), Err(Unplaced::TooLarge));
}

#[test]
fn a_load_lets_the_text_built_go() {
    let mut buffer = read(CODE);
    assert_eq!(keep(&mut buffer), Ok(()));
    let part = LoadSnapshot {
        done: false,
        ..loaded("x")
    };
    buffer.apply_load(part);
    assert_eq!(as_built(&buffer, 0), Err(Unplaced::Loaded));
    assert_eq!(keep(&mut buffer), Err(Unplaced::Unsaved), "it is loading");
}

/// Another program wrote the file and oso has not seen it: its text is not what the build read.
#[test]
fn a_file_changed_before_the_build_or_while_it_ran_has_no_text_built() {
    let gone = [DiskState::Gone, DiskState::NotAFile, DiskState::Unknown];
    for other in gone.into_iter().chain([on_disk(2)]) {
        for (before, after) in [(other, on_disk(1)), (on_disk(1), other), (other, other)] {
            let mut buffer = read(CODE);
            let stamp = buffer.keep_built(usize::MAX).unwrap();
            // oso reads the file again while the build runs, which is one edit.
            edit(&mut buffer, &[(9..9, "    zero();\n")]);
            wrote(&mut buffer, 2);
            buffer.built_file_seen(stamp, before, after);
            assert_eq!(as_built(&buffer, 0), Err(Unplaced::OnDisk));
            assert_eq!(since_built(&buffer, 0), Err(Unplaced::OnDisk));
        }
    }
    // An edit made and not saved while it ran is an edit like any other.
    let mut buffer = read(CODE);
    let stamp = buffer.keep_built(usize::MAX).unwrap();
    edit(&mut buffer, &[(9..9, "    zero();\n")]);
    buffer.built_file_seen(stamp, on_disk(1), on_disk(1));
    assert_eq!(as_built(&buffer, 2), Ok(1));
    // Written after the build, it is still the text built from.
    wrote(&mut buffer, 3);
    assert_eq!(as_built(&buffer, 2), Ok(1));
}

#[test]
fn a_file_seen_to_have_changed_is_not_kept_until_it_is_read_again() {
    for other in [on_disk(2), DiskState::Gone] {
        let mut buffer = read(CODE);
        assert!(buffer.file_seen(other).is_some());
        assert_eq!(keep(&mut buffer), Err(Unplaced::OnDisk));
        assert_eq!(buffer.file_seen(on_disk(1)), None);
        assert_eq!(keep(&mut buffer), Ok(()), "it is as it was read");
    }
    let mut unread = Buffer::from_text("t", CODE);
    assert_eq!(keep(&mut unread), Err(Unplaced::OnDisk), "it has no file");
}

#[test]
fn what_was_seen_for_an_older_build_says_nothing_of_a_newer_one() {
    let mut buffer = read(CODE);
    let older = buffer.keep_built(usize::MAX).unwrap();
    let newer = buffer.keep_built(usize::MAX).unwrap();
    buffer.built_file_seen(older, on_disk(1), on_disk(1));
    assert_eq!(as_built(&buffer, 0), Err(Unplaced::Unchecked));
    buffer.built_file_seen(older, on_disk(2), on_disk(2));
    buffer.built_file_seen(newer, on_disk(1), on_disk(1));
    assert_eq!(as_built(&buffer, 0), Ok(0));
}

proptest! {
    /// Lines that each read as no other are found in the text built from and back, through any
    /// edits that leave them alone, there and back.
    #[test]
    fn lines_left_alone_are_found_both_ways(
        rows in prop::collection::btree_set(0usize..20, 1..8),
        steps in prop::collection::vec((0usize..400, "[xy \n]{0,5}", any::<bool>()), 1..12),
    ) {
        let code: String = (0..20).map(|row| format!("  line {row:02}\n")).collect();
        let mut buffer = read(&code);
        prop_assert_eq!(keep(&mut buffer), Ok(()));
        let holds = |buffer: &Buffer| {
            let text = buffer.text().to_string();
            let now: Vec<usize> = (rows.iter())
                .map(|row| text.lines().position(|line| line.contains(&format!("line {row:02}"))).unwrap())
                .collect();
            for (row, now) in rows.iter().zip(&now) {
                prop_assert_eq!(since_built(buffer, *row), there(*now));
                prop_assert_eq!(as_built(buffer, *now), Ok(*row));
            }
            Ok(())
        };
        for (at, new, twice) in &steps {
            // Only at a line's start or end, where no line is cut in two.
            let text = buffer.text().clone();
            let place = |at: usize| {
                let row = at % text.line_count();
                if at.is_multiple_of(2) { text.line_start(row) } else { text.line_end(row) }
            };
            let (first, second) = (place(*at), place(at / 3));
            let mut edits = vec![(first..first, &new[..])];
            if *twice && second != first {
                edits.push((second..second, &new[..]));
                edits.sort_by_key(|(range, _)| range.start);
            }
            edit(&mut buffer, &edits);
            holds(&buffer)?;
        }
        while buffer.cross_whole(Direction::Undo).is_ok() {
            holds(&buffer)?;
        }
        while buffer.cross_whole(Direction::Redo).is_ok() {
            holds(&buffer)?;
        }
    }
}
