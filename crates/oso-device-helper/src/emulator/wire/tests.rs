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

/// A picture's format, of a folded device that shows this part.
pub(in crate::emulator) fn folded(part: Part) -> Vec<u8> {
    let (size, at) = (part.size, part.at);
    let numbers = [(1, size.0), (2, size.1), (3, at.0), (4, at.1)];
    let folded = numbers.map(|(field, of)| number(field, of)).concat();
    bytes(1, &bytes(7, &folded))
}

/// What an emulator says of its hardware, whose whole screen is so large.
pub(in crate::emulator) fn hardware((width, height): (u32, u32)) -> Vec<u8> {
    let entries = [
        ("hw.lcd.width", width.to_string()),
        ("hw.gpu.mode", "host".into()),
        ("hw.lcd.height", height.to_string()),
    ];
    let entries = entries.map(|(key, value)| {
        bytes(
            1,
            &[bytes(1, key.as_bytes()), bytes(2, value.as_bytes())].concat(),
        )
    });
    bytes(5, &entries.concat())
}

#[test]
fn the_whole_screen_is_what_the_emulator_lists_with_its_hardware() {
    let status = [number(3, 1), hardware((2208, 1840))].concat();
    assert_eq!(whole_screen(&status), Some((2208, 1840)));
    assert_eq!(has_started(&status), Some(true));
    for none in [
        number(3, 1),
        hardware((0, 1840)),
        hardware((2208, MAX_SIDE + 1)),
        vec![0xff],
    ] {
        assert_eq!(whole_screen(&none), None);
    }
}

#[test]
fn a_folded_devices_picture_names_its_part_and_any_other_none() {
    let part = Part {
        at: (0, 40),
        size: (884, 2208),
    };
    assert!(is_folded(&folded(part)));
    assert!(!is_folded(&sent((2, 1), &[0; 6])));
    assert!(!is_folded(b"\xff\xff"));
    let format = [
        number(3, 2),
        number(4, 1),
        bytes(
            7,
            &[number(1, 884), number(2, 2208), number(4, 40)].concat(),
        ),
    ];
    let message = [bytes(1, &format.concat()), bytes(4, &[0; 6])].concat();
    assert_eq!(picture(&message).unwrap().part, Some(part));
    let plain = picture(&sent((2, 1), &[0; 6])).unwrap();
    assert_eq!(plain.part, None);
    // One with no size, or a size that no screen has, is no part.
    for none in [&[number(3, 9)][..], &[number(1, 9), number(2, 1 << 30)]] {
        assert_eq!(part_of(&none.concat()), None);
    }
}

#[test]
fn a_hinges_angle_is_set_and_read_as_one_number() {
    assert_eq!(hinge_asked(), [8, 10]);
    let set = hinge_set(180.0);
    assert_eq!(set, [8, 10, 26, 6, 10, 4, 0, 0, 0x34, 0x43]);
    // An answer has the same shape, with more in it.
    assert_eq!(hinge(&set), Some(180.0));
    assert_eq!(hinge(&angles_set([7.0, 0.0, 0.0])), Some(7.0));
    for none in [&[][..], &[8, 10], &hinge_set(f32::NAN)] {
        assert_eq!(hinge(none), None);
    }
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
