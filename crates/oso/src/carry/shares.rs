//! How the terminals a restart carries share the room it leaves them (ADR 0133, "Scrollback
//! that does not fit, as amended"): one that needs less than an equal share gets what it
//! needs, and the others share what it leaves, so the largest lose lines first.
//!
//! Must not depend on: the terminals or the app; it is arithmetic on lengths.

/// The most bytes each terminal's state may take, in the order of `lens`, the bytes each
/// takes whole, so that all of them in base64 take at most `room`.
pub fn shares(lens: &[usize], room: usize) -> Vec<usize> {
    // In base64's groups, 3 bytes that take 4, so that no rounding passes the room.
    let mut left = room / 4;
    let mut smallest_first: Vec<usize> = (0..lens.len()).collect();
    smallest_first.sort_by_key(|&at| lens[at]);
    let mut shares = vec![0; lens.len()];
    for (done, at) in smallest_first.into_iter().enumerate() {
        let equal = left / (lens.len() - done);
        let share = lens[at].div_ceil(3).min(equal);
        shares[at] = share * 3;
        left -= share;
    }
    shares
}

#[cfg(test)]
mod tests {
    use super::shares;
    use crate::carry::base64::base64_len;

    /// The shares of `lens` in `room`, checked to fit it.
    fn fitting(lens: &[usize], room: usize) -> Vec<usize> {
        let shares = shares(lens, room);
        let all: usize = shares.iter().map(|&share| base64_len(share)).sum();
        assert!(all <= room, "{shares:?} take {all} of {room}");
        shares
    }

    #[test]
    fn terminals_that_all_fit_get_all_they_need() {
        let lens = [0, 1, 2, 3, 100, 1_000_000];
        let room = lens.iter().map(|&len| base64_len(len)).sum();
        let shares = fitting(&lens, room);
        assert!(shares.iter().zip(lens).all(|(&share, len)| share >= len));
    }

    #[test]
    fn the_largest_lose_first_and_share_what_the_small_ones_leave() {
        // 1200 groups: 100 and 200 go to the small ones, whatever their place.
        assert_eq!(
            fitting(&[9_000, 300, 30_000, 600], 4_800),
            [1_350, 300, 1_350, 600]
        );
        // One that needs a little over an equal share gets no more than the largest.
        assert_eq!(fitting(&[3_003, 90_000], 8_000), [3_000, 3_000]);
    }

    #[test]
    fn no_room_gives_nothing_and_no_terminal_needs_none() {
        assert_eq!(fitting(&[5, 7], 0), [0, 0]);
        assert_eq!(fitting(&[5, 7], 3), [0, 0]);
        assert!(fitting(&[], 100).is_empty());
    }
}
