//! A find's frames of other processes as the list of frame targets gives them: only this page's,
//! each under its parent, within the find's bounds, and a session's id only of its shape.
//!
//! Must not depend on: the app or CEF; answers in, frames out.

use serde_json::json;

use super::{frame_targets, main_of, session_of};

fn target(id: &str, parent: &str) -> serde_json::Value {
    json!({"targetId": id, "type": "iframe", "parentFrameId": parent, "url": "http://x/"})
}

#[test]
fn only_this_page_s_frames_join_each_under_its_parent() {
    let list = json!({"targetInfos": [
        // Nested in another cross-site frame listed after it.
        target("C", "B"),
        // Under the same-process frame `S`, the find's frame 1.
        target("B", "S"),
        // Under the main frame.
        target("A", "M"),
        // Another page's frames, and a target that is no frame.
        target("Z", "OTHER"),
        {"targetId": "P", "type": "page", "parentFrameId": "M"},
        {"targetId": "", "type": "iframe", "parentFrameId": "M"},
        {"targetId": "N", "type": "iframe"},
    ]});
    let known = [("S".to_owned(), 0)];
    assert_eq!(
        frame_targets(&list, "M", &known),
        [
            ("B".to_owned(), 1),
            ("A".to_owned(), 0),
            ("C".to_owned(), 2)
        ]
    );
    assert!(frame_targets(&json!({}), "M", &known).is_empty());
}

#[test]
fn the_find_s_bounds_hold_for_frames_of_other_processes() {
    // A chain deeper than the find goes: M > D1 > D2 > D3 > D4.
    let list = json!({"targetInfos": [
        target("D1", "M"), target("D2", "D1"), target("D3", "D2"), target("D4", "D3"),
    ]});
    let taken: Vec<String> = (frame_targets(&list, "M", &[]).into_iter())
        .map(|(id, _)| id)
        .collect();
    assert_eq!(taken, ["D1", "D2", "D3"]);
    // At most 16 frames, the main one and those known counted.
    let many: Vec<_> = (0..40).map(|n| target(&format!("F{n}"), "M")).collect();
    let known: Vec<(String, usize)> = (0..5).map(|n| (format!("S{n}"), 0)).collect();
    let list = json!({ "targetInfos": many });
    assert_eq!(frame_targets(&list, "M", &known).len(), 16 - 1 - 5);
    // A frame known already is not taken again.
    let list = json!({"targetInfos": [target("S0", "M")]});
    assert!(frame_targets(&list, "M", &known).is_empty());
}

#[test]
fn a_session_s_id_and_the_main_frame_s_are_kept_only_of_their_shape() {
    assert_eq!(
        session_of(&json!({"sessionId": "38740433D20CF877EB3817C679A749ED"})).as_deref(),
        Some("38740433D20CF877EB3817C679A749ED")
    );
    for bad in [
        json!({"sessionId": ""}),
        json!({"sessionId": "a\"b"}),
        json!({"sessionId": 7}),
        json!({}),
        json!({"sessionId": "a".repeat(129)}),
    ] {
        assert_eq!(session_of(&bad), None, "{bad}");
    }
    let tree = json!({"frameTree": {"frame": {"id": "M"}}});
    assert_eq!(main_of(&tree).as_deref(), Some("M"));
    assert_eq!(main_of(&json!({"frameTree": {"frame": {"id": ""}}})), None);
}
