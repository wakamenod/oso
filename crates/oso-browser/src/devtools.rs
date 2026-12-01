//! What oso asks of a page over the DevTools protocol, with no port (ADR 0206, "The crates"),
//! and reading the answers: for now, a snapshot of what the page shows, which oso draws under a
//! float that covers the page's view (B3c). The message is sent, and its answer taken, by the
//! browser process's observer (`handlers`); this module only writes the one and reads the
//! other, with no CEF type.
//!
//! Must not depend on: `runtime` or `handlers`.
//!
//! - An answer comes from Chromium's browser process, but holds the page's pixels: it is read
//!   as untrusted bytes, bounded by its caller, and anything but the expected shape is refused.

/// The most bytes of an answer oso takes: a full pane's snapshot, as base64, is a few MiB.
pub const MAX_ANSWER: usize = 32 << 20;

/// How a snapshot is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureFormat {
    /// JPEG at this quality, from 1 to 100, encoded for speed.
    Jpeg(u8),
    Png,
}

/// The message that asks for a snapshot of what the page's view shows, with `id`.
#[cfg_attr(
    not(any(
        test,
        all(target_os = "macos", target_arch = "aarch64", feature = "browser")
    )),
    expect(dead_code, reason = "only CEF's runtime sends it")
)]
pub(crate) fn capture_request(id: i32, format: CaptureFormat) -> String {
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
    use super::{CaptureFormat, base64, capture_request, screenshot_image};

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
