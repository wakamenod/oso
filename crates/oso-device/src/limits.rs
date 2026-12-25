//! The bounds on a live picture (ADR 0357, step 2), which oso and the helper both check: the
//! helper before it asks for memory, oso before it makes any.
//!
//! Must not depend on: `message`, `channel` or `client`; plain numbers.

use std::time::Duration;

/// The longest side of a frame, in pixels.
pub const MAX_SIDE: u32 = 4096;

/// The most bytes of a frame, the ends of its rows among them.
pub const MAX_FRAME: usize = 64 << 20;

/// The frames the shared memory has room for.
pub const PLACES: u8 = 3;

/// Bytes a pixel: 8-bit BGRA.
pub const BYTES_PER_PIXEL: u32 = 4;

/// How long a helper has from its start to its first frame, and from a new size to a frame of it.
pub const FIRST_FRAME: Duration = Duration::from_secs(5);

/// How long the rest of a message may take once it has begun.
pub const MESSAGE_TIME: Duration = Duration::from_secs(5);

/// A helper that ends within this time of its start ended early, also if it gave frames: one that
/// shows a frame and ends, again and again, is not started for ever.
pub const EARLY: Duration = Duration::from_secs(10);

/// The early ends in a row after which no helper is started until the person asks again.
pub const EARLY_ENDS: u32 = 3;

/// The most bytes of the words a helper gives a reason in.
pub const MAX_WORDS: usize = 200;

/// The size of frames, which is within the bounds: there is no other way to make one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    width: u32,
    height: u32,
    stride: u32,
}

impl Layout {
    /// Frames of `width` × `height` pixels whose rows start `stride` bytes apart. `None` for a
    /// side of 0 or past [`MAX_SIDE`], a row shorter than its pixels, or a frame past
    /// [`MAX_FRAME`].
    pub fn new(width: u32, height: u32, stride: u32) -> Option<Self> {
        let side = 1..=MAX_SIDE;
        let within = side.contains(&width)
            && side.contains(&height)
            // At most 4096 * 4: it does not overflow.
            && stride >= width * BYTES_PER_PIXEL
            && u64::from(stride) * u64::from(height) <= MAX_FRAME as u64;
        within.then_some(Self {
            width,
            height,
            stride,
        })
    }

    /// Its width, in pixels.
    pub fn width(self) -> u32 {
        self.width
    }

    /// Its height, in pixels.
    pub fn height(self) -> u32 {
        self.height
    }

    /// The bytes from the start of a row to the start of the next.
    pub fn stride(self) -> u32 {
        self.stride
    }

    /// The bytes of a frame, at most [`MAX_FRAME`].
    pub fn frame_len(self) -> usize {
        self.stride as usize * self.height as usize
    }

    /// The bytes of the memory for [`PLACES`] frames.
    pub fn memory_len(self) -> usize {
        self.frame_len() * usize::from(PLACES)
    }

    /// Where the frame in `place` starts in that memory. `None` for a place there is not.
    pub fn start_of(self, place: u8) -> Option<usize> {
        (place < PLACES).then(|| self.frame_len() * usize::from(place))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{Layout, MAX_FRAME, MAX_SIDE, PLACES};

    #[test]
    fn a_phones_frame_is_within_the_bounds() {
        let layout = Layout::new(1206, 2622, 4864).unwrap();
        assert_eq!(layout.frame_len(), 12_753_408);
        assert_eq!(layout.memory_len(), 38_260_224);
        assert_eq!(layout.start_of(2), Some(2 * 12_753_408));
        assert_eq!(layout.start_of(PLACES), None);
    }

    #[test]
    fn a_size_past_a_bound_is_refused() {
        for (width, height, stride, what) in [
            (0, 10, 40, "no width"),
            (10, 0, 40, "no height"),
            (MAX_SIDE + 1, 1, 4 * (MAX_SIDE + 1), "too wide"),
            (1, MAX_SIDE + 1, 4, "too high"),
            (10, 10, 39, "a row shorter than its pixels"),
            (1, 1, u32::MAX, "a row past a frame"),
            (u32::MAX, u32::MAX, u32::MAX, "the most a peer can say"),
        ] {
            assert_eq!(Layout::new(width, height, stride), None, "{what}");
        }
        let most = Layout::new(MAX_SIDE, MAX_SIDE, 4 * MAX_SIDE).unwrap();
        assert_eq!(most.frame_len(), MAX_FRAME);
        assert_eq!(Layout::new(MAX_SIDE, MAX_SIDE, 4 * MAX_SIDE + 1), None);
    }

    proptest! {
        #[test]
        fn every_place_lies_in_the_memory(
            width in any::<u32>(), height in any::<u32>(), stride in any::<u32>(), place in any::<u8>(),
        ) {
            if let Some(layout) = Layout::new(width, height, stride) {
                prop_assert!(layout.frame_len() <= MAX_FRAME);
                if let Some(start) = layout.start_of(place) {
                    prop_assert!(start + layout.frame_len() <= layout.memory_len());
                }
            }
        }
    }
}
