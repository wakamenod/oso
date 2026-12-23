//! The protocol's reader: lines however their bytes are cut, the bounds, what is no message, and
//! what is taken of a device; with properties over any bytes.
//!
//! Must not depend on: processes; the bytes are made here.

use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;

/// The lines of `pieces`, and how many were too long.
fn lines(pieces: &[&[u8]]) -> (Vec<Vec<u8>>, usize) {
    let mut lines = Lines::default();
    let mut found = Vec::new();
    for piece in pieces {
        lines.feed(piece, |line| found.push(line.to_vec()));
    }
    (found, lines.take_dropped())
}

#[test]
fn a_line_is_whole_however_its_bytes_come() {
    let (found, dropped) = lines(&[b"[{\"ev", b"ent\":1}]\r", b"\nwords\n\nno", b" end"]);
    assert_eq!(found, [&b"[{\"event\":1}]"[..], b"words", b""]);
    assert_eq!(dropped, 0);
}

#[test]
fn a_line_past_the_bound_is_dropped_and_the_next_is_read() {
    let most = vec![b'a'; MAX_LINE];
    let (found, dropped) = lines(&[&most, b"\nb\n"]);
    assert_eq!((found.len(), found[0].len(), dropped), (2, MAX_LINE, 0));
    let (found, dropped) = lines(&[&most, b"a", &most, b"\nb\n"]);
    assert_eq!((found, dropped), (vec![b"b".to_vec()], 1));
}

#[test]
fn nothing_is_held_of_a_line_that_never_ends() {
    let mut lines = Lines::default();
    let piece = vec![b'a'; MAX_LINE / 2];
    for _ in 0..8 {
        lines.feed(&piece, |_| panic!("no line ended"));
        assert!(lines.part.capacity() <= 2 * MAX_LINE);
    }
    assert_eq!((lines.part.capacity(), lines.dropped), (0, 1));
}

#[test]
fn an_event_and_the_answers_are_read() {
    assert_eq!(
        read(br#"[{"event":"daemon.connected","params":{"version":"0.6.1"}}]"#),
        Said::Event {
            name: "daemon.connected".into(),
            params: json!({"version": "0.6.1"}),
        }
    );
    assert_eq!(
        read(br#" [{"id":3,"result":[1]}] "#),
        Said::Answer {
            id: 3,
            result: Ok(json!([1])),
        }
    );
    // An answer with nothing to give has no result.
    assert_eq!(
        read(br#"[{"id":4}]"#),
        Said::Answer {
            id: 4,
            result: Ok(Value::Null),
        }
    );
    let failed = json!([{"id": 5, "error": "no\u{202e}ne\u{1b}[31m", "trace": "#0"}]);
    assert_eq!(
        read(failed.to_string().as_bytes()),
        Said::Answer {
            id: 5,
            result: Err("no\\u{202e}ne\\u{1b}[31m".into()),
        }
    );
}

#[test]
fn what_is_no_message_is_the_tools_words() {
    let deep = format!(
        "[{{\"event\":\"x\",\"params\":{}{}}}]",
        "[".repeat(200),
        "]".repeat(200)
    );
    let long = format!("[{{\"event\":\"{}\"}}]", "x".repeat(MAX_METHOD + 1));
    for line in [
        "Downloading Dart SDK...",
        "",
        "[]",
        "[1]",
        "[{}]",
        "{\"event\":\"x\"}",
        "[{\"event\":\"x\"},{\"event\":\"y\"}]",
        "[{\"event\":\"x\"}] and more",
        "[{\"event\": nope}]",
        "[{\"event\":7}]",
        "[{\"id\":\"three\"}]",
        "[{\"id\":-1}]",
        "[{\"id\":1,\"method\":\"app.exposeUrl\"}]",
        &deep,
        &long,
    ] {
        assert_eq!(read(line.as_bytes()), Said::Words, "{line:.80}");
    }
    assert_eq!(read(b"[{\"event\":\"\xff\"}]"), Said::Words);
}

#[test]
fn a_request_is_one_line_the_reader_reads() {
    let line = request(7, "emulator.launch", Some(json!({"emulatorId": "a\nb"})));
    assert_eq!(line.iter().filter(|&&byte| byte == b'\n').count(), 1);
    let sent: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(
        sent,
        json!([{"id": 7, "method": "emulator.launch", "params": {"emulatorId": "a\nb"}}])
    );
    let bare: Value = serde_json::from_slice(&request(1, "device.enable", None)).unwrap();
    assert_eq!(bare, json!([{"id": 1, "method": "device.enable"}]));
}

#[test]
fn a_device_is_taken_by_a_plain_id_and_its_name_cleaned() {
    let taken = device(&json!({
        "id": "emulator-5554", "name": "Pixel\u{202e} 8", "platform": "android-arm64",
        "emulator": true, "emulatorId": "Pixel_8",
    }));
    assert_eq!(
        taken,
        Some(Device {
            id: "emulator-5554".into(),
            name: "Pixel\\u{202e} 8".into(),
            platform: "android-arm64".into(),
            emulator: Some("Pixel_8".into()),
        })
    );
    // With no name it goes by its id.
    let bare = device(&json!({"id": "macos", "emulatorId": null})).unwrap();
    assert_eq!(
        (&*bare.name, &*bare.platform, bare.emulator),
        ("macos", "", None)
    );
    let long = "x".repeat(MAX_NAME + 1);
    for id in ["", "-d", "a\nb", "a\u{200b}b", &long] {
        assert_eq!(device(&json!({"id": id, "name": "x"})), None, "{id:?}");
        assert_eq!(emulator(&json!({"id": id, "name": "x"})), None, "{id:?}");
    }
    assert_eq!(device(&json!({"id": 7})), None);
}

#[test]
fn a_list_is_cut_and_what_is_no_list_is_empty() {
    let many: Vec<Value> = (0..=MAX_LISTED)
        .map(|n| json!({"id": format!("d{n}")}))
        .collect();
    assert_eq!(listed(&Value::Array(many), device).len(), MAX_LISTED);
    assert_eq!(listed(&json!([{"id": "a"}, 7, {}]), device).len(), 1);
    assert!(listed(&json!({"id": "a"}), device).is_empty());
}

/// Bytes with the characters that matter to the reader made likely.
fn bytes() -> impl Strategy<Value = Vec<u8>> {
    let likely = prop::sample::select(b"\n\r[]{}\":,\\1e".to_vec());
    prop::collection::vec(prop_oneof![likely, any::<u8>()], 0..200)
}

proptest! {
    #[test]
    fn any_bytes_give_the_same_lines_however_they_are_cut(
        text in bytes(),
        cuts in prop::collection::vec(1_usize..20, 1..40),
    ) {
        let mut pieces = Vec::new();
        let mut rest = &text[..];
        for cut in cuts.iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (piece, after) = rest.split_at((*cut).min(rest.len()));
            pieces.push(piece);
            rest = after;
        }
        prop_assert_eq!(lines(&pieces), lines(&[&text]));
    }

    #[test]
    fn any_line_is_read_without_a_panic(line in bytes()) {
        let _ = read(&line);
        // In brackets too, so that more of them parse.
        let _ = read(&[b"[{", &line[..], b"}]"].concat());
    }

    #[test]
    fn what_a_device_gives_is_plain_and_within_its_bounds(id in ".{0,300}", name in ".{0,300}") {
        if let Some(device) = device(&json!({"id": id, "name": name})) {
            prop_assert!(is_id(&device.id));
            prop_assert!(device.name.chars().all(is_plain));
            // Cut, with the mark that says so.
            prop_assert!(device.name.chars().count() <= MAX_NAME + 1);
        }
    }
}
