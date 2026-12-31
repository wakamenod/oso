//! Tests of the interface's bytes, with messages written here by hand.
//!
//! Must not depend on: an emulator, or curl.

use super::*;

/// A field of bytes.
fn bytes(field: u8, value: &[u8]) -> Vec<u8> {
    let mut made = vec![field << 3 | 2];
    let len = number(0, u32::try_from(value.len()).unwrap());
    made.extend(if len.is_empty() { &[0][..] } else { &len[1..] });
    made.extend(value);
    made
}

/// A picture as an emulator sends it, whose format says `size`.
pub(in crate::emulator) fn sent(size: (u32, u32), pixels: &[u8]) -> Vec<u8> {
    let format = [number(1, 2), number(3, size.0), number(4, size.1)].concat();
    [bytes(1, &format), bytes(4, pixels), number(5, 7)].concat()
}

#[test]
fn what_is_asked_has_the_interfaces_bytes() {
    assert_eq!(pictures((720, 1600)), [8, 2, 24, 0xd0, 5, 32, 0xc0, 12]);
    assert_eq!(shut_down(), [8, 5]);
    assert_eq!(framed(&[8, 5]), [0, 0, 0, 0, 2, 8, 5]);
}

#[test]
fn a_status_says_whether_the_device_started() {
    let version = bytes(1, b"37.3.10");
    let since = number(2, 90_000);
    let is = |parts: &[Vec<u8>]| has_started(&parts.concat());
    assert_eq!(
        is(&[version.clone(), since.clone(), number(3, 1)]),
        Some(true)
    );
    assert_eq!(is(&[version, since]), Some(false));
    assert_eq!(has_started(&[8]), None);
}

#[test]
fn a_picture_counts_only_with_as_many_pixels_as_it_says() {
    let pixels: Vec<u8> = (0..18).collect();
    let message = sent((3, 2), &pixels);
    let there = picture(&message).unwrap();
    assert_eq!((there.width, there.height), (3, 2));
    assert_eq!(message[there.pixels], pixels);
    for size in [
        (3, 3),
        (2, 2),
        (0, 2),
        (3, 0),
        (MAX_SIDE + 1, 2),
        (u32::MAX, u32::MAX),
    ] {
        assert_eq!(picture(&sent(size, &pixels)), None, "{size:?}");
    }
    assert_eq!(picture(&message[..message.len() - 3]), None);
    assert_eq!(picture(&[]), None);
}

#[test]
fn a_length_that_lies_gets_no_room() {
    let mut into = Vec::new();
    let mut read = |bytes: &[u8]| {
        let got = next(&mut { bytes }, &mut into, 1000).map_err(|e| e.kind());
        (got, into.capacity())
    };
    assert_eq!(read(&[]).0, Ok(false));
    assert_eq!(read(&[0, 0, 0, 0, 2, 8, 5]).0, Ok(true));
    let long = read(&[0, 0xff, 0xff, 0xff, 0xff, 1]);
    assert_eq!(long.0, Err(io::ErrorKind::InvalidData));
    assert!(long.1 <= 1000, "{}", long.1);
    assert_eq!(
        read(&[0, 0, 0, 3, 0xe8, 1]).0,
        Err(io::ErrorKind::UnexpectedEof)
    );
    assert_eq!(read(&[0, 0, 0]).0, Err(io::ErrorKind::InvalidData));
    assert_eq!(read(&[1, 0, 0, 0, 0]).0, Err(io::ErrorKind::InvalidData));
}

/// Bytes with no order in them, the same in each run.
fn noise(seed: u64) -> impl Iterator<Item = u8> {
    let mut state = seed | 1;
    std::iter::repeat_with(move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()[3]
    })
}

#[test]
fn no_bytes_make_it_fall() {
    let whole = sent((3, 2), &[9; 18]);
    for seed in 0..20_000 {
        let mut noise = noise(seed * 7919);
        let len = usize::from(noise.next().unwrap()) % 64;
        let any: Vec<u8> = noise.by_ref().take(len).collect();
        let mut bent = whole.clone();
        let at = usize::from(noise.next().unwrap()) % bent.len();
        bent[at] = noise.next().unwrap();
        for message in [any, bent] {
            let _ = has_started(&message);
            if let Some(there) = picture(&message) {
                assert!(message.get(there.pixels).is_some());
            }
        }
    }
}
