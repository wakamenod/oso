//! The fixed scripts oso runs in a page's isolated world, and how each is called (ADR 0206,
//! "Browsing", B4b): link hints, which label the clickable elements in view, narrow them as the
//! person types, and say what the one left is; and the page as text (B4c), which reads what it
//! shows with its links marked; a find in a page ("Find in a page"), which marks the matches of
//! strings, steps between them and ends; and an agent's acts (B6b), each synthetic, with no user
//! activation: a click, a field filled, a form sent and a scroll; and jejeje's submit (ADR
//! 0227), which reads the languages of an AtCoder task's submit form and fills it, but never
//! sends it. A script is oso's own text, built in; a call gives it only a few strings and
//! flags, each escaped as a JSON string ([`json_string`], which `devtools` uses for what it
//! writes too). The page's scripts cannot reach the world it runs in, only see what it draws;
//! but for the submit's fill ([`JudgeFill`], not a [`Call`]), which runs in the page's main
//! world, as the page's editor is only there, and is given what it puts in the form only as
//! arguments.
//!
//! Must not depend on: `devtools`, `runtime` or `handlers`; this only writes an expression.

/// The link hints' script: an object kept in the isolated world, with `show`, `type` and
/// `cancel`.
const HINTS: &str = include_str!("scripts/hints.js");
/// The page-as-text script (B4c): an object kept in the isolated world, with `read`.
const TEXT: &str = include_str!("scripts/text.js");
/// The agent's acts (B6b): an object kept in the isolated world, with `click`, `fill`,
/// `submit`, `scroll`, `scrollPage`, `fragment` and `viewport`.
const AGENT: &str = include_str!("scripts/agent.js");
/// A find in the page ("Find in a page"): an object kept in the isolated world, with `set`,
/// `step`, `at`, `tag`, `show` and `end`. Each script's members are named in
/// `scripts/members.txt`, which the tests below and `just page-scripts` check.
const FIND: &str = include_str!("scripts/find.js");

/// jejeje's submit (ADR 0227): an object made anew at each call, with `languages`, called in an
/// isolated world, and `fill`, called in the page's main world on its document.
const JUDGE: &str = include_str!("scripts/judge.js");

/// Leaving a field (ADR 0313): an object made anew at each call, with `leave`.
const LEAVE: &str = include_str!("scripts/leave.js");

/// The strings a find looks for, any of them, each as it is: what the person typed or what
/// migemo makes of it. `Debug` prints how many, never what they are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FindStrings<'a>(pub &'a [Box<str>]);

impl std::fmt::Debug for FindStrings<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FindStrings({})", self.0.len())
    }
}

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
    /// Fill several fields at once (ADR 0276, step 3): `texts[0]` in the field the call is made
    /// on, then the rest in `others`, objects of the same world, in order; only if every one
    /// can take its text, as [`Call::AgentFill`] checks it, `guarded` as there. Then, if
    /// `click`, click the last of `others`, checked first as [`Call::AgentClick`] checks it;
    /// or, if `enter`, send the last field's form as [`Call::AgentSubmit`]. At most 20 fields.
    /// Answers `{"nonce": …, "filled": n, "origin": …}`, with `"clicked"`, `"submitted"` or
    /// `"entered"` true, or `{"nonce": …, "failed": [[index, why], …]}` and nothing filled,
    /// `why` a refusal's name, the element to click at the index past the fields. The next
    /// [`Call::AgentSettle`] says whether each field kept its text.
    AgentFillAll {
        texts: &'a [String],
        others: &'a [String],
        guarded: bool,
        click: bool,
        enter: bool,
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
    /// Move the document to `fragment`, without its `#`, as its own `location.hash` does, with no
    /// load and no user activation, only if its address without a fragment is still `base`;
    /// answers `{"nonce": …, "moved": true, "origin": …}`, or `"elsewhere"` true and nothing
    /// done.
    AgentFragment {
        base: &'a str,
        fragment: &'a str,
        nonce: &'a str,
    },
    /// The addresses of the document's frames that show, as their elements name them, the
    /// largest first, at most 16, each at most 2 KiB; answers `{"nonce": …, "frames":
    /// [address, …]}`. What the page says: no more than an order to name them in.
    AgentFrames { nonce: &'a str },
    /// The page's view in CSS pixels and its device pixel ratio; answers `{"nonce": …,
    /// "width": …, "height": …, "ratio": …}`.
    AgentViewport { nonce: &'a str },
    /// Wait for the page to settle after an act (ADR 0276): until it has not changed for `quiet`
    /// milliseconds, or for `first` while nothing has changed since the act, and no element is
    /// `aria-busy`, at most `most`; the only call whose answer is a promise, which the call
    /// awaits. Answers `{"nonce": …, "quiet": bool, "records": n, "added": <text>, "cut":
    /// bool, "origin": …}`, `added` the text of what the page added or showed, at most 1,000
    /// characters, `origin` the document's `performance.timeOrigin`, which every act's answer
    /// carries too, so that a new document is told from a script's route; after an
    /// [`Call::AgentFillAll`] in the same document, `"kept": [bool, …]`, whether each field
    /// still holds its text.
    AgentSettle {
        quiet: u32,
        first: u32,
        most: u32,
        nonce: &'a str,
    },
    /// Find `strings` in the page's text, ignoring case or not, and mark the matches; the
    /// current one is the first after the top of the view when the find began, or with
    /// `backward` the last before it, and is scrolled into view. A `nonce` other than the last
    /// call's begins a new find, which remembers where the page was scrolled. Answers
    /// `{"nonce": …, "count": n, "current": i, "more": bool}`, `current` from 1, 0 with no
    /// match, and `more` when the page's text or its matches were past the script's bounds.
    /// Without `pick`, no match is current or scrolled to, and `"chosen"` says which would have
    /// been, for a page whose frames are searched too (ADR 0313, "Find in frames"); every answer
    /// then also has `"slots": [[key, before, after], …]`, for each child frame's element
    /// [`Call::FindTag`] tagged, how many matches come before it and whether it is after where
    /// the find began, and `"top"`, the current match's top in the view, or null.
    FindSet {
        strings: FindStrings<'a>,
        ignore_case: bool,
        backward: bool,
        pick: bool,
        nonce: &'a str,
    },
    /// Make the match `index`, from 1, current and scroll to it, or with 0 none; answers as
    /// [`Call::FindSet`].
    FindAt { index: u64, nonce: &'a str },
    /// Called on a child frame's element (`Runtime.callFunctionOn`): tag it with oso's `key`
    /// for that frame, so that the frame's text has a slot there; answers `{"nonce": …,
    /// "tagged": true}`, or without `tagged` if it was not.
    FindTag { key: u32, nonce: &'a str },
    /// Scroll so that the point `y` CSS pixels below the top of the child frame tagged `key`
    /// shows; answers as [`Call::FindSet`], `"top"` where that point is now in the view.
    FindShow { key: u32, y: i32, nonce: &'a str },
    /// Go to the next match, or with `backward` the one before, round the ends; answers as
    /// [`Call::FindSet`].
    FindStep { backward: bool, nonce: &'a str },
    /// End the find: take the marks away, and with `keep` select the current match where the
    /// page is, else scroll back to where it was when the find began; answers `{}`.
    FindEnd { keep: bool },
    /// Take the focus from the element that has it, a field the person types in, so that the
    /// page's keys are oso's again (ADR 0313); answers `{}`.
    LeaveField,
    /// Read the languages the submit form of the document at `origin` and `path` offers (ADR
    /// 0227); answers `{"nonce": …, "languages": [[value, label], …], "cut": bool}`, at most
    /// 500, each value and label at most 200 characters, or `"wrongPage"` or `"noForm"` true.
    JudgeLanguages {
        origin: &'a str,
        path: &'a str,
        nonce: &'a str,
    },
}

/// What jejeje's submit puts in the submit form of the document `devtools::Request::FillOn`
/// is made on, the page's own world's, if it is at `origin` and `path`: the task `task`, the
/// language of value `language` and `code`; and the code is brought into view, nothing clicked
/// or sent (ADR 0227). Not a [`Call`], so that no other script of oso's is called on that
/// document, nor this one on any other object. Answers `{"nonce": …, "filled": true,
/// "language": bool}`, or `"wrongPage"`, `"tooLong"`, `"noForm"` or `"noEditor"` true.
/// `Debug` prints how long the code is, never what it is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct JudgeFill<'a> {
    pub origin: &'a str,
    pub path: &'a str,
    pub task: &'a str,
    pub language: &'a str,
    pub code: &'a str,
    pub nonce: &'a str,
}

impl std::fmt::Debug for JudgeFill<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JudgeFill")
            .field("origin", &self.origin)
            .field("path", &self.path)
            .field("task", &self.task)
            .field("language", &self.language)
            .field("code", &format_args!("{} bytes", self.code.len()))
            .finish_non_exhaustive()
    }
}

/// `text` as a JSON string, which is also a JavaScript string literal: `"` and `\` escaped,
/// line feeds, carriage returns and tabs as `\n`, `\r` and `\t`, and every other control
/// character, and U+2028 and U+2029, as `\uXXXX`. Written straight into one string, as a
/// submit's code may be 512 KiB of lines.
pub(crate) fn json_string(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len() + text.len() / 8 + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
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
        Call::AgentScrollPage { .. }
        | Call::AgentFragment { .. }
        | Call::AgentFrames { .. }
        | Call::AgentViewport { .. }
        | Call::AgentSettle { .. } => (AGENT, agent_call(call)),
        Call::FindSet {
            strings,
            ignore_case,
            backward,
            pick,
            nonce,
        } => {
            let strings: Vec<String> = strings.0.iter().map(|s| json_string(s)).collect();
            (
                FIND,
                format!(
                    "set([{}], {ignore_case}, {backward}, {}, {pick})",
                    strings.join(","),
                    json_string(nonce)
                ),
            )
        }
        Call::FindAt { index, nonce } => (FIND, format!("at({index}, {})", json_string(nonce))),
        Call::FindShow { key, y, nonce } => {
            (FIND, format!("show({key}, {y}, {})", json_string(nonce)))
        }
        Call::FindStep { backward, nonce } => {
            (FIND, format!("step({backward}, {})", json_string(nonce)))
        }
        Call::FindEnd { keep } => (FIND, format!("end({keep})")),
        Call::LeaveField => (LEAVE, "leave()".to_owned()),
        Call::JudgeLanguages {
            origin,
            path,
            nonce,
        } => (
            JUDGE,
            format!(
                "languages({}, {}, {})",
                json_string(origin),
                json_string(path),
                json_string(nonce)
            ),
        ),
        Call::AgentClick { .. }
        | Call::AgentFill { .. }
        | Call::AgentFillAll { .. }
        | Call::AgentSubmit { .. }
        | Call::AgentScroll { .. } => (AGENT, "constructor".to_owned()),
        // Only on an element; evaluated alone, it only makes the find's object.
        Call::FindTag { .. } => (FIND, "constructor".to_owned()),
    };
    format!("{}.{called}", script.trim_end().trim_end_matches(';'))
}

/// The member of the agent's acts `call` calls in the world, with its arguments.
fn agent_call(call: &Call<'_>) -> String {
    match *call {
        Call::AgentScrollPage { down, nonce } => {
            format!("scrollPage({down}, {})", json_string(nonce))
        }
        Call::AgentFragment {
            base,
            fragment,
            nonce,
        } => format!(
            "fragment({}, {}, {})",
            json_string(base),
            json_string(fragment),
            json_string(nonce)
        ),
        Call::AgentFrames { nonce } => format!("frames({})", json_string(nonce)),
        Call::AgentViewport { nonce } => format!("viewport({})", json_string(nonce)),
        Call::AgentSettle {
            quiet,
            first,
            most,
            nonce,
        } => format!("settle({quiet}, {first}, {most}, {})", json_string(nonce)),
        _ => "constructor".to_owned(),
    }
}

/// Whether the call's answer is a promise, which its message awaits (`awaitPromise`): only
/// [`Call::AgentSettle`]'s.
pub(crate) fn awaited(call: &Call<'_>) -> bool {
    matches!(call, Call::AgentSettle { .. })
}

/// For a call made on an element or a document (`Runtime.callFunctionOn`), its function, which
/// runs the script and calls the act on `this`, and its arguments, as JSON; `None` for a call
/// made in the world (`Runtime.evaluate`). What a caller gives goes only in the arguments,
/// never in the function.
pub(crate) fn on_element(call: &Call<'_>) -> Option<(String, String)> {
    let (script, act, arguments) = match *call {
        Call::AgentClick { nonce } => (AGENT, "click", vec![json_string(nonce)]),
        Call::AgentFill {
            text,
            guarded,
            nonce,
        } => (
            AGENT,
            "fill",
            vec![json_string(text), guarded.to_string(), json_string(nonce)],
        ),
        Call::AgentSubmit { nonce } => (AGENT, "submit", vec![json_string(nonce)]),
        Call::FindTag { key, nonce } => (FIND, "tag", vec![key.to_string(), json_string(nonce)]),
        Call::AgentScroll { nonce } => (AGENT, "scroll", vec![json_string(nonce)]),
        Call::AgentFillAll {
            texts,
            others,
            guarded,
            click,
            enter,
            nonce,
        } => {
            let texts: Vec<String> = texts.iter().map(|text| json_string(text)).collect();
            let values = [
                format!("[{}]", texts.join(",")),
                guarded.to_string(),
                click.to_string(),
                enter.to_string(),
                json_string(nonce),
            ];
            let mut arguments = json_arguments(&values);
            arguments.pop();
            for other in others {
                arguments.push_str(r#",{"objectId":"#);
                arguments.push_str(&json_string(other));
                arguments.push('}');
            }
            arguments.push(']');
            let function = format!(
                "function(...given) {{ return ({}).fillAll(this, ...given); }}",
                AGENT.trim_end().trim_end_matches(';')
            );
            return Some((function, arguments));
        }
        _ => return None,
    };
    let function = format!(
        "function(...given) {{ return ({}).{act}(this, ...given); }}",
        script.trim_end().trim_end_matches(';')
    );
    Some((function, json_arguments(&arguments)))
}

/// For jejeje's submit, made on the page's own world's document (`Runtime.callFunctionOn`):
/// its function, strict and with its parameters named, with no spread, which would run the
/// page's array iterator over the arguments before `fill` has checked where it is; and its
/// arguments, as JSON, the code only there.
pub(crate) fn fill_on_document(fill: &JudgeFill<'_>) -> (String, String) {
    let function = format!(
        "function(origin, path, task, language, code, nonce) {{ \"use strict\"; \
         return ({}).fill(this, origin, path, task, language, code, nonce); }}",
        JUDGE.trim_end().trim_end_matches(';')
    );
    let JudgeFill {
        origin,
        path,
        task,
        language,
        code,
        nonce,
    } = *fill;
    let arguments = [origin, path, task, language, code, nonce].map(json_string);
    (function, json_arguments(&arguments))
}

/// `values`, each JSON already, as `Runtime.callFunctionOn`'s arguments, in one string.
fn json_arguments(values: &[String]) -> String {
    let size = values.iter().map(|value| value.len() + 11).sum::<usize>();
    let mut out = String::with_capacity(size + 2);
    out.push('[');
    for (i, value) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(r#"{"value":"#);
        out.push_str(value);
        out.push('}');
    }
    out.push(']');
    out
}

#[cfg(test)]
mod tests {
    use super::{Call, FIND, FindStrings, HINTS, awaited, expression, on_element};

    #[test]
    fn leaving_a_field_is_an_object_made_anew_and_its_leave() {
        let leave = expression(&Call::LeaveField);
        assert!(leave.starts_with("// oso's leaving of a field"), "{leave}");
        assert!(leave.ends_with("}).leave()"), "{leave}");
        assert!(!leave.contains("globalThis"), "{leave}");
    }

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
        let moved = expression(&Call::AgentFragment {
            base: "https://a.test/",
            fragment: "x\");alert(1);(\"",
            nonce: "n",
        });
        assert!(
            moved.ends_with(r#".fragment("https://a.test/", "x\");alert(1);(\"", "n")"#),
            "{moved}"
        );
        let settle = expression(&Call::AgentSettle {
            quiet: 150,
            first: 500,
            most: 2000,
            nonce: "n\"4",
        });
        assert!(settle.contains("osoAgent"), "{settle}");
        assert!(
            settle.ends_with(r#".settle(150, 500, 2000, "n\"4")"#),
            "{settle}"
        );
    }

    #[test]
    fn only_a_settle_is_awaited() {
        let settle = Call::AgentSettle {
            quiet: 1,
            first: 1,
            most: 1,
            nonce: "n",
        };
        assert!(awaited(&settle));
        assert!(
            on_element(&settle).is_none(),
            "made in the world, on no element"
        );
        for call in [
            Call::AgentViewport { nonce: "n" },
            Call::PageText { nonce: "n" },
            Call::HintsCancel,
            Call::AgentClick { nonce: "n" },
        ] {
            assert!(!awaited(&call), "{call:?}");
        }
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

    #[test]
    fn a_fill_of_several_fields_gives_its_texts_and_elements_only_as_arguments() {
        let texts = ["\"); fetch('//x'); (\"".to_owned(), "b".to_owned()];
        let others = ["o\"2".to_owned(), "o3".to_owned()];
        let call = Call::AgentFillAll {
            texts: &texts,
            others: &others,
            guarded: true,
            click: true,
            enter: false,
            nonce: "n",
        };
        let (function, arguments) = on_element(&call).unwrap();
        assert!(function.contains("osoAgent") && function.ends_with(".fillAll(this, ...given); }"));
        assert!(!function.contains("fetch"), "{function}");
        assert_eq!(
            arguments,
            r#"[{"value":["\"); fetch('//x'); (\"","b"]},{"value":true},{"value":true},{"value":false},{"value":"n"},{"objectId":"o\"2"},{"objectId":"o3"}]"#
        );
        #[cfg(feature = "browser")]
        {
            let parsed: serde_json::Value = serde_json::from_str(&arguments).unwrap();
            assert_eq!(parsed[0]["value"][0], texts[0].as_str());
            assert_eq!(parsed[5]["objectId"], "o\"2");
        }
        assert!(!awaited(&call));
    }

    #[test]
    fn a_submit_s_code_goes_only_in_the_arguments_and_debug_prints_its_length() {
        use super::{JUDGE, JudgeFill, fill_on_document};
        let code = "\"); fetch('//x'); (\"\u{2028}\n#include <x>";
        let fill = JudgeFill {
            origin: "https://atcoder.jp",
            path: "/contests/abc300/submit",
            task: "abc300_a",
            language: "5001",
            code,
            nonce: "n",
        };
        let (function, arguments) = fill_on_document(&fill);
        // Strict and with no spread in the page's own world, so that no code of the page's
        // runs before `fill` has checked where it is.
        assert!(function.starts_with(
            "function(origin, path, task, language, code, nonce) { \"use strict\"; return ("
        ));
        assert!(function.contains(JUDGE.trim_end()));
        assert!(function.ends_with(".fill(this, origin, path, task, language, code, nonce); }"));
        assert!(
            !function.contains("...given") && !function.contains("fetch('//x')"),
            "{function}"
        );
        assert_eq!(
            arguments,
            r#"[{"value":"https://atcoder.jp"},{"value":"/contests/abc300/submit"},{"value":"abc300_a"},{"value":"5001"},{"value":"\"); fetch('//x'); (\"\u2028\n#include <x>"},{"value":"n"}]"#
        );
        #[cfg(feature = "browser")]
        {
            let parsed: serde_json::Value = serde_json::from_str(&arguments).unwrap();
            assert_eq!(parsed[4]["value"], code);
        }
        let debug = format!("{fill:?}");
        assert!(
            debug.contains("code: 36 bytes") && !debug.contains("include"),
            "{debug}"
        );
        // The languages are read in the world, by a call with oso's strings only.
        let read = expression(&Call::JudgeLanguages {
            origin: "https://atcoder.jp",
            path: "/contests/abc300/submit",
            nonce: "n\"",
        });
        assert!(read.starts_with(JUDGE.trim_end()));
        assert!(
            read.ends_with(r#".languages("https://atcoder.jp", "/contests/abc300/submit", "n\"")"#),
            "{read}"
        );
        assert!(
            on_element(&Call::JudgeLanguages {
                origin: "",
                path: "",
                nonce: ""
            })
            .is_none()
        );
        // The script keeps no name in the page's main world.
        assert!(!JUDGE.contains("globalThis") && !JUDGE.contains("window."));
    }

    #[test]
    fn a_find_s_strings_go_only_in_its_call_escaped_and_debug_prints_none() {
        let strings: Vec<Box<str>> = vec!["a\"]);alert(1);(\"".into(), "かな".into()];
        let set = expression(&Call::FindSet {
            strings: FindStrings(&strings),
            ignore_case: true,
            backward: false,
            pick: true,
            nonce: "n1",
        });
        assert!(set.starts_with(FIND.trim_end().trim_end_matches(';')));
        assert!(
            set.ends_with(r#".set(["a\"]);alert(1);(\"","かな"], true, false, "n1", true)"#),
            "{set}"
        );
        let none = expression(&Call::FindSet {
            strings: FindStrings(&[]),
            ignore_case: false,
            backward: true,
            pick: false,
            nonce: "n1",
        });
        assert!(
            none.ends_with(r#".set([], false, true, "n1", false)"#),
            "{none}"
        );
        // A page's frames (ADR 0313, "Find in frames").
        let at = expression(&Call::FindAt {
            index: 3,
            nonce: "n\"",
        });
        assert!(at.ends_with(r#".at(3, "n\"")"#), "{at}");
        let show = expression(&Call::FindShow {
            key: 2,
            y: -40,
            nonce: "n1",
        });
        assert!(show.ends_with(r#".show(2, -40, "n1")"#), "{show}");
        let tag = Call::FindTag {
            key: 5,
            nonce: "n1",
        };
        let (function, arguments) = on_element(&tag).unwrap();
        assert!(function.contains(".tag(this, ...given)"), "{function}");
        assert_eq!(arguments, r#"[{"value":5},{"value":"n1"}]"#);
        assert!(expression(&tag).ends_with(".constructor"));
        assert!(
            on_element(&Call::FindAt {
                index: 1,
                nonce: "n"
            })
            .is_none()
        );
        let step = expression(&Call::FindStep {
            backward: true,
            nonce: "n2",
        });
        assert!(step.contains("osoFind") && step.ends_with(r#".step(true, "n2")"#));
        assert!(expression(&Call::FindEnd { keep: true }).ends_with(".end(true)"));
        assert!(on_element(&Call::FindEnd { keep: false }).is_none());
        assert_eq!(format!("{:?}", FindStrings(&strings)), "FindStrings(2)");
    }

    /// Each script's file and text, as a call writes it.
    fn scripts() -> [(&'static str, &'static str); 6] {
        use super::{AGENT, JUDGE, LEAVE, TEXT};
        [
            ("agent.js", AGENT),
            ("find.js", FIND),
            ("hints.js", HINTS),
            ("judge.js", JUDGE),
            ("leave.js", LEAVE),
            ("text.js", TEXT),
        ]
        .map(|(file, script)| (file, script.trim_end().trim_end_matches(';')))
    }

    /// The script `written` holds and the member of it it calls, or `None` when it only makes
    /// the object (`.constructor`).
    fn named(written: &str) -> Option<(&'static str, String)> {
        let (file, at) = scripts()
            .into_iter()
            .find_map(|(file, script)| Some((file, written.find(script)? + script.len())))
            .unwrap_or_else(|| panic!("no script in {written}"));
        let rest = written[at..].trim_start_matches(')');
        let member: String = rest
            .strip_prefix('.')
            .unwrap_or_else(|| panic!("no member after {file}: {rest}"))
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '$')
            .collect();
        (member != "constructor").then_some((file, member))
    }

    /// members.txt's (file, member) pairs, which `just page-scripts` checks the scripts
    /// against with node.
    fn listed() -> std::collections::BTreeSet<(&'static str, String)> {
        let mut listed = std::collections::BTreeSet::new();
        for line in include_str!("scripts/members.txt").lines() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let (file, members) = line.split_once(':').expect("`name.js: member …`");
            let file = scripts()
                .into_iter()
                .map(|(file, _)| file)
                .find(|known| *known == file)
                .unwrap_or_else(|| panic!("members.txt names {file}, which scripts.rs has not"));
            for member in members.split_whitespace() {
                assert!(
                    listed.insert((file, member.to_owned())),
                    "{file} {member} again"
                );
            }
        }
        listed
    }

    /// A call of each kind, with `strings` to find and `texts` to fill.
    fn every_call<'a>(strings: &'a [Box<str>], texts: &'a [String]) -> [Call<'a>; 22] {
        [
            Call::HintsShow {
                alphabet: "a",
                links_only: false,
                nonce: "n",
            },
            Call::HintsType("a"),
            Call::HintsCancel,
            Call::PageText { nonce: "n" },
            Call::AgentClick { nonce: "n" },
            Call::AgentFill {
                text: "a",
                guarded: false,
                nonce: "n",
            },
            Call::AgentFillAll {
                texts,
                others: texts,
                guarded: false,
                click: false,
                enter: false,
                nonce: "n",
            },
            Call::AgentSubmit { nonce: "n" },
            Call::AgentScroll { nonce: "n" },
            Call::AgentScrollPage {
                down: true,
                nonce: "n",
            },
            Call::AgentFrames { nonce: "n" },
            Call::AgentFragment {
                base: "b",
                fragment: "f",
                nonce: "n",
            },
            Call::AgentViewport { nonce: "n" },
            Call::AgentSettle {
                quiet: 1,
                first: 1,
                most: 1,
                nonce: "n",
            },
            Call::FindSet {
                strings: FindStrings(strings),
                ignore_case: false,
                backward: false,
                pick: true,
                nonce: "n",
            },
            Call::FindAt {
                index: 1,
                nonce: "n",
            },
            Call::FindTag { key: 1, nonce: "n" },
            Call::FindShow {
                key: 1,
                y: 0,
                nonce: "n",
            },
            Call::FindStep {
                backward: false,
                nonce: "n",
            },
            Call::FindEnd { keep: false },
            Call::LeaveField,
            Call::JudgeLanguages {
                origin: "o",
                path: "p",
                nonce: "n",
            },
        ]
    }

    #[test]
    fn the_calls_name_exactly_the_members_members_txt_lists() {
        use super::{JudgeFill, fill_on_document};
        let strings: Vec<Box<str>> = vec!["a".into()];
        let texts = ["a".to_owned()];
        let mut called = std::collections::BTreeSet::new();
        for call in &every_call(&strings, &texts) {
            called.extend(named(&expression(call)));
            if let Some((function, _)) = on_element(call) {
                called.extend(named(&function));
            }
        }
        let fill = JudgeFill {
            origin: "o",
            path: "p",
            task: "t",
            language: "l",
            code: "c",
            nonce: "n",
        };
        called.extend(named(&fill_on_document(&fill).0));
        // A member no call names, or a call of a member not listed, fails here; a script whose
        // object lacks a listed member fails `just page-scripts`.
        assert_eq!(called, listed());
    }
}
