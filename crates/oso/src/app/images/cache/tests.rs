//! Tests of the pixels kept in oso (ADR 0231, step 4d): what a key finds, the budget, which
//! entries leave first, and letting go of a buffer's old revisions.
//!
//! Must not depend on: the host or the views.

use std::sync::Arc;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::Editor;

use super::{BUDGET, Cache, Key, Pixels};

fn buffers() -> (BufferId, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.gif", ""));
    let other = editor.add_buffer(Buffer::from_text("b.gif", ""));
    (editor.window().buffer(), other)
}

fn key(buffer: BufferId, frame: u32) -> Key {
    Key {
        buffer,
        revision: 0,
        asked: (100, 100),
        frame,
    }
}

/// Pixels of `bytes` bytes.
fn pixels(bytes: usize) -> Pixels {
    Pixels {
        width: 1,
        height: 1,
        rgba: vec![0; bytes].into(),
        delay_ms: 40,
    }
}

#[test]
fn a_key_finds_its_pixels_and_another_revision_box_or_frame_does_not() {
    let (buffer, _) = buffers();
    let mut cache = Cache::default();
    let kept = pixels(16);
    let version = cache.put(key(buffer, 0), kept.clone());
    let (found, again) = cache.get(key(buffer, 0)).unwrap();
    assert!(Arc::ptr_eq(&found.rgba, &kept.rgba), "shared, not copied");
    assert_eq!(found.delay_ms, 40);
    assert_eq!(again, version, "the same pixels keep their version");
    let others = [
        Key {
            revision: 1,
            ..key(buffer, 0)
        },
        Key {
            asked: (100, 99),
            ..key(buffer, 0)
        },
        key(buffer, 1),
    ];
    for other in others {
        assert_eq!(cache.get(other), None, "{other:?}");
    }
    assert_eq!(cache.count(buffer, 0), 1);
    // Put again, it is counted once, and other pixels have another version.
    let other = cache.put(key(buffer, 0), pixels(16));
    assert_eq!(cache.bytes(), 16);
    assert_ne!(other, version);
    assert_eq!(cache.get(key(buffer, 0)).map(|(_, each)| each), Some(other));
}

#[test]
fn past_the_budget_the_least_recently_used_leave_and_drawn_ones_last() {
    let (buffer, _) = buffers();
    let mut cache = Cache::default();
    let quarter = usize::try_from(BUDGET / 4).unwrap();
    for frame in 0..4 {
        cache.put(key(buffer, frame), pixels(quarter));
    }
    assert_eq!(cache.bytes(), BUDGET, "exactly full");
    cache.next_frame();
    // Frame 0 is drawn, and 1 used again: 2 is the least recently used not drawn.
    cache.drawn(key(buffer, 0));
    cache.get(key(buffer, 1));
    cache.put(key(buffer, 4), pixels(quarter));
    assert!(!cache.holds(key(buffer, 2)));
    assert!(
        [0, 1, 3, 4]
            .iter()
            .all(|frame| cache.holds(key(buffer, *frame)))
    );
    // When only drawn ones are left to go, the least recently used of them goes.
    for frame in [1, 3, 4] {
        cache.drawn(key(buffer, frame));
    }
    cache.put(key(buffer, 5), pixels(quarter));
    assert!(!cache.holds(key(buffer, 0)), "drawn, but used longest ago");
    assert_eq!(cache.bytes(), BUDGET);
    // What was drawn a frame ago is not drawn in this one.
    cache.next_frame();
    cache.drawn(key(buffer, 5));
    cache.put(key(buffer, 6), pixels(quarter));
    assert!(
        !cache.holds(key(buffer, 3)),
        "not drawn now, and used longest ago"
    );
    assert!(cache.holds(key(buffer, 5)));
}

#[test]
fn pixels_past_the_budget_alone_are_not_kept() {
    let (buffer, _) = buffers();
    let mut cache = Cache::default();
    cache.put(key(buffer, 0), pixels(8));
    let past = usize::try_from(BUDGET + 1).unwrap();
    let before = cache.put(key(buffer, 2), pixels(8));
    let version = cache.put(key(buffer, 1), pixels(past));
    assert!(version > before, "a version even when not kept");
    assert!(!cache.holds(key(buffer, 1)));
    assert!(cache.holds(key(buffer, 0)), "nothing went for it");
}

#[test]
fn a_buffer_gone_or_loaded_again_lets_go_of_its_pixels() {
    let (buffer, other) = buffers();
    let mut cache = Cache::default();
    cache.put(key(buffer, 0), pixels(8));
    cache.put(key(other, 0), pixels(8));
    cache.retain(|each| (each == buffer).then_some(1), |_| false);
    assert!(!cache.holds(key(buffer, 0)), "another revision");
    assert!(!cache.holds(key(other, 0)), "gone");
    assert_eq!(cache.bytes(), 0);
}
