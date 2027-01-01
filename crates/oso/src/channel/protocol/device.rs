//! The device methods, `device_look` (ADR 0357, step 7), `device_act` (step 8) and `device_ask` (ADR 0382):
//! what each asks for.
//!
//! Must not depend on: sockets, a device or who has one lent; it only parses.
//!
//! - `device_look`: `{"what": "picture"}`, or `"elements"`, or `"both"`, which it is without.
//! - `device_act`: `{"act": "tap", "look": "…", "element": 3}`, `{"act": "scroll", "direction": "down"}`,
//!   which may name an element too, `{"act": "type", "look": "…", "element": 4, "text": "…", "enter": true}`,
//!   or `{"act": "home"}`, `"back"` or `"recents"`. No act takes a parameter it does not use.
//! - `device_ask`: `{"device": "iPhone 17"}`, or nothing.
//! - A text may be a password: no error here repeats it, nor does printing it for debugging.

use std::time::Duration;

use serde_json::{Map, Value};

use super::super::wire::short;

/// The method, and the tool's name.
pub const LOOK: &str = "device_look";

/// How long the server holds a look: the device's own 10 s, and the picture's making.
pub const LOOK_WITHIN: Duration = Duration::from_secs(15);

/// The method that acts, and its tool's name.
pub const ACT: &str = "device_act";

/// How long the server holds an act: its wait for the person, the look before a tap, and the act, of
/// which a text takes up to 50 s.
pub const ACT_WITHIN: Duration = Duration::from_secs(70);

/// The method that asks the person for a device, and its tool's name.
pub const ASK: &str = "device_ask";

/// The longest name of a device taken, in bytes.
pub const MAX_NAME: usize = 200;

/// The most characters of a text.
pub const MAX_TEXT: usize = 500;

/// The longest `look` taken, in bytes: oso's own are 16.
const MAX_LOOK: usize = 64;

/// What a look asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Picture,
    Elements,
    Both,
}

impl What {
    pub const ALL: [&str; 3] = ["picture", "elements", "both"];
}

/// For the look itself, which only a Mac's oso can take.
#[cfg(target_os = "macos")]
impl What {
    pub fn picture(self) -> bool {
        self != Self::Elements
    }

    pub fn elements(self) -> bool {
        self != Self::Picture
    }

    /// As a row of the log has it.
    pub fn said(self) -> &'static str {
        match self {
            Self::Picture => "picture",
            Self::Elements => "elements",
            Self::Both => "picture and elements",
        }
    }
}

/// An element of a look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct On {
    /// The word the look's answer gave.
    pub look: String,
    /// Its number there, from 1.
    pub element: u16,
}

/// Where what is on the screen is looked at next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

impl Way {
    pub const ALL: [(&str, Self); 4] = [
        ("up", Self::Up),
        ("down", Self::Down),
        ("left", Self::Left),
        ("right", Self::Right),
    ];
}

/// An act on a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Tap(On),
    /// The text goes to this element, and Return after it with `enter`.
    Type {
        on: On,
        text: Text,
        enter: bool,
    },
    /// The element, or the whole screen without one.
    Scroll(Way, Option<On>),
    Home,
    /// Of an Android device alone, as is the next.
    Back,
    Recents,
}

impl Act {
    pub const ALL: [&str; 6] = ["tap", "type", "scroll", "home", "back", "recents"];
}

/// For the act itself, which only a Mac's oso can do.
#[cfg(target_os = "macos")]
impl Act {
    pub fn word(&self) -> &'static str {
        match self {
            Self::Tap(_) => "tap",
            Self::Type { .. } => "type",
            Self::Scroll(..) => "scroll",
            Self::Home => "home",
            Self::Back => "back",
            Self::Recents => "recents",
        }
    }
}

/// What an agent types: 1 to [`MAX_TEXT`] characters that a US keyboard has.
#[derive(Clone, PartialEq, Eq)]
pub struct Text(String);

impl Text {
    fn new(text: &str) -> Option<Self> {
        let has = |byte| matches!(byte, b' '..=b'~');
        let fits = (1..=MAX_TEXT).contains(&text.len()) && text.bytes().all(has);
        fits.then(|| Self(text.to_owned()))
    }

    #[cfg(target_os = "macos")]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Text(..)")
    }
}

/// The parameters of `device_act`.
pub fn parse_act(params: &Map<String, Value>) -> Result<Act, String> {
    let act = params.get("act").and_then(Value::as_str);
    let takes: &[&str] = match act {
        Some("tap") => &["act", "look", "element"],
        Some("type") => &["act", "look", "element", "text", "enter"],
        Some("scroll") => &["act", "direction", "look", "element"],
        Some("home" | "back" | "recents") => &["act"],
        _ => {
            return Err(format!(
                "{ACT}'s \"act\" is \"tap\", \"type\", \"scroll\", \"home\", \"back\" or \"recents\""
            ));
        }
    };
    let act = act.unwrap_or_default();
    if let Some(other) = params.keys().find(|name| !takes.contains(&name.as_str())) {
        return Err(format!(
            "{ACT}'s {act} takes no parameter {:?}",
            short(other)
        ));
    }
    match act {
        "tap" => Ok(Act::Tap(needed(params, act)?)),
        "type" => {
            let on = needed(params, act)?;
            let text = params.get("text").and_then(Value::as_str);
            let text = text.and_then(Text::new).ok_or_else(|| {
                format!(
                    "{ACT}'s \"text\" is 1 to {MAX_TEXT} characters of a US keyboard, without a line break: nothing was typed"
                )
            })?;
            let enter = match params.get("enter") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(enter)) => *enter,
                Some(_) => return Err(format!("{ACT}'s \"enter\" is true or false")),
            };
            Ok(Act::Type { on, text, enter })
        }
        "scroll" => {
            let said = params.get("direction").and_then(Value::as_str);
            let way = Way::ALL.into_iter().find(|(word, _)| Some(*word) == said);
            let (_, way) = way.ok_or_else(|| {
                format!("{ACT}'s \"direction\" is \"up\", \"down\", \"left\" or \"right\"")
            })?;
            Ok(Act::Scroll(way, on(params)?))
        }
        "back" => Ok(Act::Back),
        "recents" => Ok(Act::Recents),
        _ => Ok(Act::Home),
    }
}

/// The element `params` name, which `act` needs.
fn needed(params: &Map<String, Value>, act: &str) -> Result<On, String> {
    on(params)?.ok_or_else(|| {
        format!("{ACT}'s {act} needs \"look\" and \"element\", from {LOOK}'s answer")
    })
}

/// The element `params` name, if they name one: both its parts or none.
fn on(params: &Map<String, Value>) -> Result<Option<On>, String> {
    let given = |name| params.get(name).filter(|value| !value.is_null());
    let (look, element) = (given("look"), given("element"));
    if look.is_none() && element.is_none() {
        return Ok(None);
    }
    let look = look.and_then(Value::as_str);
    let element = element.and_then(Value::as_u64);
    let element = element.and_then(|element| u16::try_from(element).ok());
    match (look, element) {
        (Some(look), Some(element)) if look.len() <= MAX_LOOK && element > 0 => Ok(Some(On {
            look: look.to_owned(),
            element,
        })),
        _ => Err(format!(
            "{ACT} takes \"look\" and \"element\" together, a text and a number, from {LOOK}'s answer"
        )),
    }
}

/// The parameters of `device_look`.
pub fn parse(params: &Map<String, Value>) -> Result<What, String> {
    if let Some(other) = params.keys().find(|name| name.as_str() != "what") {
        return Err(format!("{LOOK} takes no parameter {:?}", short(other)));
    }
    match params.get("what") {
        None | Some(Value::Null) => Ok(What::Both),
        Some(Value::String(what)) if what == "picture" => Ok(What::Picture),
        Some(Value::String(what)) if what == "elements" => Ok(What::Elements),
        Some(Value::String(what)) if what == "both" => Ok(What::Both),
        Some(_) => Err(format!(
            "{LOOK}'s \"what\" is \"picture\", \"elements\" or \"both\""
        )),
    }
}

/// The parameters of `device_ask`: the name or the ID of the device, if it gives one.
pub fn parse_ask(params: &Map<String, Value>) -> Result<Option<String>, String> {
    if let Some(other) = params.keys().find(|name| name.as_str() != "device") {
        return Err(format!("{ASK} takes no parameter {:?}", short(other)));
    }
    match params.get("device") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) if name.len() <= MAX_NAME => Ok(Some(name.clone())),
        Some(_) => Err(format!(
            "{ASK}'s \"device\" is a name or a UDID, of at most {MAX_NAME} bytes"
        )),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Act, MAX_NAME, MAX_TEXT, On, Text, Way, What, parse, parse_act, parse_ask};

    #[test]
    fn an_ask_names_a_device_or_none() {
        let ask = |params: serde_json::Value| parse_ask(params.as_object().unwrap());
        assert_eq!(ask(json!({})), Ok(None));
        assert_eq!(ask(json!({ "device": null })), Ok(None));
        let named = ask(json!({ "device": "iPhone 17" }));
        assert_eq!(named, Ok(Some("iPhone 17".into())));
        for wrong in [
            json!({ "device": 17 }),
            json!({ "device": "a".repeat(MAX_NAME + 1) }),
            json!({ "device": "iPhone 17", "why": "to look" }),
        ] {
            assert!(ask(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_look_is_of_both_unless_it_says_which() {
        let look = |params: serde_json::Value| parse(params.as_object().unwrap());
        assert_eq!(look(json!({})), Ok(What::Both));
        for (word, what) in What::ALL
            .into_iter()
            .zip([What::Picture, What::Elements, What::Both])
        {
            assert_eq!(look(json!({ "what": word })), Ok(what));
        }
        for wrong in [
            json!({"what": "values"}),
            json!({"what": 1}),
            json!({"device": "iPhone 17"}),
        ] {
            assert!(look(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn an_act_takes_what_it_uses_and_nothing_else() {
        let act = |params: serde_json::Value| parse_act(params.as_object().unwrap());
        let on = || On {
            look: "ab12".into(),
            element: 3,
        };
        let given = [
            (
                json!({"act": "tap", "look": "ab12", "element": 3}),
                Act::Tap(on()),
            ),
            (json!({"act": "home"}), Act::Home),
            (json!({"act": "back"}), Act::Back),
            (json!({"act": "recents"}), Act::Recents),
            (
                json!({"act": "scroll", "direction": "down"}),
                Act::Scroll(Way::Down, None),
            ),
            (
                json!({"act": "scroll", "direction": "left", "look": "ab12", "element": 3}),
                Act::Scroll(Way::Left, Some(on())),
            ),
        ];
        for (params, means) in given {
            assert_eq!(act(params), Ok(means));
        }
        for wrong in [
            json!({}),
            json!({"act": "tap", "look": "ab12", "element": 3, "text": "a"}),
            json!({"act": "drag"}),
            json!({"act": "tap"}),
            json!({"act": "tap", "look": "ab12"}),
            json!({"act": "tap", "element": 3}),
            json!({"act": "tap", "look": "ab12", "element": 0}),
            json!({"act": "tap", "look": "ab12", "element": 65536}),
            json!({"act": "tap", "look": "ab12", "element": "3"}),
            json!({"act": "tap", "look": "a".repeat(65), "element": 3}),
            json!({"act": "tap", "look": "ab12", "element": 3, "x": 1}),
            json!({"act": "home", "look": "ab12", "element": 3}),
            json!({"act": "back", "look": "ab12", "element": 3}),
            json!({"act": "recents", "direction": "up"}),
            json!({"act": "scroll"}),
            json!({"act": "scroll", "direction": "in"}),
            json!({"act": "scroll", "direction": "up", "element": 3}),
        ] {
            assert!(act(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_text_is_of_a_us_keyboard_s_characters_and_no_error_repeats_it() {
        let act = |text: serde_json::Value, enter: serde_json::Value| {
            let params = json!({
                "act": "type", "look": "ab12", "element": 3, "text": text, "enter": enter,
            });
            parse_act(params.as_object().unwrap())
        };
        let all: String = (' '..='~').collect();
        for (enter, is) in [
            (json!(null), false),
            (json!(false), false),
            (json!(true), true),
        ] {
            let Ok(Act::Type { on, text, enter }) = act(json!(all), enter) else {
                panic!("a text");
            };
            assert_eq!((on.element, enter), (3, is));
            assert_eq!(text, Text(all.clone()));
            assert_eq!(format!("{text:?}"), "Text(..)");
        }
        assert!(act(json!("a".repeat(MAX_TEXT)), json!(null)).is_ok());
        for wrong in [
            json!("hunter2é"),
            json!("hunter2\n"),
            json!("hunter2\t"),
            json!("hunter2か"),
            json!(format!("hunter2{}", "a".repeat(MAX_TEXT))),
            json!(["hunter2"]),
            json!(""),
            json!(null),
        ] {
            let why = act(wrong, json!(null)).unwrap_err();
            assert!(!why.contains("hunter2") && !why.contains("507"), "{why}");
        }
        assert!(act(json!("hunter2"), json!("yes")).is_err());
        let no_field = json!({"act": "type", "text": "hunter2"});
        assert!(parse_act(no_field.as_object().unwrap()).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_look_takes_only_what_it_is_of() {
        assert!(What::Both.picture() && What::Both.elements());
        assert!(!What::Elements.picture() && !What::Picture.elements());
    }
}
