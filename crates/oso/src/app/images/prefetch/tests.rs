//! Tests of decoding an animation's frames ahead (ADR 0231, step 4d): each frame the cache
//! lacks asked once, first to last, one at a time, one animation after another, and stopping.
//!
//! Must not depend on: the host or the viewer; answers are made here.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::Editor;
use oso_view::client::{Answer, Ask};

use super::{MOST, Prefetch, Prefetches, fits};
use crate::app::images::cache::{Cache, Key, Pixels};

fn buffers() -> (BufferId, BufferId) {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.gif", ""));
    let other = editor.add_buffer(Buffer::from_text("b.gif", ""));
    (editor.window().buffer(), other)
}

fn prefetch(slot: u64, buffer: BufferId, frames: u32) -> Prefetch {
    Prefetch::new(slot, (buffer, 0), PathBuf::from("/p/a.gif"), (8, 8), frames)
}

fn pixels(frame: u32) -> Answer {
    Answer::Pixels {
        width: 8,
        height: 8,
        frame,
        delay_ms: 100,
        rgba: vec![0; 8 * 8 * 4].into(),
    }
}

/// The frame `prefetches` asks for next, with its slot.
fn asks(prefetches: &mut Prefetches, cache: &Cache) -> Option<(u64, u32)> {
    match prefetches.next_ask(cache)? {
        (slot, _, Ask::Decode { frame, .. }) => Some((slot, frame)),
        (_, _, Ask::Probe | Ask::Page { .. } | Ask::Outline | Ask::Labels | Ask::Text { .. }) => {
            panic!("only decodes")
        }
    }
}

#[test]
fn each_frame_the_cache_lacks_is_asked_once_in_order_one_at_a_time() {
    let (buffer, _) = buffers();
    let mut cache = Cache::default();
    let key = Key {
        buffer,
        revision: 0,
        asked: (8, 8),
        frame: 1,
    };
    let kept = Pixels {
        width: 8,
        height: 8,
        rgba: vec![0; 256].into(),
        delay_ms: 100,
    };
    cache.put(key, kept);
    let mut prefetches = Prefetches::default();
    prefetches.start(prefetch(9, buffer, 4));
    prefetches.start(prefetch(10, buffer, 4));
    let mut asked = Vec::new();
    while let Some((slot, frame)) = asks(&mut prefetches, &cache) {
        assert_eq!(asks(&mut prefetches, &cache), None, "one at a time");
        assert!(prefetches.owns(slot));
        asked.push(frame);
        prefetches.answered(pixels(frame), &mut cache);
    }
    assert_eq!(
        asked,
        [0, 2, 3],
        "frame 1 was kept; the same animation twice is once"
    );
    assert_eq!(cache.count(buffer, 0), 4);
}

#[test]
fn animations_take_turns_and_an_answer_with_no_pixels_stops_one() {
    let (buffer, other) = buffers();
    let mut cache = Cache::default();
    let mut prefetches = Prefetches::default();
    prefetches.start(prefetch(1, buffer, 3));
    prefetches.start(prefetch(2, other, 2));
    assert_eq!(asks(&mut prefetches, &cache), Some((1, 0)));
    prefetches.answered(Answer::TimedOut, &mut cache);
    assert!(!prefetches.owns(1));
    // The next one's turn.
    assert_eq!(asks(&mut prefetches, &cache), Some((2, 0)));
    prefetches.answered(pixels(0), &mut cache);
    assert_eq!(asks(&mut prefetches, &cache), Some((2, 1)));
    // Its buffer was loaded again meanwhile: the answer is not kept, and nothing more is asked.
    prefetches.keep(|each| Some(u64::from(each == other)));
    prefetches.answered(pixels(1), &mut cache);
    assert_eq!(asks(&mut prefetches, &cache), None);
    assert_eq!(cache.count(other, 0), 1);
}

#[test]
fn only_frames_within_half_the_cache_are_decoded_ahead() {
    let side = 1024;
    let frame = u64::from(side) * u64::from(side) * 4;
    let most = u32::try_from(MOST / frame).unwrap();
    assert!(fits(most, (side, side)));
    assert!(!fits(most + 1, (side, side)));
}
