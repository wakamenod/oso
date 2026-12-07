//! The messages' bytes: what is written reads back, and any bytes read as an error or a
//! message, never a panic, with a long fuzz run by hand.
//!
//! Must not depend on: `channel`.

use proptest::prelude::*;

use super::{Error, Format, MAX_MESSAGE, Refusal, Reply, Request, body_len};
use crate::limits::{MAP_LEN, MAX_SIDE};

fn request() -> impl Strategy<Value = Request> {
    prop_oneof![
        (any::<u32>(), any::<u32>())
            .prop_map(|(version, map_len)| Request::Hello { version, map_len }),
        any::<u64>().prop_map(|id| Request::Probe { id }),
        (any::<u64>(), any::<u32>(), any::<u32>(), any::<u32>()).prop_map(
            |(id, max_width, max_height, frame)| Request::Decode {
                id,
                max_width,
                max_height,
                frame,
            }
        ),
        (any::<u64>(), any::<u32>()).prop_map(|(id, page)| Request::Page { id, page }),
        any::<u64>().prop_map(|id| Request::Outline { id }),
        any::<u64>().prop_map(|id| Request::Labels { id }),
        (any::<u64>(), any::<u32>()).prop_map(|(id, page)| Request::Text { id, page }),
    ]
}

fn format() -> impl Strategy<Value = Format> {
    prop_oneof![
        Just(Format::Png),
        Just(Format::Jpeg),
        Just(Format::Gif),
        Just(Format::Webp),
        Just(Format::Bmp),
        Just(Format::Svg),
        Just(Format::Heic),
        Just(Format::Tiff),
        Just(Format::Pdf),
    ]
}

fn refusal() -> impl Strategy<Value = Refusal> {
    prop_oneof![
        Just(Refusal::Unknown),
        (any::<u32>(), any::<u32>())
            .prop_map(|(width, height)| Refusal::TooLarge { width, height }),
        Just(Refusal::FileTooLarge),
        Just(Refusal::NoFrame),
        Just(Refusal::Memory),
        Just(Refusal::TooManyPages),
        Just(Refusal::Locked),
    ]
}

fn info(
    ((id, format, width, height, frames), orientation): ((u64, Format, u32, u32, u32), u8),
) -> Reply {
    Reply::Info {
        id,
        format,
        width,
        height,
        frames,
        orientation,
    }
}

fn pixels((id, width, height, frame, delay_ms): (u64, u32, u32, u32, u32)) -> Reply {
    Reply::Pixels {
        id,
        width,
        height,
        frame,
        delay_ms,
    }
}

/// Replies that may be sent: pixels that fit in the mapping.
fn reply() -> impl Strategy<Value = Reply> {
    let infos = (
        (
            any::<u64>(),
            format(),
            any::<u32>(),
            any::<u32>(),
            any::<u32>(),
        ),
        1u8..=8,
    );
    let fitting = (
        any::<u64>(),
        1u32..=4096,
        1u32..=4096,
        any::<u32>(),
        any::<u32>(),
    );
    let refused = (any::<u64>(), refusal());
    prop_oneof![
        Just(Reply::Ready),
        infos.prop_map(info),
        fitting.prop_map(pixels),
        refused.prop_map(|(id, refusal)| Reply::Refused { id, refusal }),
        any::<u64>().prop_map(|id| Reply::Failed { id }),
        (any::<u64>(), any::<u32>(), 1u32.., 1u32.., 0u8..=3).prop_map(
            |(id, page, width, height, turns)| Reply::Page {
                id,
                page,
                width,
                height,
                turns,
            }
        ),
        (any::<u64>(), 0..=MAP_LEN as u32, any::<u32>())
            .prop_map(|(id, len, count)| Reply::Listed { id, len, count }),
    ]
}

/// The body of an encoded message, after checking its length.
fn body(bytes: &[u8]) -> &[u8] {
    let (head, body) = bytes.split_first_chunk::<4>().unwrap();
    assert_eq!(body_len(*head), Ok(body.len()));
    body
}

/// Reads `bytes` as a whole message of either kind, as a peer would: no panic, whatever they
/// are.
fn read_anything(bytes: &[u8]) {
    if let Some((head, rest)) = bytes.split_first_chunk::<4>()
        && let Ok(len) = body_len(*head)
    {
        let body = &rest[..len.min(rest.len())];
        let _ = Request::decode(body);
        if let Ok(Reply::Pixels { width, height, .. }) = Reply::decode(body) {
            assert!(u64::from(width) * u64::from(height) <= MAP_LEN as u64 / 4);
        }
    }
    let _ = Request::decode(bytes);
    let _ = Reply::decode(bytes);
}

proptest! {
    #[test]
    fn a_request_reads_back_as_it_was_written(request in request()) {
        prop_assert_eq!(Request::decode(body(&request.encode())), Ok(request));
    }

    #[test]
    fn a_reply_reads_back_as_it_was_written(reply in reply()) {
        prop_assert_eq!(Reply::decode(body(&reply.encode())), Ok(reply));
    }

    #[test]
    fn any_bytes_read_as_an_error_or_a_message_never_a_panic(
        bytes in proptest::collection::vec(any::<u8>(), 0..=MAX_MESSAGE + 8)
    ) {
        read_anything(&bytes);
    }

    #[test]
    fn a_message_cut_short_or_with_bytes_over_is_an_error(
        request in request(),
        cut in 1usize..8,
        extra in 1u8..=255,
    ) {
        let bytes = request.encode();
        let body = &bytes[4..];
        let short = &body[..body.len().saturating_sub(cut)];
        prop_assert!(Request::decode(short).is_err());
        let mut long = body.to_vec();
        long.push(extra);
        prop_assert_eq!(Request::decode(&long), Err(Error::Long));
    }
}

#[test]
fn pixels_past_the_mapping_or_of_no_size_are_refused() {
    let pixels = |width, height| {
        Reply::Pixels {
            id: 1,
            width,
            height,
            frame: 0,
            delay_ms: 0,
        }
        .encode()
    };
    assert!(
        Reply::decode(body(&pixels(4096, 4096))).is_ok(),
        "64 MiB fits"
    );
    assert_eq!(Reply::decode(&pixels(4097, 4096)[4..]), Err(Error::Bounds));
    assert_eq!(
        Reply::decode(&pixels(MAX_SIDE, MAX_SIDE)[4..]),
        Err(Error::Bounds)
    );
    assert_eq!(Reply::decode(&pixels(0, 10)[4..]), Err(Error::Bounds));
}

#[test]
fn a_page_of_no_size_a_turn_past_three_or_a_list_past_the_mapping_is_refused() {
    let page = |width, height, turns| {
        Reply::Page {
            id: 1,
            page: 0,
            width,
            height,
            turns,
        }
        .encode()
    };
    assert_eq!(Reply::decode(body(&page(0, 5, 0))), Err(Error::Bounds));
    assert_eq!(Reply::decode(body(&page(5, 5, 4))), Err(Error::Unknown));
    let listed = Reply::Listed {
        id: 1,
        len: MAP_LEN as u32 + 1,
        count: 1,
    }
    .encode();
    assert_eq!(Reply::decode(body(&listed)), Err(Error::Bounds));
}

#[test]
fn an_orientation_past_exif_s_eight_is_refused() {
    let with = |orientation| {
        let mut bytes = info(((1, Format::Jpeg, 2, 1, 1), 1)).encode();
        *bytes.last_mut().unwrap() = orientation;
        bytes
    };
    for orientation in 1..=8 {
        assert!(Reply::decode(body(&with(orientation))).is_ok());
    }
    for orientation in [0, 9, 255] {
        assert_eq!(Reply::decode(body(&with(orientation))), Err(Error::Unknown));
    }
}

#[test]
fn a_length_of_nothing_or_past_the_most_is_refused() {
    assert_eq!(body_len(0u32.to_le_bytes()), Err(Error::Short));
    assert_eq!(
        body_len((MAX_MESSAGE as u32 + 1).to_le_bytes()),
        Err(Error::Long)
    );
    assert_eq!(body_len(u32::MAX.to_le_bytes()), Err(Error::Long));
    assert!(Request::decode(&[9]).is_err());
    assert!(Reply::decode(&[]).is_err());
}

/// The long run of [`any_bytes_read_as_an_error_or_a_message_never_a_panic`], with mutated
/// messages too: `cargo test -p oso-view -- --ignored`.
#[test]
#[ignore = "a long fuzz run, by hand"]
fn fuzz_the_protocol() {
    let config = ProptestConfig {
        cases: 2_000_000,
        ..ProptestConfig::default()
    };
    proptest!(config, |(
        message in prop_oneof![
            request().prop_map(|request| request.encode()),
            reply().prop_map(|reply| reply.encode()),
        ],
        flips in proptest::collection::vec((any::<usize>(), any::<u8>()), 0..4),
        noise in proptest::collection::vec(any::<u8>(), 0..=MAX_MESSAGE + 8),
    )| {
        let mut bytes = message;
        for (at, byte) in flips {
            let at = at % bytes.len();
            bytes[at] ^= byte;
        }
        read_anything(&bytes);
        read_anything(&noise);
    });
}
