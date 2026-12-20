//! The marks the tree names to be drawn as images (ADR 0231): at a row's start, at its right
//! edge in a roll-up, and never the same character in a name.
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
    // The session's own mark, before its name, and not the one in it.
    let name = text.find("ask ⚠ me").unwrap_or_else(|| panic!("{text}"));
    assert!(marks.contains(&text.find('⚠').unwrap()), "{text}");
    assert!(!marks.contains(&(name + "ask ".len())), "{text}");
    // Folded, its space's, at the right edge: a mark a state.
    list.fold(&rendered.lines[1]);
    let folded = list.render(&entries, 44, Instant::now());
    let at = |mark: char| folded.text.find(mark).unwrap_or_else(|| panic!("{text}"));
    let marks = ['▸', '⚠', '●'].map(at);
    assert_eq!(folded.bands.marks, marks, "{}", folded.text);
}
