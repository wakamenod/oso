//! The hosts' icons as a restart carries them, and as `browser/icons` keeps them (ADR 0253,
//! "Icons"): each an object `{"host": …, "width": …, "height": …, "rgba": <base64>}`, its pixels
//! RGBA, 8 bits each, sRGB, premultiplied, row by row from the top. The app picks them
//! (`favicons::hosts`); this writes and reads each.
//!
//! Must not depend on: `app`; this only writes and reads values.
//!
//! - A host is lower case: ASCII letters, digits, `.`, `-` and `_`, or an IPv6 literal in
//!   brackets, then a port if one was given. Each side is 1 to [`MOST_SIDE`] pixels.
//! - An entry that is not whole is left out, not refused: an icon is never worth a restart.
//! - A colour past its pixel's alpha, which premultiplied pixels cannot hold, is brought down
//!   to it.

use serde_json::{Map, Value};

#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
use super::super::base64::base64;
use super::super::base64::unbase64;

/// The longest side of an icon carried or kept, in pixels: 4 KiB of pixels.
pub const MOST_SIDE: u32 = 32;
/// The most icons a state carries.
const MOST_ICONS: usize = 256;
/// The longest host, its port with it.
const MOST_HOST: usize = 270;

/// A host's icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconEntry {
    pub host: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The icons `state` carries, the first [`MOST_ICONS`] whole ones: none when an instance
/// before this one left them out.
pub(super) fn parse(state: &Map<String, Value>) -> Vec<IconEntry> {
    (state.get("icons").and_then(Value::as_array))
        .map(|icons| icons.iter().filter_map(icon_of).take(MOST_ICONS).collect())
        .unwrap_or_default()
}

/// Adds `icons`, each as [`icon_value`] wrote it, to the exported `state`.
#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
pub fn add(state: &mut Value, icons: Vec<Value>) {
    if let Some(state) = state.as_object_mut() {
        state.insert("icons".to_owned(), Value::Array(icons));
    }
}

/// `icon` as a restart carries it and `browser/icons` keeps it, as [`icon_of`] reads one.
#[cfg(any(
    test,
    all(feature = "browser", target_os = "macos", target_arch = "aarch64")
))]
pub fn icon_value(icon: &IconEntry) -> Value {
    serde_json::json!({
        "host": icon.host,
        "width": icon.width,
        "height": icon.height,
        "rgba": base64(&icon.rgba),
    })
}

/// The icon `value` holds, if it is whole.
pub fn icon_of(value: &Value) -> Option<IconEntry> {
    let host = value.get("host")?.as_str()?;
    if !a_host(host) {
        return None;
    }
    let side = |name| {
        let side = u32::try_from(value.get(name)?.as_u64()?).ok()?;
        (1..=MOST_SIDE).contains(&side).then_some(side)
    };
    let (width, height) = (side("width")?, side("height")?);
    let mut rgba = unbase64(value.get("rgba")?.as_str()?)?;
    if u64::try_from(rgba.len()).ok()? != u64::from(width) * u64::from(height) * 4 {
        return None;
    }
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = pixel[3];
        for c in &mut pixel[..3] {
            *c = (*c).min(alpha);
        }
    }
    Some(IconEntry {
        host: host.to_owned(),
        width,
        height,
        rgba,
    })
}

/// Whether `host` is one an icon may be kept under.
fn a_host(host: &str) -> bool {
    if host.is_empty() || host.len() > MOST_HOST {
        return false;
    }
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) if !host.ends_with(']') => (name, Some(port)),
        _ => (host, None),
    };
    let port_fits = port.is_none_or(|port| {
        !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
    });
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b);
    let ipv6 = |b: u8| b.is_ascii_hexdigit() && !b.is_ascii_uppercase() || b":.".contains(&b);
    let name_fits = if let Some(inner) = name.strip_prefix('[') {
        inner
            .strip_suffix(']')
            .is_some_and(|inner| !inner.is_empty() && inner.bytes().all(ipv6))
    } else {
        !name.is_empty() && name.bytes().all(plain)
    };
    port_fits && name_fits
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::super::base64::base64;
    use super::{IconEntry, MOST_ICONS, icon_of, parse};

    /// `icon` as the app writes it.
    fn icon_value(icon: &IconEntry) -> serde_json::Value {
        json!({"host": icon.host, "width": icon.width, "height": icon.height, "rgba": base64(&icon.rgba)})
    }

    fn icon(host: &str, side: u32) -> IconEntry {
        IconEntry {
            host: host.to_owned(),
            width: side,
            height: side,
            rgba: (0..side * side).flat_map(|_| [10, 20, 30, 200]).collect(),
        }
    }

    #[test]
    fn an_icon_goes_and_comes_back_whole() {
        for host in [
            "github.com",
            "127.0.0.1:8767",
            "[::1]:80",
            "[fe80::1]",
            "a_b-c.example",
        ] {
            let sent = icon(host, 32);
            assert_eq!(icon_of(&icon_value(&sent)), Some(sent), "{host}");
        }
    }

    #[test]
    fn an_entry_that_is_not_whole_is_left_out() {
        let good = icon_value(&icon("example.com", 2));
        let with = |name: &str, value: serde_json::Value| {
            let mut entry = good.clone();
            entry[name] = value;
            entry
        };
        assert!(icon_of(&good).is_some());
        for bad in [
            with("host", json!("Example.com")),
            with("host", json!("example.com/x")),
            with("host", json!("example.com:")),
            with("host", json!("example.com:123456")),
            with("host", json!("[::1")),
            with("host", json!("")),
            with("host", json!("a".repeat(300))),
            with("width", json!(0)),
            with("width", json!(33)),
            with("width", json!(3)),
            with("height", json!(-1)),
            with("rgba", json!("not base64!")),
            with("rgba", json!("AAAA")),
            json!({"host": "example.com"}),
        ] {
            assert_eq!(icon_of(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_colour_past_its_alpha_is_brought_down_to_it() {
        let mut sent = icon("example.com", 1);
        sent.rgba = vec![255, 10, 200, 100];
        let back = icon_of(&icon_value(&sent)).map(|icon| icon.rgba);
        assert_eq!(back, Some(vec![100, 10, 100, 100]));
    }

    #[test]
    fn a_state_carries_at_most_its_icons_and_none_when_it_says_none() {
        let many: Vec<_> = (0..MOST_ICONS + 3)
            .map(|at| icon_value(&icon(&format!("h{at}.example"), 1)))
            .chain([json!("junk")])
            .collect();
        let state = json!({ "icons": many });
        let read = parse(state.as_object().unwrap_or(&serde_json::Map::new()));
        assert_eq!(read.len(), MOST_ICONS);
        assert_eq!(read[0].host, "h0.example");
        assert!(parse(&serde_json::Map::new()).is_empty());
    }
}
