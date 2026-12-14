//! What oso asks of a page over the DevTools protocol, with no port (ADR 0206, "The crates"),
//! and reading the answers: a snapshot of what the page shows, which oso draws under a float
//! that covers the page's view (B3c), and, for link hints (B4b), the page's main frame, an
//! isolated world in it, one of oso's fixed scripts called there (`scripts`), and a click; a
//! turn of the wheel, which scrolls a page for the person's keys; and, for jejeje's submit (ADR
//! 0227), the page's own world's document and the one fill called on it. The message is sent, and its
//! answer taken, by the browser process's observer (`handlers`); this module only writes the
//! one and reads the snapshot's, with no CEF type.
//!
//! Must not depend on: `runtime` or `handlers`.
//!
//! - Only the requests of [`Request`] are written: no other method, and no script but
//!   `scripts`'. Only the submit's fill is called in a page's own world: [`Request::FillOn`]
//!   carries nothing else, and [`Request::CallOn`] cannot carry it. What a caller gives, a frame's id or a script's argument, is escaped as a JSON
//!   string, and a click's place is a finite number in a bound.
//! - An answer comes from Chromium's browser process, but holds the page's pixels or what a
//!   script read of the page: it is read as untrusted bytes, bounded by its caller, and anything
//!   but the expected shape is refused.

/// The most bytes of an answer oso takes: a full pane's snapshot, as base64, is a few MiB.
pub const MAX_ANSWER: usize = 32 << 20;

/// How a snapshot is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureFormat {
    /// JPEG at this quality, from 1 to 100, encoded for speed.
    Jpeg(u8),
    Png,
}

/// What oso may ask of a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Request<'a> {
    /// A snapshot of what the page's view shows (`Page.captureScreenshot`).
    Capture(CaptureFormat),
    /// The page's frames, whose main one's id an isolated world is made in
    /// (`Page.getFrameTree`).
    FrameTree,
    /// An isolated world in the frame `frame`, which the page's scripts cannot reach
    /// (`Page.createIsolatedWorld`); its answer gives the world's context id.
    CreateWorld { frame: &'a str },
    /// The element that holds the child frame `frame` in its parent's document, whose answer
    /// gives its backend node id (`DOM.getFrameOwner`), for a find in a page's frames (ADR
    /// 0313, "Find in frames").
    FrameOwner { frame: &'a str },
    /// One of oso's scripts called in the world `context`, its value given back as JSON
    /// (`Runtime.evaluate`); an agent's settle, whose value is a promise, awaited (ADR 0276).
    Evaluate {
        context: i64,
        call: crate::scripts::Call<'a>,
    },
    /// The page's accessibility tree, every node of its main frame's
    /// (`Accessibility.getFullAXTree`), which an agent reads (B6a).
    AxTree,
    /// The DOM node of backend id `node` as an object of the world `context`
    /// (`DOM.resolveNode`), whose answer gives its object id (B6b).
    ResolveNode { node: i64, context: i64 },
    /// The page's document as an object of its main frame's main world, the page's own, whose
    /// answer gives its object id (`Runtime.evaluate` of `document` in no context of oso's),
    /// for jejeje's submit to fill its form there, where the page's editor is (ADR 0227).
    MainDocument,
    /// One of oso's scripts' acts called on the object `object`, an element of an isolated
    /// world, its value given back as JSON (`Runtime.callFunctionOn`, B6b). Only a call that is
    /// made on an object writes a message.
    CallOn {
        object: &'a str,
        call: crate::scripts::Call<'a>,
    },
    /// jejeje's submit's fill, the one script of oso's that runs in a page's own world, called
    /// on `document`, the object [`Request::MainDocument`] gave (`Runtime.callFunctionOn`, ADR
    /// 0227); nothing else is called there.
    FillOn {
        document: &'a str,
        fill: crate::scripts::JudgeFill<'a>,
    },
    /// A JPEG snapshot, at quality 70, of the page's view from its top left, `width` x `height`
    /// CSS pixels, scaled by `scale` (`Page.captureScreenshot` with a clip, B6b).
    CaptureClip { width: f64, height: f64, scale: f64 },
    /// A left click at `x`, `y` in the page's CSS pixels: the mouse pressed and released there
    /// (`Input.dispatchMouseEvent`), two messages, the last of which is answered.
    Click { x: f64, y: f64 },
    /// A turn of the mouse wheel at `x`, `y` in the page's CSS pixels, by `delta_y` CSS pixels,
    /// down if positive, at most 100,000,000 either way, past the longest page Chromium lays
    /// out (`Input.dispatchMouseEvent`): Chromium scrolls what is under that place as it does
    /// for the person's wheel, an element of the page or the page itself.
    Wheel { x: f64, y: f64, delta_y: f64 },
}

/// The furthest a click goes from the page's top left, in CSS pixels.
const MOST_CLICK: f64 = 100_000.0;

/// The most a wheel's turn scrolls, either way, in CSS pixels: past the longest page Chromium
/// lays out, so that a turn by this much reaches the end.
const MOST_WHEEL: f64 = 100_000_000.0;

/// The messages that ask `request` of a page, each with the id `next` gives: one, or two for
/// a click. None for a click at a place that is no finite number.
#[cfg_attr(
    not(any(
        test,
        all(target_os = "macos", target_arch = "aarch64", feature = "browser")
    )),
    expect(dead_code, reason = "only CEF's runtime sends them")
)]
pub(crate) fn messages(request: &Request<'_>, mut next: impl FnMut() -> i32) -> Vec<(i32, String)> {
    let mut one = |method: &str, params: String| {
        let id = next();
        (
            id,
            format!(r#"{{"id":{id},"method":"{method}","params":{params}}}"#),
        )
    };
    match *request {
        Request::Capture(format) => {
            let id = next();
            vec![(id, capture_request(id, format))]
        }
        Request::FrameTree => vec![one("Page.getFrameTree", "{}".into())],
        Request::AxTree => vec![one("Accessibility.getFullAXTree", "{}".into())],
        Request::FrameOwner { frame } => vec![one(
            "DOM.getFrameOwner",
            format!(r#"{{"frameId":{}}}"#, crate::scripts::json_string(frame)),
        )],
        Request::CreateWorld { frame } => vec![one(
            "Page.createIsolatedWorld",
            format!(
                r#"{{"frameId":{},"worldName":"oso","grantUniveralAccess":false}}"#,
                crate::scripts::json_string(frame)
            ),
        )],
        Request::Evaluate { context, call } => vec![one(
            "Runtime.evaluate",
            format!(
                r#"{{"expression":{},"contextId":{context},"returnByValue":true,"awaitPromise":{},"silent":true}}"#,
                crate::scripts::json_string(&crate::scripts::expression(&call)),
                crate::scripts::awaited(&call)
            ),
        )],
        Request::MainDocument => vec![one(
            "Runtime.evaluate",
            r#"{"expression":"document","returnByValue":false,"awaitPromise":false,"silent":true}"#
                .into(),
        )],
        Request::ResolveNode { node, context } => vec![one(
            "DOM.resolveNode",
            format!(r#"{{"backendNodeId":{node},"executionContextId":{context}}}"#),
        )],
        Request::CallOn { object, call } => crate::scripts::on_element(&call)
            .map(|(function, arguments)| {
                one(
                    "Runtime.callFunctionOn",
                    call_on_params(object, &function, &arguments),
                )
            })
            .into_iter()
            .collect(),
        Request::FillOn { document, fill } => {
            let (function, arguments) = crate::scripts::fill_on_document(&fill);
            vec![one(
                "Runtime.callFunctionOn",
                call_on_params(document, &function, &arguments),
            )]
        }
        Request::CaptureClip {
            width,
            height,
            scale,
        } => clip_params(width, height, scale)
            .map(|params| one("Page.captureScreenshot", params))
            .into_iter()
            .collect(),
        Request::Click { x, y } => click_params(x, y)
            .into_iter()
            .flatten()
            .map(|params| one("Input.dispatchMouseEvent", params))
            .collect(),
        Request::Wheel { x, y, delta_y } => wheel_params(x, y, delta_y)
            .map(|params| one("Input.dispatchMouseEvent", params))
            .into_iter()
            .collect(),
    }
}

/// The parameters of a left click's press and release at `x`, `y`; none unless both are finite.
fn click_params(x: f64, y: f64) -> Option<[String; 2]> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let (x, y) = (x.clamp(0.0, MOST_CLICK), y.clamp(0.0, MOST_CLICK));
    Some(
        [
            r#""type":"mousePressed","button":"left","buttons":1,"clickCount":1"#,
            r#""type":"mouseReleased","button":"left","buttons":0,"clickCount":1"#,
        ]
        .map(|kind| format!(r#"{{{kind},"x":{x:.2},"y":{y:.2}}}"#)),
    )
}

/// The parameters of a turn of the wheel at `x`, `y` by `delta_y`; none unless each is finite.
fn wheel_params(x: f64, y: f64, delta_y: f64) -> Option<String> {
    if !x.is_finite() || !y.is_finite() || !delta_y.is_finite() {
        return None;
    }
    let (x, y) = (x.clamp(0.0, MOST_CLICK), y.clamp(0.0, MOST_CLICK));
    let delta_y = delta_y.clamp(-MOST_WHEEL, MOST_WHEEL);
    Some(format!(
        r#"{{"type":"mouseWheel","x":{x:.2},"y":{y:.2},"deltaX":0,"deltaY":{delta_y:.2}}}"#
    ))
}

/// The parameters of a call of `function` on the object `object` with `arguments`, JSON
/// already, with no user activation.
fn call_on_params(object: &str, function: &str, arguments: &str) -> String {
    format!(
        r#"{{"functionDeclaration":{},"objectId":{},"arguments":{arguments},"returnByValue":true,"awaitPromise":false,"userGesture":false,"silent":true}}"#,
        crate::scripts::json_string(function),
        crate::scripts::json_string(object)
    )
}

/// The parameters of a JPEG snapshot of `width` x `height` CSS pixels from the view's top left,
/// scaled by `scale`; none unless each is a finite number.
fn clip_params(width: f64, height: f64, scale: f64) -> Option<String> {
    let finite = |n: f64, most: f64| n.is_finite().then(|| n.clamp(0.0, most));
    let (width, height, scale) = (
        finite(width, MOST_CLICK)?,
        finite(height, MOST_CLICK)?,
        finite(scale, 1.0)?,
    );
    Some(format!(
        r#"{{"format":"jpeg","quality":70,"optimizeForSpeed":true,"fromSurface":true,"captureBeyondViewport":false,"clip":{{"x":0,"y":0,"width":{width:.2},"height":{height:.2},"scale":{scale:.4}}}}}"#
    ))
}

/// The message that asks for a snapshot of what the page's view shows, with `id`.
fn capture_request(id: i32, format: CaptureFormat) -> String {
    let format = match format {
        CaptureFormat::Jpeg(quality) => {
            let quality = quality.clamp(1, 100);
            format!(r#""format":"jpeg","quality":{quality},"optimizeForSpeed":true"#)
        }
        CaptureFormat::Png => r#""format":"png","optimizeForSpeed":true"#.to_owned(),
    };
    format!(
        r#"{{"id":{id},"method":"Page.captureScreenshot","params":{{{format},"fromSurface":true,"captureBeyondViewport":false}}}}"#
    )
}

/// The picture a `Page.captureScreenshot` answer holds, as its encoded bytes: the answer is
/// `{"data":"<base64>"}`, with nothing else but white space. `None` for any other shape.
pub fn screenshot_image(answer: &[u8]) -> Option<Vec<u8>> {
    if answer.len() > MAX_ANSWER {
        return None;
    }
    let text = std::str::from_utf8(answer).ok()?.trim();
    let inner = text.strip_prefix('{')?.strip_suffix('}')?.trim();
    let value = inner.strip_prefix(r#""data""#)?.trim_start();
    let value = value.strip_prefix(':')?.trim_start();
    let encoded = value.strip_prefix('"')?.strip_suffix('"')?;
    // JSON may escape `/` as `\/`; any other escape is no base64.
    let mut clean = Vec::with_capacity(encoded.len());
    let mut bytes = encoded.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' if bytes.next() == Some(b'/') => clean.push(b'/'),
            b'\\' | b'"' => return None,
            _ => clean.push(byte),
        }
    }
    base64(&clean)
}

/// Standard base64, padded, as `Page.captureScreenshot` writes it. `None` for anything else.
fn base64(text: &[u8]) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u32> {
        Some(u32::from(match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    }
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let quads = text.chunks_exact(4);
    let last = quads.len().saturating_sub(1);
    for (at, quad) in quads.enumerate() {
        let padding = quad.iter().rev().take_while(|&&byte| byte == b'=').count();
        if padding > 2 || (padding > 0 && at != last) {
            return None;
        }
        let mut bits = 0u32;
        for &byte in &quad[..4 - padding] {
            bits = bits << 6 | value(byte)?;
        }
        bits <<= 6 * padding;
        let [_, a, b, c] = bits.to_be_bytes();
        out.extend_from_slice(&[a, b, c][..3 - padding]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::{CaptureFormat, Request, base64, capture_request, messages, screenshot_image};
    use crate::scripts::{Call, json_string};

    /// `bytes` in standard padded base64.
    fn encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let mut three = [0u8; 3];
            three[..chunk.len()].copy_from_slice(chunk);
            let bits = u32::from_be_bytes([0, three[0], three[1], three[2]]);
            for at in 0..4 {
                if at <= chunk.len() {
                    out.push(char::from(ALPHABET[(bits >> (18 - 6 * at) & 63) as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    #[test]
    fn a_snapshot_s_answer_gives_its_bytes_and_any_other_shape_none() {
        assert_eq!(
            screenshot_image(br#"{"data":"/9j/4A=="}"#),
            Some(vec![0xff, 0xd8, 0xff, 0xe0])
        );
        assert_eq!(
            screenshot_image(b" { \"data\" : \"\\/9j\\/4A==\" } "),
            Some(vec![0xff, 0xd8, 0xff, 0xe0])
        );
        for refused in [
            &br#"{"data":"/9j/4A="}"#[..],
            br#"{"data":"/9j/4A==","x":1}"#,
            br#"{"other":"/9j/4A=="}"#,
            b"{\"data\":\"/9j\\u002f4A==\"}",
            br#"{"data":"/9=j/4A=="}"#,
            br#"{"data":/9j/4A==}"#,
            b"\xff",
            b"",
        ] {
            assert_eq!(screenshot_image(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn the_request_names_the_method_the_id_and_the_format() {
        assert_eq!(
            capture_request(7, CaptureFormat::Jpeg(200)),
            r#"{"id":7,"method":"Page.captureScreenshot","params":{"format":"jpeg","quality":100,"optimizeForSpeed":true,"fromSurface":true,"captureBeyondViewport":false}}"#
        );
        assert!(capture_request(8, CaptureFormat::Png).contains(r#""format":"png""#));
    }

    #[test]
    fn an_agent_s_acts_are_written_with_what_is_given_escaped() {
        let resolve = messages(
            &Request::ResolveNode {
                node: 41,
                context: 7,
            },
            &mut || 50,
        );
        assert_eq!(
            resolve[0].1,
            r#"{"id":50,"method":"DOM.resolveNode","params":{"backendNodeId":41,"executionContextId":7}}"#
        );
        let call = crate::scripts::Call::AgentFill {
            text: "a\"}],\"x\":1",
            guarded: true,
            nonce: "n",
        };
        let on = messages(
            &Request::CallOn {
                object: "obj\"1",
                call,
            },
            &mut || 51,
        );
        assert!(on[0].1.contains(r#""objectId":"obj\"1""#), "{}", on[0].1);
        assert!(on[0].1.contains(r#""userGesture":false"#));
        let world_call = crate::scripts::Call::AgentViewport { nonce: "n" };
        assert!(
            messages(
                &Request::CallOn {
                    object: "o",
                    call: world_call
                },
                &mut || 52
            )
            .is_empty()
        );
        let shot = messages(
            &Request::CaptureClip {
                width: 800.0,
                height: 600.0,
                scale: 0.5,
            },
            &mut || 53,
        );
        assert!(
            shot[0]
                .1
                .contains(r#""clip":{"x":0,"y":0,"width":800.00,"height":600.00,"scale":0.5000}"#),
            "{}",
            shot[0].1
        );
        let nan = Request::CaptureClip {
            width: f64::NAN,
            height: 1.0,
            scale: 1.0,
        };
        assert!(messages(&nan, &mut || 54).is_empty());
    }

    #[test]
    fn a_submit_finds_the_main_world_s_document_and_fills_it_with_no_activation() {
        let document = messages(&Request::MainDocument, &mut || 60);
        assert_eq!(
            document[0].1,
            r#"{"id":60,"method":"Runtime.evaluate","params":{"expression":"document","returnByValue":false,"awaitPromise":false,"silent":true}}"#
        );
        // No context: the page's own world, not one of oso's.
        assert!(!document[0].1.contains("contextId"));
        let fill = crate::scripts::JudgeFill {
            origin: "https://atcoder.jp",
            path: "/contests/abc300/submit",
            task: "abc300_a",
            language: "5001",
            code: "int main() {}\n",
            nonce: "n",
        };
        let fill = messages(
            &Request::FillOn {
                document: "doc",
                fill,
            },
            &mut || 61,
        );
        assert_eq!(fill.len(), 1);
        assert!(fill[0].1.contains(r#""method":"Runtime.callFunctionOn""#));
        assert!(fill[0].1.contains(r#""objectId":"doc""#));
        assert!(fill[0].1.contains(r#""userGesture":false"#));
        assert!(
            fill[0].1.contains(r#"{"value":"int main() {}\n"}"#),
            "{}",
            fill[0].1
        );
    }

    #[test]
    fn only_an_agent_s_settle_is_awaited() {
        let call = Call::AgentSettle {
            quiet: 150,
            first: 500,
            most: 2000,
            nonce: "n",
        };
        let settle = messages(&Request::Evaluate { context: 9, call }, &mut || 1);
        assert!(
            settle[0].1.contains(r#""awaitPromise":true"#),
            "{}",
            settle[0].1
        );
        let call = Call::AgentViewport { nonce: "n" };
        let viewport = messages(&Request::Evaluate { context: 9, call }, &mut || 2);
        assert!(
            viewport[0].1.contains(r#""awaitPromise":false"#),
            "{}",
            viewport[0].1
        );
    }

    #[test]
    fn a_frame_s_owner_is_asked_by_its_id_escaped() {
        let owner = messages(&Request::FrameOwner { frame: "F\"}" }, &mut || 99);
        assert_eq!(owner.len(), 1);
        assert!(
            owner[0]
                .1
                .ends_with(r#""method":"DOM.getFrameOwner","params":{"frameId":"F\"}"}}"#),
            "{}",
            owner[0].1
        );
    }

    #[test]
    fn only_the_fixed_requests_are_written_and_what_is_given_is_escaped() {
        let mut ids = 0;
        let mut next = || {
            ids += 1;
            ids
        };
        assert_eq!(
            messages(&Request::FrameTree, &mut next),
            [(
                1,
                r#"{"id":1,"method":"Page.getFrameTree","params":{}}"#.to_owned()
            )]
        );
        assert_eq!(
            messages(&Request::AxTree, &mut next),
            [(
                2,
                r#"{"id":2,"method":"Accessibility.getFullAXTree","params":{}}"#.to_owned()
            )]
        );
        let world = messages(
            &Request::CreateWorld {
                frame: "A\"},\"x\":\u{2028}",
            },
            &mut next,
        );
        assert_eq!(world.len(), 1);
        assert!(
            world[0]
                .1
                .contains(r#""frameId":"A\"},\"x\":\u2028","worldName":"oso""#),
            "{}",
            world[0].1
        );
        let call = Call::HintsType("a\"b");
        let evaluate = messages(&Request::Evaluate { context: 9, call }, &mut next);
        assert!(
            evaluate[0]
                .1
                .contains(r#""contextId":9,"returnByValue":true,"awaitPromise":false"#)
        );
        let clicks = messages(&Request::Click { x: -5.0, y: 12.345 }, &mut next);
        assert_eq!(clicks.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [5, 6]);
        assert!(clicks[0].1.contains(r#""type":"mousePressed""#));
        assert!(
            clicks[0].1.contains(r#""x":0.00,"y":12.35"#),
            "{}",
            clicks[0].1
        );
        assert!(
            messages(
                &Request::Click {
                    x: f64::NAN,
                    y: 1.0
                },
                &mut next
            )
            .is_empty()
        );
        let wheel = messages(
            &Request::Wheel {
                x: 400.0,
                y: 300.5,
                delta_y: -1e12,
            },
            &mut next,
        );
        assert_eq!(wheel.len(), 1);
        assert!(
            wheel[0].1.contains(
                r#""method":"Input.dispatchMouseEvent","params":{"type":"mouseWheel","x":400.00,"y":300.50,"deltaX":0,"deltaY":-100000000.00}"#
            ),
            "{}",
            wheel[0].1
        );
        for (x, delta_y) in [(f64::NAN, 1.0), (1.0, f64::INFINITY)] {
            let wheel = Request::Wheel { x, y: 1.0, delta_y };
            assert!(messages(&wheel, &mut next).is_empty());
        }
        assert_eq!(json_string("\u{7}é"), r#""\u0007é""#);
    }

    #[test]
    fn base64_reads_what_it_is_written_as_and_any_answer_reads_without_a_panic() {
        // A fixed sequence of bytes, as no property-testing crate is this crate's.
        let mut state = 0x9e37_79b9_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        };
        for length in 0..200 {
            let bytes: Vec<u8> = (0..length).map(|_| next()).collect();
            assert_eq!(base64(encode(&bytes).as_bytes()), Some(bytes.clone()));
            let _ = screenshot_image(&bytes);
        }
    }
}
