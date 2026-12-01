//! The fixed scripts oso runs in a page's isolated world, and how each is called (ADR 0206,
//! "Browsing", B4b): link hints, which label the clickable elements in view, narrow them as the
//! person types, and say what the one left is. A script is oso's own text, built in; a call
//! gives it only a few strings and flags, each escaped as a JSON string ([`json_string`], which
//! `devtools` uses for what it writes too). The page's scripts
//! cannot reach the world it runs in, only see what it draws.
//!
//! Must not depend on: `devtools`, `runtime` or `handlers`; this only writes an expression.

/// The link hints' script: an object kept in the isolated world, with `show`, `type` and
/// `cancel`.
const HINTS: &str = include_str!("scripts/hints.js");

/// A call of one of oso's scripts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call<'a> {
    /// Label the clickable elements in view, or with `links_only` the links to web addresses,
    /// with labels of `alphabet`'s letters; answers `{"count": n}`. Every answer of the session
    /// carries `nonce`, oso's word for it, as `"nonce"`, so that an answer from another world,
    /// whose script a page wrote, is not taken.
    HintsShow {
        alphabet: &'a str,
        links_only: bool,
        nonce: &'a str,
    },
    /// Keep the labels that start with what was typed; answers `{"more": n}` while several
    /// do, `{"none": true}` when none does, `{"moved": true}` when the one left moved since it
    /// was labelled, else what to do with it: `{"focus": true}`, `{"click": true, "x": …,
    /// "y": …}` or `{"open": "<address>"}`, empty past 2 KiB. The labels stay drawn, hidden,
    /// until [`Call::HintsCancel`].
    HintsType(&'a str),
    /// Take the labels away; answers `{}`.
    HintsCancel,
}

/// `text` as a JSON string, which is also a JavaScript string literal: `"` and `\` escaped,
/// and every control character, and U+2028 and U+2029, as `\uXXXX`.
pub(crate) fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The expression that makes the call: the script, then the call with its arguments.
pub(crate) fn expression(call: &Call<'_>) -> String {
    let script = HINTS.trim_end().trim_end_matches(';');
    match *call {
        Call::HintsShow {
            alphabet,
            links_only,
            nonce,
        } => format!(
            "{script}.show({}, {links_only}, {})",
            json_string(alphabet),
            json_string(nonce)
        ),
        Call::HintsType(typed) => format!("{script}.type({})", json_string(typed)),
        Call::HintsCancel => format!("{script}.cancel()"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Call, HINTS, expression};

    #[test]
    fn a_call_is_the_script_then_the_call_with_its_arguments_escaped() {
        let show = expression(&Call::HintsShow {
            alphabet: "sadf",
            links_only: true,
            nonce: "n1",
        });
        assert!(show.starts_with(HINTS.trim_end().trim_end_matches(';')));
        assert!(show.ends_with(r#".show("sadf", true, "n1")"#), "{show}");
        let typed = expression(&Call::HintsType("a\");alert(1);(\""));
        assert!(typed.ends_with(r#".type("a\");alert(1);(\"")"#), "{typed}");
        assert!(expression(&Call::HintsCancel).ends_with(".cancel()"));
    }
}
