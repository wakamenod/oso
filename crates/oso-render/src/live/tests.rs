//! Who holds which buffer, with no GPU in it. The frames themselves are tested with the pixels,
//! in `paint`.
//!
//! Must not depend on: a GPU.

use super::Held;

/// Takes a free buffer or makes one named `name`, as `LiveFrames::free` does.
fn take(held: &mut Held<u32>, name: u32) -> Option<u32> {
    held.free.pop().or_else(|| held.may_make().then_some(name))
}

#[test]
fn there_are_three_buffers_and_a_fourth_frame_finds_none() {
    let mut held = Held::new();
    assert!(held.resize((4, 4)).is_empty());
    assert_eq!(
        [1, 2, 3, 4].map(|name| take(&mut held, name)),
        [Some(1), Some(2), Some(3), None]
    );
    assert_eq!(held.back(1, 2), None, "kept");
    assert_eq!(take(&mut held, 5), Some(2), "the one that came back");
    assert_eq!(take(&mut held, 6), None);
}

#[test]
fn a_new_size_keeps_no_buffer_of_the_old_even_when_the_old_size_returns() {
    let mut held = Held::new();
    held.resize((4, 4));
    let (first, second) = (take(&mut held, 1), take(&mut held, 2));
    assert_eq!((first, held.back(1, 1)), (Some(1), None));
    assert_eq!(held.resize((8, 4)), [1], "the free one goes");
    assert_eq!(held.resize((4, 4)), []);
    assert_eq!((second, held.back(1, 2)), (Some(2), Some(2)), "not kept");
    held.lost(1);
    assert!(!held.failed, "nor is its failure this round's");
    assert_eq!(
        [3, 4, 5, 6].map(|name| take(&mut held, name)),
        [Some(3), Some(4), Some(5), None]
    );
}

#[test]
fn a_buffer_that_could_not_be_mapped_leaves_room_for_another() {
    let mut held = Held::<u32>::new();
    held.resize((4, 4));
    for name in 1..=3 {
        take(&mut held, name);
    }
    held.lost(1);
    assert!(held.failed);
    assert_eq!(take(&mut held, 4), Some(4));
    assert_eq!(take(&mut held, 5), None);
}
