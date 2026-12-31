//! Tests of a snippet's stops following edits (ADR 0379): what goes in the current one, what
//! stays outside the others, what drops one and what ends the snippet.
//!
//! Must not depend on: `Editor`; these work on offsets.

use proptest::prelude::*;

use super::*;

fn edit(start: usize, old_len: usize, new_len: usize) -> OffsetEdit {
    OffsetEdit {
        start,
        old_len,
        new_len,
    }
}

/// Stops with a place each.
fn new(whole: Range<usize>, stops: &[Range<usize>]) -> Option<Stops> {
    let stops: Vec<_> = (stops.iter()).map(|stop| vec![stop.clone()]).collect();
    Stops::new(whole, &stops)
}

impl Stops {
    fn edited(&mut self, edits: &[OffsetEdit]) -> Option<bool> {
        self.follow(&Moves::new(edits))
    }

    /// The current stop's one place.
    fn one(&self) -> Range<usize> {
        let mut places = self.current();
        let place = places.next().unwrap();
        assert_eq!(places.next(), None);
        place
    }
}

/// `add(aa, bb)` from 10 on, its stops at its arguments and its end.
fn call() -> Stops {
    new(10..21, &[4..6, 8..10, 11..11]).unwrap()
}

/// Where each stop that is left is.
fn left(stops: &Stops) -> Vec<Range<usize>> {
    (stops.places.iter())
        .filter(|stop| !stop.gone)
        .map(|stop| stop.range.clone())
        .collect()
}

#[test]
fn the_cursor_goes_from_stop_to_stop_and_to_the_end() {
    let mut stops = call();
    assert_eq!(stops.one(), 14..16);
    assert!(!stops.previous(), "none before the first");
    assert_eq!((stops.next(), stops.one()), (Next::Stop, 18..20));
    assert!(stops.previous());
    assert_eq!(stops.one(), 14..16);
    stops.next();
    assert_eq!(stops.next(), Next::End(21));
    // An end with a text is gone to first.
    let mut stops = new(0..9, &[0..2, 4..8]).unwrap();
    assert_eq!((stops.next(), stops.one()), (Next::Stop, 4..8));
    assert_eq!(stops.next(), Next::End(8));
}

#[test]
fn only_stops_inside_the_text_and_no_more_than_the_bound_are_kept() {
    assert!(new(0..4, &[]).is_none());
    assert!(new(0..4, &[2..5, 4..4]).is_none());
    assert!(new(0..4, &vec![0..0; MAX_PLACES]).is_some());
    assert!(new(0..4, &vec![0..0; MAX_PLACES + 1]).is_none());
}

#[test]
fn what_is_typed_over_a_stop_is_in_it_and_the_rest_moves() {
    let mut stops = call();
    // `aa` replaced by one character, then one more after it, and one before both.
    assert_eq!(stops.edited(&[edit(14, 2, 1)]), Some(true));
    assert_eq!(left(&stops), [14..15, 17..19, 20..20]);
    assert_eq!(stops.edited(&[edit(15, 0, 1)]), Some(true));
    assert_eq!(stops.edited(&[edit(14, 0, 1)]), Some(true));
    assert_eq!(left(&stops), [14..17, 19..21, 22..22]);
    // All of it deleted, then typed again.
    assert_eq!(stops.edited(&[edit(14, 3, 0)]), Some(true));
    assert_eq!(stops.one(), 14..14);
    assert_eq!(stops.edited(&[edit(14, 0, 3)]), Some(true));
    assert_eq!(left(&stops), [14..17, 19..21, 22..22]);
}

#[test]
fn text_at_the_edge_of_another_stop_stays_outside_it() {
    let mut stops = call();
    assert_eq!(stops.edited(&[edit(18, 0, 3)]), Some(false));
    assert_eq!(left(&stops), [14..16, 21..23, 24..24]);
    assert_eq!(stops.edited(&[edit(23, 0, 3)]), Some(false));
    assert_eq!(left(&stops), [14..16, 21..23, 27..27]);
    // Before the snippet and right after it.
    assert_eq!(stops.edited(&[edit(10, 0, 5), edit(27, 0, 9)]), Some(false));
    assert_eq!(stops.whole, 15..32);
    assert_eq!(left(&stops), [19..21, 26..28, 32..32]);
}

#[test]
fn empty_stops_side_by_side_keep_their_order() {
    // `$1$2$0`, with nothing between them.
    let mut stops = new(5..5, &[0..0, 0..0, 0..0]).unwrap();
    stops.edited(&[edit(5, 0, 2)]).unwrap();
    assert_eq!(left(&stops), [5..7, 7..7, 7..7]);
    assert_eq!((stops.next(), stops.one()), (Next::Stop, 7..7));
    stops.edited(&[edit(7, 0, 1)]).unwrap();
    assert_eq!(left(&stops), [5..7, 7..8, 8..8]);
    assert_eq!(stops.whole, 5..8);
}

#[test]
fn a_stop_grows_with_the_one_inside_it_and_loses_it_when_replaced() {
    // `${1:a ${2:b}}`.
    let mut stops = new(0..3, &[0..3, 2..3, 3..3]).unwrap();
    stops.next();
    stops.edited(&[edit(2, 1, 4)]).unwrap();
    assert_eq!(left(&stops), [0..6, 2..6, 6..6]);
    stops.previous();
    stops.edited(&[edit(0, 6, 1)]).unwrap();
    assert_eq!(left(&stops), [0..1, 1..1]);
    assert_eq!(stops.next(), Next::End(1), "past the one that went");
}

#[test]
fn the_stops_not_yet_reached_are_those_after_the_current_one() {
    let mut stops = new(10..25, &[4..6, 8..10, 12..12, 15..15]).unwrap();
    // The empty end after all of the text is none, an empty one inside it is.
    assert_eq!(stops.ahead(), [18..20, 22..22]);
    stops.edited(&[edit(14, 2, 1)]).unwrap();
    assert_eq!(stops.ahead(), [17..19, 21..21]);
    stops.next();
    assert_eq!(stops.ahead(), std::slice::from_ref(&(21..21)));
    stops.previous();
    assert_eq!(stops.ahead(), [17..19, 21..21], "once more");
    stops.edited(&[edit(16, 4, 0)]).unwrap();
    assert_eq!(
        stops.ahead(),
        std::slice::from_ref(&(17..17)),
        "one that went is none"
    );
    // An end inside the text is one.
    let stops = new(0..9, &[0..2, 7..7]).unwrap();
    assert_eq!(stops.ahead(), std::slice::from_ref(&(7..7)));
}

#[test]
fn of_stops_inside_one_another_only_the_outer_is_given() {
    // `${1:x} ${2:a ${3:b}}`, then the cursor in the outer one.
    let mut stops = new(0..6, &[0..1, 2..5, 4..5, 6..6]).unwrap();
    assert_eq!(stops.ahead(), std::slice::from_ref(&(2..5)));
    stops.next();
    assert!(stops.ahead().is_empty(), "in the current one's text");
}

#[test]
fn an_edit_that_takes_a_stop_s_edge_ends_the_snippet() {
    for (what, cut) in [
        ("into the current stop", edit(13, 2, 0)),
        ("out of it", edit(15, 3, 1)),
        ("all of it and more", edit(13, 4, 4)),
        ("into another", edit(17, 2, 0)),
        ("the snippet's start", edit(9, 2, 2)),
        ("its end", edit(20, 2, 0)),
        ("all of it", edit(0, 40, 40)),
    ] {
        assert_eq!(call().edited(&[cut]), None, "{what}");
    }
    // One that takes another stop whole only drops it.
    let mut stops = call();
    assert_eq!(stops.edited(&[edit(16, 4, 0)]), Some(true));
    assert_eq!(left(&stops), [14..16, 17..17]);
    assert_eq!(stops.next(), Next::End(17));
}

#[test]
fn the_cursor_is_in_the_snippet_up_to_its_last_character() {
    let mut stops = call();
    assert!(stops.holds(10) && stops.holds(20));
    assert!(!stops.holds(9) && !stops.holds(21), "past the closer");
    // A last stop at the end of the text goes on there.
    let mut open = new(0..5, &[4..5, 5..5]).unwrap();
    assert!(open.holds(5));
    open.edited(&[edit(5, 0, 2)]).unwrap();
    assert!(open.holds(7) && !open.holds(8));
    stops.edited(&[edit(14, 2, 0)]).unwrap();
    assert!(stops.holds(14));
}

proptest! {
    /// After any edits the stops that are left are inside the snippet, and each that ended before
    /// another one started still does.
    #[test]
    fn stops_stay_inside_and_in_order(
        cuts in prop::collection::vec(0usize..20, 1..12),
        steps in prop::collection::vec((0usize..30, 0usize..4, 0usize..4, any::<bool>()), 0..20),
    ) {
        let mut ranges: Vec<_> = cuts.chunks(2)
            .map(|pair| pair[0].min(pair[pair.len() - 1])..pair[0].max(pair[pair.len() - 1]))
            .collect();
        ranges.push(20..20);
        let mut stops = new(3..23, &ranges).unwrap();
        for (start, old_len, new_len, goes) in steps {
            if goes {
                stops.next();
            }
            if stops.edited(&[edit(start, old_len, new_len)]).is_none() {
                return Ok(());
            }
            let whole = stops.whole.clone();
            for one in stops.places.iter().filter(|stop| !stop.gone) {
                prop_assert!(one.range.start <= one.range.end);
                prop_assert!(whole.start <= one.range.start && one.range.end <= whole.end,
                    "{one:?} in {whole:?}");
            }
            for (at, one) in stops.places.iter().enumerate().filter(|(_, stop)| !stop.gone) {
                for (to, other) in stops.places.iter().enumerate().filter(|(_, stop)| !stop.gone) {
                    if one.rank < other.rank && ranges[at].end <= ranges[to].start {
                        prop_assert!(one.range.end <= other.range.start, "{one:?} {other:?}");
                    }
                }
            }
        }
    }

    /// Edits at once move the stops as the same ones do one after another, the last first.
    #[test]
    fn edits_at_once_are_as_one_by_one(
        places in prop::collection::btree_set(0usize..30, 1..6),
        lens in prop::collection::vec((0usize..3, 0usize..4), 6),
    ) {
        let mut edits: Vec<OffsetEdit> = Vec::new();
        for (at, (old_len, new_len)) in places.into_iter().zip(lens) {
            if edits.last().is_none_or(|last| last.start + last.old_len < at) {
                edits.push(edit(at, old_len, new_len));
            }
        }
        let (mut at_once, mut each) = (call(), call());
        let once = at_once.edited(&edits);
        let mut ended = false;
        for one in edits.iter().rev() {
            ended = ended || each.edited(std::slice::from_ref(one)).is_none();
        }
        prop_assert_eq!(once.is_none(), ended);
        if !ended {
            prop_assert_eq!(at_once, each);
        }
    }
}
