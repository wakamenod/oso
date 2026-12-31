//! Tests of where lines go: each rule by example, and all of them against a slow model that marks
//! every byte with where it came from.
//!
//! Must not depend on: `buffer`, `editor` or `window`.

use proptest::prelude::*;

use super::*;

/// The text after `edits`, each a range of `text` in order and its replacement, and their batch.
pub(super) fn edited(
    text: &str,
    edits: &[(std::ops::Range<usize>, &str)],
) -> (String, Vec<Splice>) {
    let mut out = text.to_owned();
    for (range, new) in edits.iter().rev() {
        out.replace_range(range.clone(), new);
    }
    let splices = (edits.iter())
        .map(|(range, new)| Splice {
            start: range.start,
            old_len: range.len(),
            new_len: new.len(),
        })
        .collect();
    (out, splices)
}

/// Where the lines `rows` of `text` are after one edit that puts `new` for the text `old`, which
/// `text` has once.
fn lines(text: &str, old: &str, new: &str, rows: &[usize]) -> Vec<(usize, bool)> {
    let start = text.find(old).unwrap();
    assert_eq!(text.matches(old).count(), 1, "{old:?} is there once");
    let (after, splices) = edited(text, &[(start..start + old.len(), new)]);
    let (before, after) = (Rope::from(text), Rope::from(&after[..]));
    let mut trail = Trail::new(before.len());
    trail.push(&splices);
    let mut through = Through::new(&trail.splices, &before, &after);
    (rows.iter())
        .map(|row| through.line(*row))
        .map(|at| (at.row, at.there))
        .collect()
}

const CODE: &str = "fn a() {\n    one();\n    two();\n    three();\n}\n";

#[test]
fn a_line_moves_down_with_a_break_before_it_and_stays_with_one_after_it() {
    assert_eq!(lines(CODE, "one();", "\n    one();", &[1]), [(2, true)]);
    assert_eq!(
        lines(CODE, "fn a() {\n", "fn a() {\n\n", &[1, 2]),
        [(2, true), (3, true)]
    );
    assert_eq!(
        lines(CODE, "e();\n    two", "e();\n\n    two", &[1, 2]),
        [(1, true), (3, true)]
    );
    assert_eq!(
        lines(CODE, "o();\n    three", "o(\n    );\n    three", &[2, 3]),
        [(2, true), (4, true)]
    );
}

#[test]
fn a_line_edited_in_place_stays_whatever_goes_from_it() {
    for (old, new) in [
        ("    two();", "\ttwo();"),
        ("two();", "// two();"),
        ("two", "deux"),
        ("two();", ""),
        ("    two();", ""),
        ("two();", "if x { two(); }"),
    ] {
        assert_eq!(
            lines(CODE, old, new, &[1, 2, 3]),
            [(1, true), (2, true), (3, true)],
            "{old:?} {new:?}"
        );
    }
}

#[test]
fn a_deleted_line_gives_the_one_that_stands_there_now() {
    assert_eq!(
        lines(CODE, "    two();\n", "", &[2, 3]),
        [(2, false), (2, true)]
    );
    assert_eq!(
        lines(CODE, "    one();\n    two();\n", "", &[1, 2, 3]),
        [(1, false), (1, false), (1, true)]
    );
    // Joined to the line above, its text is there.
    assert_eq!(
        lines(CODE, ";\n    two", "; two", &[1, 2]),
        [(1, true), (1, true)]
    );
}

#[test]
fn a_replaced_part_finds_its_lines_by_their_text_then_by_their_place() {
    // As a file read again is: one edit from the first change to the last.
    let new = "fn b() {\n    zero();\n    one();\n  two();\n    four();\n}\n";
    let old = &CODE[3..CODE.len() - 3];
    let after = &new[3..new.len() - 3];
    // Nothing says where the last one is.
    assert_eq!(
        lines(CODE, old, after, &[1, 2, 3]),
        [(2, true), (3, true), (3, false)]
    );
    // One line written over several: the first of them, and only a guess.
    assert_eq!(
        lines(CODE, "two();", "deux(\n        1,\n    );", &[2, 3]),
        [(2, false), (5, true)]
    );
    // None reads the same: as far in, at most to the last, and only a guess.
    assert_eq!(
        lines("a\nb\nc\nend\n", "a\nb\nc\n", "x\ny\n", &[0, 1, 2, 3]),
        [(0, false), (1, false), (1, false), (2, true)]
    );
    // Two that read the same: the nearest, the one below first, and it may be either.
    assert_eq!(
        lines("p\nq\nz\n", "p\nq\n", "q\nx\nq\n", &[1]),
        [(2, false)]
    );
    assert_eq!(
        lines("p\nq\nz\n", "p\nq\n", "x\nx\nx\nq\n", &[1]),
        [(3, true)]
    );
}

#[test]
fn breakpoints_that_come_to_one_line_are_one_and_there_is_an_end_to_them() {
    let mut points = Breakpoints::default();
    for row in [3, 1, 2] {
        assert_eq!(points.toggle(row), Some(true));
    }
    assert_eq!(points.rows(), [1, 2, 3]);
    let (after, splices) = edited(CODE, &[(9..31, "")]);
    let mut trail = Trail::new(CODE.len());
    trail.push(&splices);
    points.follow(&trail, &Rope::from(CODE), &Rope::from(&after[..]));
    assert_eq!(points.rows(), [1]);
    assert_eq!(points.toggle(1), Some(false));
    assert!(points.is_empty());
    for row in 0..MAX_BREAKPOINTS {
        assert_eq!(points.toggle(row), Some(true));
    }
    assert_eq!(points.toggle(MAX_BREAKPOINTS), None);
}

#[test]
fn a_line_not_found_is_lost_at_its_number_until_it_is_set_or_found_again() {
    let old = Rope::from("one\ntwo\nthree\nfour\n");
    let mut points = Breakpoints::default();
    for row in [1, 2, 3] {
        points.toggle(row);
    }
    let lines = points.kept(&old);
    let text = Rope::from("new\none\nx\nthree\ny\n");
    let mut found = Breakpoints::default();
    found.find(&lines, &text);
    // `three` went down onto `four`'s number, where a line that is there is not lost.
    assert_eq!(found.rows(), [1, 3]);
    assert!(found.is_lost(1) && !found.is_lost(3));

    // It goes with edits, with its old mark.
    let (after, splices) = edited("new\none\nx\nthree\ny\n", &[(0..0, "a\n")]);
    let after = Rope::from(&after[..]);
    let mut trail = Trail::new(text.len());
    trail.push(&splices);
    found.follow(&trail, &text, &after);
    assert_eq!(found.rows(), [2, 4]);
    assert!(found.is_lost(2) && !found.is_lost(4));
    let kept = found.kept(&after);
    assert_eq!((kept[0].row, kept[0].mark), (2, lines[0].mark));
    let mut back = Breakpoints::default();
    back.find(&kept, &old);
    assert_eq!(back.rows(), [1, 2]);
    assert!(!back.is_lost(1) && !back.is_lost(2));

    // Taken away and set again, it is on the line as it is now.
    assert_eq!(found.toggle(2), Some(false));
    assert_eq!(found.toggle(2), Some(true));
    assert!(!found.is_lost(2));
    // One line left for a lost one and one that is there: it is there.
    found.find(&lines[..2], &Rope::from("three"));
    assert_eq!(found.rows(), [0]);
    assert!(!found.is_lost(0));
}

#[test]
fn a_trail_past_its_bound_or_out_of_order_covers_what_it_did() {
    let mut trail = Trail::new(20_000);
    let many: Vec<Splice> = (0..=MAX_SPLICES)
        .map(|index| Splice {
            start: 4 * index + 2,
            old_len: 1,
            new_len: 2,
        })
        .collect();
    trail.push(&many[..MAX_SPLICES]);
    assert!(trail.exact && trail.len() == MAX_SPLICES);
    let mut trail = Trail::new(20_000);
    trail.push(&many);
    assert!(!trail.exact);
    let grew = MAX_SPLICES + 1;
    let old_len = 4 * MAX_SPLICES + 1;
    assert_eq!(
        trail.splices,
        [Splice {
            start: 2,
            old_len,
            new_len: old_len + grew
        }]
    );
    let one = |start| Splice {
        start,
        old_len: 1,
        new_len: 1,
    };
    trail.push(&[one(9), one(3)]);
    assert_eq!(trail, Trail::whole(20_000, 20_000 + grew));
}

#[test]
fn looking_for_lines_ends_and_lines_near_each_other_share_what_is_read() {
    // Rows near each other: each line of the new text is read once.
    let old: String = (0..900).map(|row| format!("line {row}\n")).collect();
    let (old, new) = (Rope::from(&old[..]), Rope::from(&format!("new\n{old}")[..]));
    let trail = Trail::whole(old.len(), new.len());
    let mut through = Through::new(&trail.splices, &old, &new);
    for row in 0..900 {
        assert_eq!(
            through.line(row),
            LineAt {
                row: row + 1,
                there: true
            }
        );
    }
    assert_eq!(through.left, LINES_READ - 901);
    // Rows far apart, until no more may be read: then each stays where it was, as a guess.
    let old: String = (0..30_000).map(|row| format!("line {row}\n")).collect();
    let (old, new) = (Rope::from(&old[..]), Rope::from(&format!("new\n{old}")[..]));
    let trail = Trail::whole(old.len(), new.len());
    let mut through = Through::new(&trail.splices, &old, &new);
    let found: Vec<LineAt> = (0..75).map(|index| through.line(index * 400)).collect();
    let there = found.iter().filter(|at| at.there).count();
    assert!((24..=25).contains(&there), "{there} of 401 lines each");
    for (index, at) in found.iter().enumerate() {
        let there = index < there;
        assert_eq!(
            *at,
            LineAt {
                row: index * 400 + usize::from(there),
                there
            }
        );
    }
    assert_eq!(through.left, 0);
}

/// The lines read in one go are those read one by one, past lines too long to compare.
#[test]
fn lines_are_read_as_each_reads_alone() {
    let long = "é".repeat(LONGEST / 2);
    let text = format!(
        "a\n\n  b  \n{long}\n{long}x\n{}\na\n{long}{long}",
        "y".repeat(9000)
    );
    let text = Rope::from(&text[..]);
    let empty = Rope::from("");
    let count = text.line_count();
    for start in 0..count {
        for end in start + 1..=count {
            let mut through = Through::new(&[], &empty, &text);
            assert!(through.read_all(&(start..end)));
            let mut expected: HashMap<String, BTreeSet<usize>> = HashMap::new();
            for row in start..end {
                if let Some(line) = read(&text, row) {
                    expected.entry(line).or_default().insert(row);
                }
            }
            assert_eq!(through.rows, expected, "{start}..{end}");
        }
    }
}

/// A byte and, for one of the first text, its offset there.
pub(super) type Byte = (u8, Option<usize>);

/// The row of each byte of `text`.
fn rows(text: &[u8]) -> Vec<usize> {
    let mut row = 0;
    (text.iter())
        .map(|byte| {
            let on = row;
            row += usize::from(*byte == b'\n');
            on
        })
        .collect()
}

/// The bytes of the line `row` of `old` that tell where it is: from its first that is no blank, or
/// its break; none for a blank line at the end.
fn told_by(old: &str, row: usize) -> Vec<usize> {
    let rows = rows(old.as_bytes());
    let own: Vec<usize> = (0..old.len()).filter(|at| rows[*at] == row).collect();
    let is = |at: &usize, bytes: &[u8]| bytes.contains(&old.as_bytes()[*at]);
    let text: Vec<usize> = (own.iter().copied()).filter(|at| !is(at, b"\n")).collect();
    match text.iter().position(|at| !is(at, b" \t")) {
        Some(first) => text[first..].to_vec(),
        None => own.into_iter().filter(|at| is(at, b"\n")).collect(),
    }
}

/// Where the line `row` of `old` is in `new`, whose bytes say where they came from, found by looking
/// at each byte: the module's rules, said again without offsets that move.
fn slow(old: &str, new: &[Byte], row: usize, splices: &[Splice]) -> LineAt {
    let new_bytes: Vec<u8> = new.iter().map(|(byte, _)| *byte).collect();
    let new_rows = rows(&new_bytes);
    let end_row = new_bytes.iter().filter(|byte| **byte == b'\n').count();
    let own = told_by(old, row);
    if own.is_empty() {
        return LineAt {
            row: end_row,
            there: true,
        };
    }
    let survivor = own
        .iter()
        .find_map(|at| new.iter().position(|(_, from)| *from == Some(*at)));
    if let Some(at) = survivor {
        return LineAt {
            row: new_rows[at],
            there: true,
        };
    }
    // All of it was replaced by one splice, as splices are apart.
    let known = own[0];
    let index = splices
        .iter()
        .position(|s| s.start <= known && known < s.start + s.old_len)
        .unwrap();
    let splice = splices[index];
    let row_at = |at: usize| new_rows.get(at).copied().unwrap_or(end_row);
    let mut start = splice.start;
    for before in &splices[..index] {
        start = start + before.new_len - before.old_len;
    }
    let put_in = &new_bytes[start..start + splice.new_len];
    let first = row_at(start);
    let breaks = put_in.iter().filter(|byte| **byte == b'\n').count();
    let last = first + breaks - usize::from(put_in.ends_with(b"\n"));
    let into = row - old[..splice.start].matches('\n').count();
    let nearest = (first + into).min(last);
    let new_text = String::from_utf8(new_bytes.clone()).unwrap();
    let read = |text: &str, row: usize| text.split('\n').nth(row).unwrap_or("").trim().to_owned();
    let wanted = read(old, row);
    let same: Vec<usize> = (first..=last)
        .filter(|at| !wanted.is_empty() && read(&new_text, *at) == wanted)
        .collect();
    if let Some(row) = (same.iter().copied()).min_by_key(|at| (at.abs_diff(nearest), *at < nearest))
    {
        return LineAt {
            row,
            there: same.len() == 1,
        };
    }
    // Its own break, or the end of the text for the last line.
    let line_break = old[known..].find('\n').map(|at| known + at);
    let outlives = line_break.is_none_or(|at| new.iter().any(|(_, from)| *from == Some(at)));
    LineAt {
        row: nearest,
        there: outlives && first == last,
    }
}

pub(super) fn text() -> impl Strategy<Value = String> {
    prop::collection::vec("[ab]{0,2}| {0,3}[abc]{0,3} ?", 0..12).prop_map(|lines| lines.join("\n"))
}

/// Edits of a text by share of its length: apart by a byte at least, as a composed batch's are.
pub(super) fn edits() -> impl Strategy<Value = Vec<(usize, usize, String)>> {
    prop::collection::vec((0usize..12, 0usize..10, "[ab \n]{0,6}"), 1..5)
}

/// `edits` as ranges of a text of `len` bytes.
pub(super) fn placed(
    edits: &[(usize, usize, String)],
    len: usize,
) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut at = 0;
    let mut out = Vec::new();
    for (gap, old_len, new) in edits {
        let start = at + gap;
        let end = (start + old_len).min(len);
        if start > len {
            break;
        }
        if end > start || !new.is_empty() {
            out.push((start..end, &new[..]));
            at = end + 1;
        }
    }
    out
}

/// `bytes` after `edits`, each new byte from nowhere.
pub(super) fn marked(bytes: &[Byte], edits: &[(std::ops::Range<usize>, &str)]) -> Vec<Byte> {
    let mut out = bytes.to_vec();
    for (range, new) in edits.iter().rev() {
        out.splice(range.clone(), new.bytes().map(|byte| (byte, None)));
    }
    out
}

pub(super) fn from_itself(text: &str) -> Vec<Byte> {
    text.bytes()
        .enumerate()
        .map(|(at, byte)| (byte, Some(at)))
        .collect()
}

proptest! {
    #[test]
    fn every_line_goes_where_the_slow_model_says(old in text(), edits in edits()) {
        let edits = placed(&edits, old.len());
        let (new, splices) = edited(&old, &edits);
        let mut trail = Trail::new(old.len());
        trail.push(&splices);
        prop_assert_eq!(trail.new_len, new.len());
        let bytes = marked(&from_itself(&old), &edits);
        let (before, after) = (Rope::from(&old[..]), Rope::from(&new[..]));
        let mut points = Breakpoints::default();
        let mut expected = std::collections::BTreeSet::new();
        for row in 0..before.line_count() {
            let at = Through::new(&trail.splices, &before, &after).line(row);
            let wanted = slow(&old, &bytes, row, &trail.splices);
            prop_assert_eq!(at, wanted, "row {} of {:?} in {:?}", row, &old, &new);
            prop_assert!(at.row < after.line_count());
            points.toggle(row);
            expected.insert(wanted.row);
        }
        points.follow(&trail, &before, &after);
        prop_assert_eq!(points.rows(), expected.into_iter().collect::<Vec<_>>());
    }
}

/// Breakpoints on `rows`, each with the condition beside it if that is not empty.
fn conditioned(rows: &[(usize, &str)]) -> Breakpoints {
    let mut points = Breakpoints::default();
    for (row, condition) in rows {
        points.toggle(*row);
        points.set_condition(*row, Condition::new(condition));
    }
    points
}

fn conditions(points: &Breakpoints) -> Vec<(usize, &str)> {
    let of = points.conditions().iter();
    of.map(|(row, of)| (*row, of.as_str())).collect()
}

/// `points` after one edit of [`CODE`].
fn follow(mut points: Breakpoints, edit: (std::ops::Range<usize>, &str)) -> Breakpoints {
    let (after, splices) = edited(CODE, &[edit]);
    let mut trail = Trail::new(CODE.len());
    trail.push(&splices);
    points.follow(&trail, &Rope::from(CODE), &Rope::from(&after[..]));
    points
}

#[test]
fn a_condition_goes_with_its_line_and_of_two_on_one_line_the_one_there_counts() {
    let set = conditioned(&[(1, "a"), (2, ""), (3, "c")]);
    assert_eq!(set.condition(1).map(Condition::as_str), Some("a"));
    assert_eq!(set.condition(2), None);
    let moved = follow(set.clone(), (0..0, "new\n"));
    assert_eq!(moved.rows(), [2, 3, 4]);
    assert_eq!(conditions(&moved), [(2, "a"), (4, "c")]);

    // The lines `one();` and `two();` are deleted, and `three();` stands there now.
    let gone = CODE.find("    one").unwrap()..CODE.find("    three").unwrap();
    let three = follow(set, (gone.clone(), ""));
    assert_eq!(
        (three.rows(), conditions(&three)),
        (&[1][..], vec![(1, "c")])
    );
    let plain = follow(conditioned(&[(1, "a"), (3, "")]), (gone, ""));
    assert_eq!((plain.rows(), conditions(&plain)), (&[1][..], vec![]));
    // Both are on the line that `one();` and `two();` make now.
    let joined = CODE.find("\n    two").unwrap();
    let joined = follow(conditioned(&[(1, "a"), (2, "b")]), (joined..joined + 5, ""));
    assert_eq!(conditions(&joined), [(1, "a")]);
}

#[test]
fn a_condition_is_kept_and_found_with_its_line_and_stays_with_a_lost_one() {
    let old = Rope::from("one\ntwo\nthree\nfour\n");
    let set = conditioned(&[(1, "b"), (2, "c"), (3, "")]);
    let lines = set.kept(&old);
    let kept = lines
        .iter()
        .map(|line| line.condition.as_ref().map(Condition::as_str));
    assert_eq!(kept.collect::<Vec<_>>(), [Some("b"), Some("c"), None]);
    let mut found = Breakpoints::default();
    found.find(&lines, &Rope::from("new\none\nx\nthree\ny\n"));
    // `three` is on the number of `four`, which is lost and has no condition.
    assert_eq!(conditions(&found), [(1, "b"), (3, "c")]);
    assert!(found.is_lost(1) && !found.is_lost(3));
    let mut back = Breakpoints::default();
    back.find(&found.kept(&Rope::from("new\none\nx\nthree\ny\n")), &old);
    assert_eq!(conditions(&back), [(1, "b"), (2, "c")]);
    found.set_condition(3, None);
    found.set_condition(7, Condition::new("nowhere"));
    assert_eq!(conditions(&found), [(1, "b")]);
    found.toggle(1);
    assert!(found.conditions().is_empty());
}
