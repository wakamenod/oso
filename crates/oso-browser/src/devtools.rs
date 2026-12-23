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

/// How many bytes at the end of a message are looked at for the name of a frame's session,
/// which Chromium puts last.
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
const SESSION_TAIL: usize = 128;

/// The most bytes of a session's error message kept.
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
const MOST_ERROR: usize = 256;

/// The id of a session's answer, and its result's JSON or why there is none.
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
type SessionAnswer<'a> = (i32, Result<std::borrow::Cow<'a, [u8]>, String>);

/// The most bytes of a session's message that is not of the shape Chromium writes that are
/// parsed, on CEF's UI thread, to read it.
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
const MOST_PARSED: usize = 64 << 10;

/// The id and the result of an answer from a frame's session (`"sessionId"` among its last
/// [`SESSION_TAIL`] bytes, as Chromium appends it), or `None` for any other message: the
/// result's JSON, or the error's message, cut to [`MOST_ERROR`] bytes.
///
/// It looks at the tail first, so a long answer of the page's own target (a snapshot) is not
/// looked through here. A result is taken as it stands between the message's start and its
/// session's name, not parsed, as this runs on the UI thread and it may be a frame's whole text;
/// who reads it parses it, and refuses what is no JSON. Only a short message of another shape, as
/// an error's, is parsed.
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
pub(crate) fn session_answer(bytes: &[u8]) -> Option<SessionAnswer<'_>> {
    const SESSION: &[u8] = b"\"sessionId\"";
    let from = bytes.len().saturating_sub(SESSION_TAIL);
    let named = (bytes[from..].windows(SESSION.len())).rposition(|at| at == SESSION)? + from;
    let last = ends_with_session(&bytes[named + SESSION.len()..]);
    if let Some((id, result)) = plain_result(&bytes[..named]).filter(|_| last) {
        return Some((id, Ok(result.into())));
    }
    if bytes.len() > MOST_PARSED {
        return None;
    }
    let message: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    message.get("sessionId")?.as_str()?;
    let id = i32::try_from(message.get("id")?.as_i64()?).ok()?;
    if let Some(result) = message.get("result") {
        let result = serde_json::to_vec(result).map_err(|why| why.to_string());
        return Some((id, result.map(Into::into)));
    }
    let error = message.get("error")?;
    let said = (error.get("message").and_then(serde_json::Value::as_str))
        .unwrap_or("the page gave no answer");
    let mut cut = MOST_ERROR.min(said.len());
    while !said.is_char_boundary(cut) {
        cut -= 1;
    }
    Some((id, Err(said[..cut].to_owned())))
}

/// Whether `tail`, what follows `"sessionId"`, is a session's id and the message's end, so that
/// the name is the message's own and not one inside its result.
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
fn ends_with_session(tail: &[u8]) -> bool {
    (tail.strip_prefix(b":\""))
        .and_then(|tail| tail.strip_suffix(b"\"}"))
        .is_some_and(|id| !id.is_empty() && id.iter().all(u8::is_ascii_alphanumeric))
}

/// The id and the result's bytes of `head`, a message up to its session's name, if it is
/// `{"id":N,"result":{…},` as Chromium writes one.
#[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
fn plain_result(head: &[u8]) -> Option<(i32, &[u8])> {
    let rest = head.strip_prefix(b"{\"id\":")?;
    let digits = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let id = std::str::from_utf8(&rest[..digits]).ok()?.parse().ok()?;
    let result = (rest[digits..].strip_prefix(b",\"result\":"))?.strip_suffix(b",")?;
    (result.starts_with(b"{") && result.ends_with(b"}")).then_some((id, result))
}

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
    /// The accessibility tree of the frame `frame`, one of the page's own process, or with none
    /// of the page's main frame (`Accessibility.getFullAXTree`), which an agent reads (B6a).
    AxTree { frame: Option<&'a str> },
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
    /// The browser's frames of other processes, each a target of its own, with its parent
    /// frame's id (`Target.getTargets` of type `iframe`), for a find in a page's frames of other
    /// sites (ADR 0313, "Find in frames"). It lists every page's: the caller keeps only its
    /// page's.
    FrameTargets,
    /// A session in the frame target `target`, flat, so that its messages go through the page's
    /// own (`Target.attachToTarget`); its answer gives the session's id.
    Attach { target: &'a str },
    /// The session `session` ended (`Target.detachFromTarget`).
    Detach { session: &'a str },
    /// `request` asked in the frame session `session`: only a find's and an agent's, its
    /// frame's tree, an isolated world, a frame's owner, its accessibility tree, and oso's
    /// scripts in its isolated world; anything else,
    /// a session's id of no use, or a session in a session writes no message.
    InSession {
        session: &'a str,
        request: &'a Request<'a>,
    },
}

/// The most bytes of a session's id oso sends.
const MOST_SESSION: usize = 128;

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
pub(crate) fn messages(request: &Request<'_>, next: impl FnMut() -> i32) -> Vec<(i32, String)> {
    match *request {
        Request::InSession { session, request } if in_session(session, request) => {
            named(session, plain(request, next))
        }
        Request::InSession { .. } => Vec::new(),
        _ => plain(request, next),
    }
}

/// The messages of a request asked of the page itself, as [`messages`] writes them; none for
/// a request in a session.
fn plain(request: &Request<'_>, mut next: impl FnMut() -> i32) -> Vec<(i32, String)> {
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
        Request::FrameTargets | Request::Attach { .. } | Request::Detach { .. } => {
            target_message(request, &mut next).into_iter().collect()
        }
        Request::InSession { .. } => Vec::new(),
        Request::AxTree { .. } | Request::FrameOwner { .. } => {
            let (method, params) = frame_request(request);
            vec![one(method, params)]
        }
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

/// The method and the parameters of a request that names a frame by its id alone, if any: its
/// tree, or its element.
fn frame_request(request: &Request<'_>) -> (&'static str, String) {
    let (method, frame) = match *request {
        Request::FrameOwner { frame } => ("DOM.getFrameOwner", Some(frame)),
        Request::AxTree { frame } => ("Accessibility.getFullAXTree", frame),
        _ => ("Accessibility.getFullAXTree", None),
    };
    let params = frame.map_or_else(
        || "{}".into(),
        |frame| format!(r#"{{"frameId":{}}}"#, crate::scripts::json_string(frame)),
    );
    (method, params)
}

/// The message of a request about the browser's frame targets, with the id `next` gives.
fn target_message(request: &Request<'_>, next: &mut dyn FnMut() -> i32) -> Option<(i32, String)> {
    let (method, params) = match *request {
        Request::FrameTargets => (
            "Target.getTargets",
            r#"{"filter":[{"type":"iframe"}]}"#.to_owned(),
        ),
        Request::Attach { target } => (
            "Target.attachToTarget",
            format!(
                r#"{{"targetId":{},"flatten":true}}"#,
                crate::scripts::json_string(target)
            ),
        ),
        Request::Detach { session } => (
            "Target.detachFromTarget",
            format!(
                r#"{{"sessionId":{}}}"#,
                crate::scripts::json_string(session)
            ),
        ),
        _ => return None,
    };
    let id = next();
    Some((
        id,
        format!(r#"{{"id":{id},"method":"{method}","params":{params}}}"#),
    ))
}

/// Whether `request` may be asked in the frame session `session`: only the requests a find
/// or an agent makes in a frame of another process, and not for a session's id that is empty or longer
/// than [`MOST_SESSION`] bytes.
fn in_session(session: &str, request: &Request<'_>) -> bool {
    let allowed = matches!(
        request,
        Request::FrameTree
            | Request::CreateWorld { .. }
            | Request::FrameOwner { .. }
            | Request::Evaluate { .. }
            | Request::ResolveNode { .. }
            | Request::CallOn { .. }
            | Request::AxTree { .. }
    );
    allowed && !session.is_empty() && session.len() <= MOST_SESSION
}

/// `messages`, each named with the session `session` last, as Chromium's flat sessions are.
fn named(session: &str, messages: Vec<(i32, String)>) -> Vec<(i32, String)> {
    let named = format!(r#","sessionId":{}}}"#, crate::scripts::json_string(session));
    (messages.into_iter())
        .filter_map(|(id, message)| {
            let open = message.strip_suffix('}')?;
            Some((id, format!("{open}{named}")))
        })
        .collect()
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
    fn a_frame_s_tree_names_the_frame_escaped() {
        assert_eq!(
            messages(
                &Request::AxTree {
                    frame: Some("F\"1")
                },
                || 9
            ),
            [(
                9,
                r#"{"id":9,"method":"Accessibility.getFullAXTree","params":{"frameId":"F\"1"}}"#
                    .to_owned()
            )]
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
            messages(&Request::AxTree { frame: None }, &mut next),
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

    /// A frame session's answer is read; anything else, or a message whose session's name is
    /// not at its end, is left to CEF.
    #[cfg(all(target_os = "macos", target_arch = "aarch64", feature = "browser"))]
    #[test]
    fn only_an_answer_ending_with_a_session_is_read() {
        use super::{SessionAnswer, session_answer};
        fn read(text: &str) -> Option<SessionAnswer<'_>> {
            session_answer(text.as_bytes())
        }
        assert_eq!(
            read(r#"{"id":7,"result":{"a":[1,2]},"sessionId":"S1"}"#),
            Some((7, Ok(br#"{"a":[1,2]}"#[..].into())))
        );
        assert_eq!(
            read(r#"{"id":-3,"error":{"code":-32000,"message":"No frame"},"sessionId":"S"}"#),
            Some((-3, Err("No frame".to_owned())))
        );
        let long = "é".repeat(300);
        let error = format!(r#"{{"id":1,"error":{{"message":"{long}"}},"sessionId":"S"}}"#);
        let cut = read(&error).and_then(|(_, said)| said.err()).unwrap();
        assert!(cut.len() <= 256 && long.starts_with(&cut), "{cut}");
        // The page's own answers and events, and a session's events, are not read.
        assert_eq!(read(r#"{"id":7,"result":{}}"#), None);
        assert_eq!(
            read(r#"{"method":"Page.loadEventFired","params":{},"sessionId":"S"}"#),
            None
        );
        // A session named only early in a long message, as a site's text in a result.
        let early = format!(
            r#"{{"sessionId":"S","id":1,"result":{{"t":"{}"}}}}"#,
            "x".repeat(200)
        );
        assert_eq!(read(&early), None);
        assert_eq!(read(r#"{"id":1,"result":{},"sessionId":7}"#), None);
        assert_eq!(
            read(r#"{"id":99999999999,"result":{},"sessionId":"S"}"#),
            None
        );
        assert_eq!(read(r#"not json "sessionId""#), None);
        // A page's own answer whose result ends naming a session is no session's.
        let inside = r#"{"id":1,"result":{"value":{"a":{},"sessionId":"S"}}}"#;
        assert_eq!(read(inside), None);
        // A long result is given as it stands, not parsed here.
        let result = format!(r#"{{"t":"{}"}}"#, "x".repeat(200 << 10));
        let whole = format!(r#"{{"id":5,"result":{result},"sessionId":"S"}}"#);
        assert_eq!(read(&whole), Some((5, Ok(result.as_bytes().into()))));
        let odd = format!(r#"{{"result":{result},"id":5,"sessionId":"S"}}"#);
        assert_eq!(read(&odd), None);
        assert_eq!(read(""), None);
    }

    /// A frame of another process is reached through a flat session: its targets listed, a
    /// session attached and detached, and only a find's requests sent in it, named with it.
    #[test]
    fn a_session_carries_only_a_find_s_requests_named_with_it() {
        let one = |request: Request<'_>| {
            let mut id = 0;
            messages(&request, || {
                id += 1;
                id
            })
        };
        assert_eq!(
            one(Request::FrameTargets),
            [(
                1,
                r#"{"id":1,"method":"Target.getTargets","params":{"filter":[{"type":"iframe"}]}}"#
                    .to_owned()
            )]
        );
        assert_eq!(
            one(Request::Attach { target: "T\"1" })[0].1,
            r#"{"id":1,"method":"Target.attachToTarget","params":{"targetId":"T\"1","flatten":true}}"#
        );
        assert_eq!(
            one(Request::Detach { session: "S" })[0].1,
            r#"{"id":1,"method":"Target.detachFromTarget","params":{"sessionId":"S"}}"#
        );
        let world = Request::CreateWorld { frame: "F" };
        let sent = one(Request::InSession {
            session: "S\"x",
            request: &world,
        });
        assert_eq!(sent.len(), 1);
        assert!(sent[0].1.contains(r#""method":"Page.createIsolatedWorld""#));
        assert!(sent[0].1.ends_with(r#","sessionId":"S\"x"}"#));
        let tree = Request::AxTree { frame: Some("F") };
        let sent = one(Request::InSession {
            session: "S",
            request: &tree,
        });
        assert!(
            sent[0]
                .1
                .ends_with(r#""params":{"frameId":"F"},"sessionId":"S"}"#)
        );
        // The page's own world, input, snapshots and a session in a session are refused, and so
        // is a session's id of no use.
        let refused = [
            Request::MainDocument,
            Request::Click { x: 1.0, y: 1.0 },
            Request::Wheel {
                x: 1.0,
                y: 1.0,
                delta_y: 1.0,
            },
            Request::Capture(CaptureFormat::Png),
            Request::FrameTargets,
            Request::Attach { target: "T" },
            Request::InSession {
                session: "S",
                request: &world,
            },
        ];
        for request in &refused {
            let sent = one(Request::InSession {
                session: "S",
                request,
            });
            assert!(sent.is_empty(), "{request:?}");
        }
        for session in ["", &"s".repeat(129)] {
            assert!(
                one(Request::InSession {
                    session,
                    request: &world
                })
                .is_empty()
            );
        }
    }
}
