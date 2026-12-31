//! The messages' bytes: what is written reads back, and any bytes read as an error or a message,
//! never a panic, with a long fuzz run by hand.
//!
//! Must not depend on: `channel` or `client`.

use proptest::prelude::*;

use super::{
    Asked, Button, Error, Finger, Keys, Kind, MAX_MESSAGE, MAX_NAME, Name, Named, NamesPart,
    NoElements, PART_KEYS, PART_PLACES, Part, Place, Point, TextOver, Told, Typed, Words, body_len,
};
use crate::limits::{Layout, MAX_SIDE, MAX_WORDS, PLACES};

fn layout() -> impl Strategy<Value = Layout> {
    (1u32..=4096, 1u32..=2048, 0u32..512)
        .prop_filter_map("within the bounds", |(width, height, more)| {
            Layout::new(width, height, width * 4 + more)
        })
}

fn place() -> impl Strategy<Value = Place> {
    any::<([u16; 4], bool)>()
        .prop_filter_map("a width and a height", |([x, y, to_x, to_y], field)| {
            Place::new(Point { x, y }, Point { x: to_x, y: to_y }, field)
        })
}

fn part() -> impl Strategy<Value = Part> {
    let places = || prop::collection::vec(place(), 0..=PART_PLACES);
    let why = vec![NoElements::Missing, NoElements::Silent, NoElements::Busy];
    prop_oneof![
        places().prop_map(Part::More),
        (places(), any::<(bool, bool)>()).prop_map(|(places, (whole, moved))| Part::Last {
            places,
            whole,
            moved,
        }),
        prop::sample::select(why).prop_map(Part::None),
    ]
}

fn names() -> impl Strategy<Value = NamesPart> {
    let kinds = vec![
        Kind::Button,
        Kind::Field,
        Kind::PasswordField,
        Kind::Text,
        Kind::Other,
    ];
    let one = (
        place(),
        prop::sample::select(kinds),
        any::<String>(),
        any::<(Option<bool>, bool, bool)>(),
    );
    let one = one.prop_map(|(place, kind, name, (on, chosen, disabled))| {
        let (from, to) = (place.corner(), place.far_corner());
        NamesPart::One(Named {
            place: Place::new(from, to, kind.is_field()).unwrap(),
            kind,
            name: Name::new(&name),
            on,
            chosen,
            disabled,
        })
    });
    let why = vec![NoElements::Missing, NoElements::Silent, NoElements::Busy];
    prop_oneof![
        one,
        any::<(bool, bool)>().prop_map(|(whole, moved)| NamesPart::Last { whole, moved }),
        prop::sample::select(why).prop_map(NamesPart::None),
        Just(NamesPart::Stopped),
    ]
}

fn told() -> impl Strategy<Value = Told> {
    prop_oneof![
        any::<u32>().prop_map(|version| Told::Hello { version }),
        layout().prop_map(Told::Size),
        (0..PLACES).prop_map(|place| Told::Frame { place }),
        Just(Told::Off),
        Just(Told::Gone),
        any::<String>().prop_map(|text| Told::Missing(Words::new(&text))),
        any::<String>().prop_map(|text| Told::Failed(Words::new(&text))),
        any::<bool>().prop_map(Told::Hands),
        Just(Told::Typed),
        (any::<u32>(), part()).prop_map(|(search, part)| Told::Elements { search, part }),
        any::<(u32, u16, Option<bool>)>().prop_map(|(search, at, there)| Told::Still {
            search,
            at,
            there
        }),
        (any::<u32>(), names()).prop_map(|(look, part)| Told::Names { look, part }),
        any::<(u32, u16, Option<bool>)>().prop_map(|(look, at, there)| Told::NameStill {
            look,
            at,
            there
        }),
        (
            any::<u32>(),
            prop::sample::select(vec![
                TextOver::All,
                TextOver::Partly,
                TextOver::NoFocus,
                TextOver::NoEnglish,
            ]),
        )
            .prop_map(|(look, how)| Told::TextOver { look, how }),
        any::<(u32, bool)>().prop_map(|(number, on)| Told::Handed { number, on }),
    ]
}

fn asked() -> impl Strategy<Value = Asked> {
    prop_oneof![
        any::<u32>().prop_map(|len| Asked::Memory { len }),
        (0..PLACES).prop_map(|place| Asked::Free { place }),
        (
            prop::sample::select(vec![Finger::Down, Finger::Moves, Finger::Up]),
            any::<(u16, u16)>(),
        )
            .prop_map(|(finger, (x, y))| Asked::Touch {
                finger,
                at: Point { x, y },
            }),
        prop::sample::select(vec![Button::Home, Button::Lock]).prop_map(Asked::Press),
        any::<(u8, u8)>()
            .prop_filter_map("a key", |(code, held)| Typed::new(code, held % 16))
            .prop_map(Asked::Key),
        Just(Asked::Forget),
        any::<u32>().prop_map(|search| Asked::Elements { search }),
        any::<(u32, u16)>().prop_map(|(search, at)| Asked::Still { search, at }),
        any::<u32>().prop_map(|search| Asked::Leave { search }),
        any::<u32>().prop_map(|look| Asked::Names { look }),
        any::<u32>().prop_map(|look| Asked::LeaveNames { look }),
        any::<(u32, u16)>().prop_map(|(look, at)| Asked::NameStill { look, at }),
        (
            any::<(u32, u16, bool)>(),
            prop::collection::vec((4u8..50, 0u8..16), 0..=PART_KEYS),
        )
            .prop_filter_map("keys", |((look, at, last), keys)| {
                let keys: Option<Vec<_>> = (keys.into_iter())
                    .map(|(code, held)| Typed::new(code, held))
                    .collect();
                let keys = Keys::new(&keys?)?;
                Some(Asked::Type {
                    look,
                    at,
                    last,
                    keys,
                })
            }),
        any::<(u32, bool)>().prop_map(|(look, person)| Asked::StopTyping { look, person }),
        any::<u32>().prop_map(|number| Asked::Handed { number }),
        (1..=MAX_SIDE, 1..=MAX_SIDE).prop_map(|(width, height)| Asked::Fit { width, height }),
    ]
}

/// A message's body, whose length its first 4 bytes give.
fn body(bytes: &[u8]) -> &[u8] {
    let (head, body) = bytes.split_first_chunk::<4>().unwrap();
    assert_eq!(body_len(*head), Ok(body.len()));
    body
}

proptest! {
    #[test]
    fn what_is_written_reads_back(told in told(), asked in asked()) {
        prop_assert_eq!(Told::decode(body(&told.encode())), Ok(told));
        prop_assert_eq!(Asked::decode(body(&asked.encode())), Ok(asked));
    }

    #[test]
    fn a_message_cut_short_or_with_more_is_never_taken_for_a_size_or_a_place(
        layout in layout(), cut in 1usize..13,
    ) {
        let bytes = Told::Size(layout).encode();
        prop_assert_eq!(Told::decode(&bytes[4..4 + cut]), Err(Error::Short));
        let mut more = bytes[4..].to_vec();
        more.push(0);
        prop_assert_eq!(Told::decode(&more), Err(Error::Long));
    }

    #[test]
    fn any_bytes_read_as_an_error_or_a_message(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        let _ = (Told::decode(&bytes), Asked::decode(&bytes));
    }

    #[test]
    fn words_are_short_and_have_no_control_character(text in any::<String>()) {
        let words = Words::new(&text);
        prop_assert!(words.as_str().len() <= MAX_WORDS);
        prop_assert!(!words.as_str().contains(char::is_control));
    }
}

#[test]
fn sizes_and_places_past_the_limits_are_errors() {
    let size = |sides: [u32; 3]| {
        let mut body = vec![2];
        body.extend(sides.into_iter().flat_map(u32::to_le_bytes));
        Told::decode(&body)
    };
    assert_eq!(
        size([1206, 2622, 4800]),
        Err(Error::Bounds),
        "a row too short"
    );
    assert_eq!(size([5000, 10, 20_000]), Err(Error::Bounds), "too wide");
    assert_eq!(size([1, 4096, u32::MAX]), Err(Error::Bounds), "too large");
    assert_eq!(size([0, 0, 0]), Err(Error::Bounds), "nothing");
    assert_eq!(Told::decode(&[3, PLACES]), Err(Error::Bounds));
    assert_eq!(Asked::decode(&[2, PLACES]), Err(Error::Bounds));
    assert_eq!(Asked::decode(&[3, 3, 0, 0, 0, 0]), Err(Error::Bounds));
    assert_eq!(Asked::decode(&[4, 2]), Err(Error::Bounds));
    for (width, height) in [(0, 9), (9, 0), (MAX_SIDE + 1, 9), (9, u32::MAX)] {
        let fit = Asked::Fit { width, height }.encode();
        assert_eq!(Asked::decode(body(&fit)), Err(Error::Bounds));
    }
    assert_eq!(Told::decode(&[8, 2]), Err(Error::Bounds));
}

#[test]
fn the_most_places_fit_a_message_and_more_or_empty_ones_are_errors() {
    let place = |to: u16| Place::new(Point { x: 1, y: 1 }, Point { x: to, y: 9 }, true);
    assert_eq!(place(1), None);
    let search = u32::MAX;
    let full = |count| Told::Elements {
        search,
        part: Part::Last {
            places: vec![place(9).unwrap(); count],
            whole: true,
            moved: true,
        },
    };
    let bytes = full(PART_PLACES).encode();
    assert!(bytes.len() <= 4 + MAX_MESSAGE);
    assert_eq!(Told::decode(&bytes[4..]), Ok(full(PART_PLACES)));
    // More are never written, and never read.
    let cut = full(PART_PLACES + 1).encode();
    assert_eq!(Told::decode(&cut[4..]), Ok(full(PART_PLACES)));
    let one = &bytes[bytes.len() - 9..];
    let more = [&bytes[4..], one].concat();
    assert_eq!(Told::decode(&more), Err(Error::Long));
    assert_eq!(Told::decode(&bytes[4..bytes.len() - 1]), Err(Error::Short));
    let head = [10, 0, 0, 0, 0, 0];
    let empty = [&head[..], &[5, 0, 5, 0, 5, 0, 9, 0, 0]].concat();
    assert_eq!(Told::decode(&empty), Err(Error::Bounds));
    let other = [&head[..], &[5, 0, 5, 0, 6, 0, 9, 0, 2]].concat();
    assert_eq!(Told::decode(&other), Err(Error::Bounds), "a third kind");
}

#[test]
fn a_name_is_one_line_of_160_bytes_and_says_when_it_was_cut() {
    let name = Name::new(" \u{1b}Add\nto\tcart\u{7f} ");
    assert_eq!((name.as_str(), name.is_cut()), ("Add to cart", false));
    let most = "a".repeat(MAX_NAME);
    assert!(!Name::new(&most).is_cut());
    let long = Name::new(&"あ".repeat(100));
    assert_eq!((long.as_str().len(), long.is_cut()), (159, true));
    assert_eq!(format!("{long:?}"), "Name(..)", "it may be private");
}

#[test]
fn the_longest_name_fits_a_message_and_what_no_helper_writes_is_an_error() {
    let place = Place::new(Point { x: 1, y: 1 }, Point { x: 9, y: 9 }, false).unwrap();
    let told = Told::Names {
        look: u32::MAX,
        part: NamesPart::One(Named {
            place,
            kind: Kind::Button,
            name: Name::new(&"a".repeat(MAX_NAME)),
            on: Some(true),
            chosen: true,
            disabled: true,
        }),
    };
    let bytes = told.encode();
    assert!(bytes.len() <= 4 + MAX_MESSAGE);
    assert_eq!(Told::decode(&bytes[4..]), Ok(told));
    let more = [&bytes[4..], b"a"].concat();
    assert_eq!(Told::decode(&more), Err(Error::Long));
    // The tag, the look, the part and the place's edges come before whether it takes text.
    let with = |at: usize, byte| {
        let mut body = bytes[4..].to_vec();
        body[at] = byte;
        Told::decode(&body)
    };
    assert_eq!(with(5, 4), Err(Error::Unknown), "a fifth part");
    assert_eq!(with(14, 1), Err(Error::Bounds), "a button that takes text");
    assert_eq!(with(15, 9), Err(Error::Bounds), "a tenth kind");
    assert_eq!(with(16, 3), Err(Error::Bounds), "neither on nor off");
    assert_eq!(with(20, 0xff), Err(Error::Text));
    // Its control characters go when it is read, too.
    let Ok(Told::Names {
        part: NamesPart::One(named),
        ..
    }) = with(21, 0x1b)
    else {
        panic!("not read");
    };
    assert!(!named.name.as_str().contains(char::is_control));
}

#[test]
fn only_the_keys_oso_knows_with_the_modifiers_it_knows_are_read() {
    let key = |code, held| Asked::decode(&[5, code, held]);
    for code in [4, 30, 49, 51, 56, 58, 69, 73, 82, 104, 115] {
        assert!(matches!(key(code, 0), Ok(Asked::Key(_))), "{code}");
        assert_eq!(key(code, 16), Err(Error::Bounds), "a fifth modifier");
    }
    // None, an error of a keyboard's, one no US keyboard has, caps lock, power and a modifier.
    for code in [0, 1, 3, 50, 57, 70, 83, 102, 103, 116, 0xe0, 0xff] {
        assert_eq!(key(code, 0), Err(Error::Bounds), "{code}");
    }
    assert_eq!(Asked::decode(&[5, 4]), Err(Error::Short));
    assert_eq!(Asked::decode(&[5, 4, 0, 0]), Err(Error::Long));
}

#[test]
fn a_key_printed_for_debugging_says_nothing_of_itself() {
    let shown = |code, held| format!("{:?}", Asked::Key(Typed::new(code, held).unwrap()));
    assert_eq!(shown(4, 0), "Key(Typed(..))");
    assert_eq!(shown(4, 0), shown(39, 15));
}

#[test]
fn what_is_held_with_a_key_goes_down_in_one_order() {
    let held = |bits| Typed::new(4, bits).unwrap().held().collect::<Vec<_>>();
    assert_eq!(held(0), []);
    assert_eq!(held(super::COMMAND), [0xe3]);
    assert_eq!(held(15), [0xe0, 0xe1, 0xe2, 0xe3]);
}

#[test]
fn lengths_and_tags_no_message_has_are_errors() {
    assert_eq!(body_len(0u32.to_le_bytes()), Err(Error::Short));
    assert_eq!(body_len(u32::MAX.to_le_bytes()), Err(Error::Long));
    assert_eq!(body_len(256u32.to_le_bytes()), Ok(MAX_MESSAGE));
    assert_eq!(Told::decode(&[]), Err(Error::Short));
    assert_eq!(Told::decode(&[99]), Err(Error::Unknown));
    assert_eq!(Told::decode(&[4, 0]), Err(Error::Long));
    assert_eq!(Told::decode(&[6, 0xff]), Err(Error::Text));
}

#[test]
fn a_reason_is_cut_at_a_characters_edge_and_its_escapes_go() {
    let words = Words::new("\u{1b}[31mno SimDevice\r\n\u{7f}");
    assert_eq!(words.as_str(), "[31mno SimDevice");
    let long = Words::new(&"あ".repeat(100));
    assert_eq!(long.as_str().len(), 198);
}

/// The long run, by hand: `cargo test -p oso-device -- --ignored`.
#[test]
#[ignore = "long"]
fn fuzz_the_protocol() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig::with_cases(5_000_000));
    let bytes = (0u8..14, prop::collection::vec(any::<u8>(), 0..64));
    runner
        .run(&bytes, |(tag, mut bytes)| {
            bytes.insert(0, tag);
            if let Ok(told) = Told::decode(&bytes) {
                prop_assert_eq!(Told::decode(&told.encode()[4..]), Ok(told));
            }
            let _ = Asked::decode(&bytes);
            Ok(())
        })
        .unwrap();
}

#[test]
fn a_text_is_not_printed_and_no_more_of_it_than_fits_is_taken() {
    let key = |code| Typed::new(code, 0).unwrap();
    let ask = |keys: &[Typed]| {
        Some(Asked::Type {
            look: 1,
            at: 2,
            last: true,
            keys: Keys::new(keys)?,
        })
    };
    let printed = |keys: &[Typed]| format!("{:?}", ask(keys).unwrap());
    assert_eq!(printed(&[key(4)]), printed(&[key(5), key(6)]));
    let full = [key(4); PART_KEYS];
    let bytes = ask(&full).unwrap().encode();
    assert!(ask(&[key(4); PART_KEYS + 1]).is_none());
    let mut more = body(&bytes).to_vec();
    more.extend([4, 0]);
    assert_eq!(Asked::decode(&more), Err(Error::Long));
    // A code that is no key, and half a key.
    let mut wrong = body(&bytes).to_vec();
    *wrong.iter_mut().rev().nth(1).unwrap() = 0;
    assert_eq!(Asked::decode(&wrong), Err(Error::Bounds));
    wrong.pop();
    assert!(Asked::decode(&wrong).is_err());
}
