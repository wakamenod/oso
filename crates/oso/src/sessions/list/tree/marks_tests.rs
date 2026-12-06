//! The marks the tree names to be drawn as images (ADR 0231): at a row's start and at its right
//! edge, the title's counts and a roll-up's, and never the same character in a name.
//!
//! Must not depend on: `app` or `dispatch`; plain data in, text out.

use std::time::Instant;

use super::super::{List, MARKS};
use super::tests::{session, tree};
use crate::sessions::state::{Reason, State};

#[test]
fn the_tree_names_its_marks_at_both_edges_and_not_one_in_a_name() {
    let mut list = List::default();
    list.set_tree(tree());
    let ask = State::NeedsInput(Reason::Permission);
    let entries = [
        session(1, "ask ⚠ me", ask, "/w/oso/.claude/worktrees/pane"),
        session(2, "built", State::Done, "/w/oso"),
    ];
    let rendered = list.render(&entries, 44, Instant::now());
    let text = &rendered.text;
    let marks = &rendered.bands.marks;
    assert!(marks.windows(2).all(|pair| pair[0] < pair[1]), "{marks:?}");
    for &at in marks {
        let c = text[at..].chars().next().unwrap();
        assert!(MARKS.contains(c), "{c:?} at {at}: {text}");
    }
    // Each row's last mark, at its right edge, past its name: the title's count, the space's
    // and the worktrees' roll-ups.
    let mut start = 0;
    let mut right = 0;
    for row in text.lines() {
        let named = row.find("ask ⚠ me").map_or(0, |at| at + "ask ⚠ me".len());
        if let Some(at) = row[named..].rfind(|c| MARKS.contains(c)) {
            assert!(marks.contains(&(start + named + at)), "{row:?}: {text}");
            if named + at > row.len() / 2 {
                right += 1;
            }
        }
        start += row.len() + 1;
    }
    // The title's, the space's and two worktrees' at least.
    assert!(right >= 4, "{right}: {text}");
    // The session's own mark, before its name, and not the one in it.
    let name = text.find("ask ⚠ me").unwrap_or_else(|| panic!("{text}"));
    assert!(marks.contains(&(name - "⚠ ".len())), "{text}");
    assert!(!marks.contains(&(name + "ask ".len())), "{text}");
}
