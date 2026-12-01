//! The fixed scripts oso runs in a page's isolated world, and how each is called (ADR 0206,
//! "Browsing", B4b): link hints, which label the clickable elements in view, narrow them as the
//! person types, and say what the one left is; and the page as text (B4c), which reads what it
//! shows with its links marked; and an agent's acts (B6b), each synthetic, with no user
//! activation: a click, a field filled, a form sent and a scroll. A script is oso's own text, built in; a call gives it only a
//! few strings and flags, each escaped as a JSON string ([`json_string`], which `devtools` uses
//! for what it writes too). The page's scripts cannot reach the world it runs in, only see what
//! it draws.
//!
//! Must not depend on: `devtools`, `runtime` or `handlers`; this only writes an expression.

/// The link hints' script: an object kept in the isolated world, with `show`, `type` and
/// `cancel`.
const HINTS: &str = include_str!("scripts/hints.js");
/// The page-as-text script (B4c): an object kept in the isolated world, with `read`.
const TEXT: &str = include_str!("scripts/text.js");
/// The agent's acts (B6b): an object kept in the isolated world, with `click`, `fill`,
/// `submit`, `scroll`, `scrollPage` and `viewport`.
const AGENT: &str = include_str!("scripts/agent.js");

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
    /// Read the page's text as it shows, links marked (B4c); answers `{"nonce": …, "address":
    /// <the document's>, "parts": [text or link number, …], "links": [address, …], "cut": bool}`, at most 4 Mi characters
    /// of text, 10,000 links and an address of 2 KiB, a longer one empty.
    PageText { nonce: &'a str },
    /// Click the element the call is made on (B6b), with no user activation, once it is in view
    /// and nothing covers its middle; answers `{"nonce": …, "clicked": true}`, or `"gone"`,
    /// `"hidden"` or `"covered"` and nothing done.
    AgentClick { nonce: &'a str },
    /// Put `text`, at most 4,096 characters, in the field the call is made on, an `input`, a
    /// `textarea`, a `select` (an option's value or label) or an editable element, and tell
    /// its `input` and `change`; answers `{"nonce": …, "filled": true}`, or `"gone"`,
    /// `"notField"` or `"noOption"`. `guarded`, on a page the person lent (B6c), refuses a
    /// password field and one whose `autocomplete` names a payment card's part, `cc-…`, and
    /// answers `"guarded"`.
    AgentFill {
        text: &'a str,
        guarded: bool,
        nonce: &'a str,
    },
    /// Send the form of the element the call is made on, or tell it Enter if it has none;
    /// answers `{"nonce": …, "submitted": true}` or `"entered"`, or `"gone"`.
    AgentSubmit { nonce: &'a str },
    /// Bring the element the call is made on into view; answers `{"nonce": …}`, with
    /// `"gone"` or `"hidden"` true if it could not.
    AgentScroll { nonce: &'a str },
    /// Scroll the page by most of a screen, `down` or up; answers `{"nonce": …, "y": …,
    /// "height": …}`.
    AgentScrollPage { down: bool, nonce: &'a str },
    /// The page's view in CSS pixels and its device pixel ratio; answers `{"nonce": …,
    /// "width": …, "height": …, "ratio": …}`.
    AgentViewport { nonce: &'a str },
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
    let (script, called) = match *call {
        Call::HintsShow {
            alphabet,
            links_only,
            nonce,
        } => (
            HINTS,
            format!(
                "show({}, {links_only}, {})",
                json_string(alphabet),
                json_string(nonce)
            ),
        ),
        Call::HintsType(typed) => (HINTS, format!("type({})", json_string(typed))),
        Call::HintsCancel => (HINTS, "cancel()".to_owned()),
        Call::PageText { nonce } => (TEXT, format!("read({})", json_string(nonce))),
        Call::AgentScrollPage { down, nonce } => {
            (AGENT, format!("scrollPage({down}, {})", json_string(nonce)))
        }
        Call::AgentViewport { nonce } => (AGENT, format!("viewport({})", json_string(nonce))),
        Call::AgentClick { .. }
        | Call::AgentFill { .. }
        | Call::AgentSubmit { .. }
        | Call::AgentScroll { .. } => (AGENT, "constructor".to_owned()),
    };
    format!("{}.{called}", script.trim_end().trim_end_matches(';'))
}

/// For a call made on an element (`Runtime.callFunctionOn`), its function, which runs the
/// script and calls the act on `this`, and its arguments, as JSON; `None` for a call made in
/// the world (`Runtime.evaluate`). What a caller gives goes only in the arguments, never in the
/// function.
pub(crate) fn on_element(call: &Call<'_>) -> Option<(String, String)> {
    let (act, arguments) = match *call {
        Call::AgentClick { nonce } => ("click", vec![json_string(nonce)]),
        Call::AgentFill {
            text,
            guarded,
            nonce,
        } => (
            "fill",
            vec![json_string(text), guarded.to_string(), json_string(nonce)],
        ),
        Call::AgentSubmit { nonce } => ("submit", vec![json_string(nonce)]),
        Call::AgentScroll { nonce } => ("scroll", vec![json_string(nonce)]),
        _ => return None,
    };
    let function = format!(
        "function(...given) {{ return ({}).{act}(this, ...given); }}",
        AGENT.trim_end().trim_end_matches(';')
    );
    let arguments = arguments
        .iter()
        .map(|value| format!(r#"{{"value":{value}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    Some((function, format!("[{arguments}]")))
}

#[cfg(test)]
mod tests {
    use super::{Call, HINTS, expression, on_element};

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
        let text = expression(&Call::PageText { nonce: "n\"2" });
        assert!(text.contains("osoText"), "{text}");
        assert!(text.ends_with(r#".read("n\"2")"#), "{text}");
        let page = expression(&Call::AgentScrollPage {
            down: true,
            nonce: "n3",
        });
        assert!(page.contains("osoAgent") && page.ends_with(r#".scrollPage(true, "n3")"#));
    }

    #[test]
    fn an_agent_s_text_goes_only_in_the_arguments() {
        let text = "\"); fetch('//x'); (\"\u{2028}";
        let fill = Call::AgentFill {
            text,
            guarded: true,
            nonce: "n",
        };
        let (function, arguments) = on_element(&fill).unwrap();
        assert!(function.contains("osoAgent") && function.ends_with(".fill(this, ...given); }"));
        assert!(!function.contains("fetch"), "{function}");
        assert_eq!(
            arguments,
            r#"[{"value":"\"); fetch('//x'); (\"\u2028"},{"value":true},{"value":"n"}]"#
        );
        // An arguments array is JSON, whatever was typed.
        #[cfg(feature = "browser")]
        {
            let parsed: serde_json::Value = serde_json::from_str(&arguments).unwrap();
            assert_eq!(parsed[0]["value"], text);
        }
        assert!(on_element(&Call::AgentViewport { nonce: "n" }).is_none());
        for call in [
            Call::AgentClick { nonce: "n" },
            Call::AgentSubmit { nonce: "n" },
            Call::AgentScroll { nonce: "n" },
        ] {
            assert!(on_element(&call).is_some(), "{call:?}");
        }
    }
}
