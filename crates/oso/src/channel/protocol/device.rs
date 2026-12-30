//! The device method, `device_look` (ADR 0357, step 7): what a look asks for.
//!
//! Must not depend on: sockets, a device or who has one lent; it only parses.
//!
//! - `device_look`: `{"what": "picture"}`, or `"elements"`, or `"both"`, which it is without.

use std::time::Duration;

use serde_json::{Map, Value};

use super::super::wire::short;

/// The method, and the tool's name.
pub const LOOK: &str = "device_look";

/// How long the server holds a look: the device's own 10 s, and the picture's making.
pub const LOOK_WITHIN: Duration = Duration::from_secs(15);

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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{What, parse};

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

    #[cfg(target_os = "macos")]
    #[test]
    fn a_look_takes_only_what_it_is_of() {
        assert!(What::Both.picture() && What::Both.elements());
        assert!(!What::Elements.picture() && !What::Picture.elements());
    }
}
