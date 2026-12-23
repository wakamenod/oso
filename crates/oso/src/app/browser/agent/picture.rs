//! The picture an agent takes of a page (ADR 0206, B6b): the clip it is taken at, and its answer
//! read on `oso-agent-shot`.
//!
//! Must not depend on: the app's state or CEF.

use std::sync::mpsc::Sender;

use serde_json::{Value, json};

use super::fence;
use crate::channel::Reply;

/// The most base64 bytes of a picture given back, within the channel's line of 1 MiB.
const MOST_IMAGE: usize = 900 << 10;
/// The widest picture, in its own pixels (the author's Q2 (a)).
const WIDEST: f64 = 1280.0;

/// The clip of a picture of the view `said` describes: its width and height in CSS pixels, and
/// the scale that makes it at most [`WIDEST`] of its own pixels wide.
pub(super) fn clip_of(said: &Value) -> Option<(f64, f64, f64)> {
    let number = |name: &str| {
        said.get(name)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n > 0.0 && *n <= 100_000.0)
    };
    let (width, height, ratio) = (number("width")?, number("height")?, number("ratio")?);
    let scale = (WIDEST / (width * ratio)).min(1.0);
    Some((width, height, scale))
}

/// Reads a picture's answer, `bytes`, on a thread of its own, and replies to the agent with it
/// in `fields`, or why not.
pub(super) fn shot_off_thread(reply: Sender<Reply>, fields: Reply, bytes: Vec<u8>) {
    let spawned = std::thread::Builder::new()
        .name("oso-agent-shot".into())
        .spawn(move || {
            let image = image_of(&bytes);
            let _ = reply.send(fields.and_then(|mut fields| {
                fields["image"] = json!(image?);
                fields["untrusted"] = json!(fence::UNTRUSTED);
                Ok(fields)
            }));
        });
    if let Err(error) = spawned {
        log::warn!("no thread to read an agent's picture: {error}");
    }
}

/// The base64 JPEG a `Page.captureScreenshot` answer holds, if it is that and small enough.
fn image_of(bytes: &[u8]) -> Result<String, String> {
    let unread = || "the page could not be pictured".to_owned();
    let answer: Value = serde_json::from_slice(bytes).map_err(|_| unread())?;
    let data = answer
        .get("data")
        .and_then(Value::as_str)
        .ok_or_else(unread)?;
    let base64 = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=';
    if data.is_empty() || !data.bytes().all(base64) {
        return Err(unread());
    }
    if data.len() > MOST_IMAGE {
        return Err("the picture is too large to give".to_owned());
    }
    Ok(data.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{MOST_IMAGE, clip_of, image_of};

    #[test]
    fn a_picture_is_at_most_1280_pixels_wide() {
        let clip = clip_of(&json!({"width": 1600, "height": 900, "ratio": 2})).unwrap();
        assert_eq!(clip, (1600.0, 900.0, 0.4));
        let small = clip_of(&json!({"width": 800, "height": 600, "ratio": 1})).unwrap();
        assert_eq!(small.2, 1.0);
        for crafted in [
            json!({"width": 0, "height": 600, "ratio": 1}),
            json!({"width": 800, "height": -1, "ratio": 1}),
            json!({"width": 1e9, "height": 600, "ratio": 1}),
            json!({"width": "800", "height": 600, "ratio": 1}),
        ] {
            assert_eq!(clip_of(&crafted), None, "{crafted}");
        }
    }

    #[test]
    fn only_a_small_base64_picture_is_given() {
        assert_eq!(
            image_of(br#"{"data":"/9j/AA=="}"#).as_deref(),
            Ok("/9j/AA==")
        );
        assert!(image_of(br#"{"data":"<script>"}"#).is_err());
        assert!(image_of(br#"{"data":""}"#).is_err());
        assert!(image_of(br#"{"other":"AAAA"}"#).is_err());
        let large = format!(r#"{{"data":"{}"}}"#, "A".repeat(MOST_IMAGE + 4));
        assert!(image_of(large.as_bytes()).is_err());
    }
}
