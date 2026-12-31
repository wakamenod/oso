//! Tests of the interface's bytes, with messages written here by hand.
//!
//! Must not depend on: an emulator, or curl.

use oso_device::message::{COMMAND, CONTROL, OPTION, SHIFT};

use super::*;

/// A picture as an emulator sends it, whose format says `size`.
pub(in crate::emulator) fn sent(size: (u32, u32), pixels: &[u8]) -> Vec<u8> {
    let format = [number(1, 2), number(3, size.0), number(4, size.1)].concat();
    [bytes(1, &format), bytes(4, pixels), number(5, 7)].concat()
}

/// The answer with one picture as a PNG, of which only the beginning is there.
pub(in crate::emulator) fn shot(width: u32, height: u32) -> Vec<u8> {
    let sides = [width.to_be_bytes(), height.to_be_bytes()].concat();
    bytes(4, &[b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", &sides[..]].concat())
}

#[test]
fn a_finger_and_a_press_have_the_interfaces_bytes() {
    let down = [18, 11, 10, 9, 8, 0x9c, 4, 16, 0xb0, 9, 32, 0x80, 8];
    assert_eq!(finger((540, 1200), true), down);
    assert_eq!(
        finger((540, 1200), false),
        [18, 8, 10, 6, 8, 0x9c, 4, 16, 0xb0, 9]
    );
    assert_eq!(
        finger((0, 0), false),
        [18, 2, 10, 0],
        "a lift with no place"
    );
    let back = [&[10, 10, 16, 2, 34, 6][..], b"GoBack"].concat();
    assert_eq!(pressed("GoBack"), back);
}

#[test]
fn a_png_says_its_size_and_one_that_lies_has_none() {
    let of = screen;
    assert_eq!(of(&shot(1080, 2400)), Some((1080, 2400)));
    for (width, height) in [(0, 2400), (1080, MAX_SIDE + 1)] {
        assert_eq!(of(&shot(width, height)), None);
    }
    assert_eq!(png_size(&png(&shot(1080, 2400)).unwrap()[..20]), None);
    // A picture that is turned a quarter has the screen's sides the other way round.
    for (says, size) in [(1, (1080, 2400)), (2, (2400, 1080)), (3, (1080, 2400))] {
        let format = bytes(1, &bytes(2, &number(1, says)));
        assert_eq!(of(&[format, shot(2400, 1080)].concat()), Some(size));
    }
}

#[test]
fn the_sensors_angles_go_there_and_back() {
    let set = angles_set([-5.0, 0.0, 90.0]);
    assert_eq!(set[..6], [8, 1, 26, 14, 10, 12]);
    assert_eq!(angles(&set), Some([-5.0, 0.0, 90.0]));
    assert_eq!(angles(&angles_asked()), None);
    assert_eq!(angles(&set[..set.len() - 1]), None);
    assert_eq!(angles(&angles_set([0.0, 0.0, f32::NAN])), None);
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

#[test]
fn a_key_is_a_whole_press_with_what_is_held_around_it() {
    // Its event: down is not said, and 1 is up. The code has the page of keyboards in front.
    let down = |code: u8| vec![10, 4, 24, code | 0x80, 0x80, 28];
    let up = |code: u8| vec![10, 6, 16, 1, 24, code | 0x80, 0x80, 28];
    let held = |code: u8, goes_up: bool| {
        let code = [24, code & 0x7f | 0x80, 0x81, 28];
        match goes_up {
            false => [&[10, 4][..], &code].concat(),
            true => [&[10, 6, 16, 1][..], &code].concat(),
        }
    };
    let of = |code: u8, modifiers: u8| typed(Typed::new(code, modifiers).unwrap());
    assert_eq!(of(4, 0), [down(4), up(4)]);
    assert_eq!(
        of(25, CONTROL | SHIFT),
        [
            held(0xe0, false),
            held(0xe1, false),
            down(25),
            up(25),
            held(0xe1, true),
            held(0xe0, true)
        ]
    );
    let all = CONTROL | SHIFT | OPTION | COMMAND;
    assert_eq!(of(4, all).len(), 10);
    // The one whose code does not arrive.
    assert_eq!(of(53, 0), [pressed("`")]);
    assert_eq!(of(53, SHIFT), [pressed("~")]);
    assert_eq!(
        of(53, CONTROL),
        [held(0xe0, false), pressed("`"), held(0xe0, true)]
    );
}

#[test]
fn a_text_for_the_clipboard_goes_as_it_is() {
    assert_eq!(clip("あ"), [10, 3, 0xe3, 0x81, 0x82]);
    let long = clip(&"a".repeat(1024 * 1024));
    assert_eq!(long[..4], [10, 0x80, 0x80, 0x40]);
    assert_eq!(long.len(), 4 + 1024 * 1024);
}
