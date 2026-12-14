//! What a find reads of a page's frames, and the moves it makes over them (ADR 0313, "Find in
//! frames"): the tree's child frames within bounds, each script's answer only in its shape
//! with the find's word, and a step within a frame or a move across frames.
//!
//! Must not depend on: CEF or the page.

use serde_json::json;

use super::super::order::Counted;
use super::{MOST_DEPTH, MOST_FRAMES, Move, child_frames, counted_of, moves, node_of, object_of};

fn tree(id: &str, children: Vec<serde_json::Value>) -> serde_json::Value {
    json!({"frame": {"id": id, "url": "http://127.0.0.1/"}, "childFrames": children})
}

#[test]
fn the_child_frames_are_read_in_order_each_with_its_parent_within_bounds() {
    let answer = json!({"frameTree": tree("M", vec![
        tree("A", vec![tree("A1", vec![])]),
        tree("B", vec![]),
    ])});
    assert_eq!(
        child_frames(&answer),
        [
            ("A".to_owned(), 0),
            ("A1".to_owned(), 1),
            ("B".to_owned(), 0)
        ]
    );
    // Deeper than the bound is left out.
    let mut deep = tree("D", vec![]);
    for depth in (0..MOST_DEPTH + 2).rev() {
        deep = tree(&format!("F{depth}"), vec![deep]);
    }
    let read = child_frames(&json!({"frameTree": tree("M", vec![deep])}));
    assert_eq!(read.len(), MOST_DEPTH);
    // At most the bound in all, the main frame counted; an id empty or too long is skipped.
    let many: Vec<_> = (0..40).map(|i| tree(&format!("C{i}"), vec![])).collect();
    assert_eq!(
        child_frames(&json!({"frameTree": tree("M", many)})).len(),
        MOST_FRAMES - 1
    );
    let odd = json!({"frameTree": tree("M", vec![tree("", vec![]), tree(&"x".repeat(129), vec![]), tree("ok", vec![])])});
    assert_eq!(child_frames(&odd), [("ok".to_owned(), 0)]);
    assert!(child_frames(&json!({"nothing": 1})).is_empty());
}

#[test]
fn a_frame_s_answer_is_read_only_in_its_shape_and_with_the_find_s_word() {
    let answer = |value: serde_json::Value| json!({"result": {"type": "object", "value": value}});
    let good = answer(json!({
        "nonce": "w", "count": 4, "current": 0, "chosen": 2, "more": false, "changed": true,
        "slots": [[1, 1, false], [2, 3, true], [9, 0, true], ["x", 0, true]], "top": 12.6,
    }));
    let (counted, top, more, changed) = counted_of(&good, "w", 2).unwrap();
    assert_eq!(
        counted,
        Counted {
            parent: None,
            count: 4,
            slots: vec![(1, 1, false), (2, 3, true)],
            chosen: 2,
        }
    );
    assert_eq!((top, more, changed), (Some(13), false, true));
    // Another word, a page's own script's answer, is refused.
    assert!(counted_of(&good, "other", 2).is_none());
    // A chosen match past the count is held to it; no top is none.
    let past = answer(json!({
        "nonce": "w", "count": 1, "current": 0, "chosen": 5, "more": true, "changed": false,
        "slots": [], "top": null,
    }));
    let (counted, top, ..) = counted_of(&past, "w", 0).unwrap();
    assert_eq!((counted.chosen, top), (1, None));
    let thrown = json!({"exceptionDetails": {}, "result": {"value": {"nonce": "w"}}});
    assert!(counted_of(&thrown, "w", 0).is_none());
}

#[test]
fn an_element_s_node_and_object_are_read_within_bounds() {
    assert_eq!(node_of(&json!({"backendNodeId": 9})), Some(9));
    assert_eq!(node_of(&json!({"backendNodeId": 0})), None);
    assert_eq!(
        object_of(&json!({"object": {"objectId": "1.2.3"}})).as_deref(),
        Some("1.2.3")
    );
    assert_eq!(
        object_of(&json!({"object": {"objectId": "x".repeat(300)}})),
        None
    );
}

#[test]
fn a_step_within_a_frame_is_its_own_and_a_move_across_frames_clears_the_one_before() {
    let counted = [
        Counted {
            parent: None,
            count: 2,
            slots: vec![(1, 1, true)],
            chosen: 1,
        },
        Counted {
            parent: Some(0),
            count: 3,
            slots: vec![(2, 0, true)],
            chosen: 0,
        },
        Counted {
            parent: Some(1),
            count: 1,
            slots: vec![],
            chosen: 0,
        },
    ];
    // Within the main frame, the next match is a step.
    assert_eq!(
        moves(&counted, Some((0, 0)), (0, 1), Some(false)),
        [Move::Step {
            frame: 0,
            backward: false
        }]
    );
    // Round its own end in one frame is a step too, when it is the next there.
    assert_eq!(
        moves(&counted, Some((0, 1)), (0, 0), Some(false)),
        [Move::Step {
            frame: 0,
            backward: false
        }]
    );
    // Into a nested frame: the one before cleared, the match made current, each frame above
    // scrolled to it, nearest first.
    assert_eq!(
        moves(&counted, Some((0, 0)), (2, 0), Some(false)),
        [
            Move::At { frame: 0, index: 0 },
            Move::At { frame: 2, index: 1 },
            Move::Show { frame: 1, child: 2 },
            Move::Show { frame: 0, child: 1 },
        ]
    );
    // The first match, with none current before.
    assert_eq!(
        moves(&counted, None, (1, 2), None),
        [
            Move::At { frame: 1, index: 3 },
            Move::Show { frame: 0, child: 1 }
        ]
    );
}
