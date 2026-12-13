//! The control socket's `post-native-keys` and `post-native-click` methods (ADR 0206, B3a, B3b): keys the window layer posts
//! to oso's own event queue, which AppKit then sends as it sends the person's, through the keys
//! oso takes from a web page first and into the page's view. Never to the system, and only a few
//! keys: letters and digits with Control, Shift or Meta, `RET`, `DEL`, `ESC` (ADR 0313), and
//! `<eisu>` and `<kana>`, the input source keys of a Japanese keyboard. The window layer checks the set again.
//!
//! Must not depend on: the app or the window layer; the app carries the op out.

use oso_core::key::{Key, KeyPress, Modifiers, NamedKey};
use serde_json::{Map, Value};

use super::{MAX_WHEEL, UiOp, parse_at};

/// The most keys one request posts.
const MAX_POSTED: usize = 64;

/// What `post-native-keys` and `post-native-click` post.
#[derive(Clone, Debug, PartialEq)]
pub enum Native {
    Keys(Vec<NativeKey>),
    /// A left click there.
    Click(super::WheelAt),
}

/// A key `post-native-keys` posts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeKey {
    /// A character, with Control, Meta (Command on macOS) or Shift.
    Char {
        c: char,
        control: bool,
        meta: bool,
        shift: bool,
    },
    Return,
    Backspace,
    /// Escape, with nothing held.
    Escape,
    /// `英数`.
    Eisu,
    /// `かな`.
    Kana,
}

/// The `keys` parameter: keys in oso's notation, `<eisu>` and `<kana>` among them, apart.
pub(super) fn parse_native_keys(params: &Map<String, Value>) -> Result<Vec<NativeKey>, String> {
    let Some(Value::String(keys)) = params.get("keys") else {
        return Err("post-native-keys needs a string parameter \"keys\"".into());
    };
    let keys: Vec<&str> = keys.split_whitespace().collect();
    if keys.is_empty() || keys.len() > MAX_POSTED {
        return Err(format!("post-native-keys takes 1 to {MAX_POSTED} keys"));
    }
    keys.into_iter().map(native_key).collect()
}

/// `post-native-click`'s `at`: a pixel of the window's drawable area, or a cell.
pub(super) fn parse_native_click(params: &Map<String, Value>) -> Result<UiOp, String> {
    const USAGE: &str =
        "post-native-click takes \"at\" of {\"x\", \"y\"} in pixels or {\"row\", \"column\"}";
    let number = |value: Option<&Value>| {
        value
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=MAX_WHEEL).contains(n))
            .ok_or(USAGE)
    };
    let at = parse_at(params, number, USAGE)?.ok_or(USAGE)?;
    Ok(UiOp::PostNative(Native::Click(at)))
}

fn native_key(name: &str) -> Result<NativeKey, String> {
    match name {
        "<eisu>" => return Ok(NativeKey::Eisu),
        "<kana>" => return Ok(NativeKey::Kana),
        _ => {}
    }
    let refused = || format!("post-native-keys does not post {name:?}");
    let key: KeyPress = name.parse().map_err(|_| refused())?;
    let modifiers = key.modifiers;
    let allowed = Modifiers::CONTROL | Modifiers::META | Modifiers::SHIFT;
    if !modifiers.without(allowed).is_empty() {
        return Err(refused());
    }
    match key.key {
        Key::Named(NamedKey::Return) if modifiers.is_empty() => Ok(NativeKey::Return),
        Key::Named(NamedKey::Backspace) if modifiers.is_empty() => Ok(NativeKey::Backspace),
        Key::Named(NamedKey::Escape) if modifiers.is_empty() => Ok(NativeKey::Escape),
        Key::Char(c) if c.is_ascii_graphic() || c == ' ' => Ok(NativeKey::Char {
            c,
            control: modifiers.contains(Modifiers::CONTROL),
            meta: modifiers.contains(Modifiers::META),
            shift: modifiers.contains(Modifiers::SHIFT),
        }),
        _ => Err(refused()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{NativeKey, parse_native_keys};

    fn parse(keys: &str) -> Result<Vec<NativeKey>, String> {
        let Value::Object(params) = json!({ "keys": keys }) else {
            unreachable!()
        };
        parse_native_keys(&params)
    }

    #[test]
    fn letters_with_control_or_meta_return_and_the_input_source_keys_are_posted() {
        let plain = |c| NativeKey::Char {
            c,
            control: false,
            meta: false,
            shift: false,
        };
        assert_eq!(
            parse("C-x f RET DEL ESC <kana> <eisu>").unwrap(),
            [
                NativeKey::Char {
                    c: 'x',
                    control: true,
                    meta: false,
                    shift: false
                },
                plain('f'),
                NativeKey::Return,
                NativeKey::Backspace,
                NativeKey::Escape,
                NativeKey::Kana,
                NativeKey::Eisu,
            ]
        );
        assert_eq!(
            parse("M-x").unwrap(),
            [NativeKey::Char {
                c: 'x',
                control: false,
                meta: true,
                shift: false
            }]
        );
        for refused in ["s-a", "TAB", "<f5>", "C-ESC", "M-RET", "<up>", "あ"] {
            assert!(parse(refused).is_err(), "{refused}");
        }
        assert!(parse("").is_err());
        assert!(parse(&"a ".repeat(65)).is_err());
        assert!(parse_native_keys(&Map::new()).is_err());
    }
}
