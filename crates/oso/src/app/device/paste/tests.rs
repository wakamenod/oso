//! Tests of what oso says after a paste. The way of a paste is in the flows.
//!
//! Must not depend on: the app, a window or a helper.

use oso_core::editor::Editor;

use super::super::which::{AvdId, Udid};
use super::*;

fn phone() -> DeviceId {
    DeviceId::Simulator(Udid::parse("0A1B2C3D-0000-4000-8000-00000000000A").unwrap())
}

fn pixel() -> DeviceId {
    DeviceId::Emulator(AvdId::parse("Pixel_9").unwrap())
}

fn said(id: DeviceId, name: &str, secret: bool, long: bool) -> String {
    let editor = Editor::default();
    let window = editor.tiled().0;
    let pasting = Pasting {
        goes: Goes {
            id,
            run: 1,
            window: window.id(),
            buffer: window.buffer(),
        },
        secret,
        long,
        step: Step::Pressed(1),
    };
    pasting.said(name)
}

#[test]
fn it_says_what_oso_knows_of_each_kind_of_device() {
    let asks = "If it asks, allow the paste there";
    for long in [false, true] {
        assert_eq!(
            said(phone(), "iPhone 17", false, long),
            format!("Sent to iPhone 17. {asks}")
        );
        assert_eq!(
            said(phone(), "iPhone 17", true, long),
            format!("Sent to iPhone 17. The secret stays on its pasteboard. {asks}")
        );
    }
    let less = "A field may take less of so long a text";
    for (secret, long, words) in [
        (false, false, "Sent to Pixel 9".to_owned()),
        (
            true,
            false,
            "Sent to Pixel 9. The secret stays on its clipboard".into(),
        ),
        (false, true, format!("Sent to Pixel 9. {less}")),
        (
            true,
            true,
            format!("Sent to Pixel 9. The secret stays on its clipboard. {less}"),
        ),
    ] {
        assert_eq!(said(pixel(), "Pixel 9", secret, long), words);
    }
}

#[test]
fn an_android_device_gets_no_text_that_it_may_not_take() {
    let (most, more) = ("a".repeat(100_000), "a".repeat(100_001));
    assert!(!too_long(&pixel(), &most));
    assert!(too_long(&pixel(), &more));
    // Bytes, not characters.
    assert!(!too_long(&pixel(), &"あ".repeat(33_333)));
    assert!(too_long(&pixel(), &"あ".repeat(33_334)));
    assert!(!too_long(&phone(), &more));
}
