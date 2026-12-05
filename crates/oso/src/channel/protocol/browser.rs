//! The agent channel's browser methods (ADR 0206, "The agent", B6a), one for each browser
//! tool of `oso mcp`, parsed into plain data. What each may do is the app's to say; this only
//! reads what was sent. A build without the browser parses them too, and refuses them.
//!
//! Must not depend on: sockets, threads, editor state or CEF.
//!
//! - `browser_open`: `{"address": "https://docs.rs/serde", "page": 12}` opens an address the
//!   agent's list holds in a new agent's page, or in its page `page`; `page` is optional.
//! - `browser_show`: `{"address": "https://github.com/o/r/pull/1"}` asks the person to open an
//!   address in a page of their own, which the agent does not get, or opens it unasked if they
//!   let agents show them its host.
//! - `browser_pages`: the agent's pages.
//! - `browser_text`: `{"page": 12, "offset": 0}`, the text of an agent's page from the byte
//!   `offset`.
//! - `browser_tree`: `{"page": 12, "offset": 0}`, its accessibility tree from row `offset`.
//! - `browser_close`: `{"page": 12}` closes an agent's page.
//! - `browser_click`: `{"page": 12, "ref": 5}` clicks the node the tree named `[ref=5]` (B6b).
//! - `browser_type`: `{"page": 12, "ref": 7, "text": "serde", "enter": true}` fills a field
//!   with `text`, then sends its form if `enter`, which is optional.
//! - `browser_scroll`: `{"page": 12, "ref": 9}` brings a node into view, or `{"page": 12,
//!   "direction": "up"}` scrolls the page, down unless it says up.
//! - `browser_screenshot`: `{"page": 12}`, a JPEG of what the page shows.

use serde_json::{Map, Value};

use super::only;
use super::sessions::Hold;

/// The methods of this module, as the tools that call them are named.
pub const METHODS: [&str; 10] = [
    "browser_open",
    "browser_show",
    "browser_pages",
    "browser_text",
    "browser_tree",
    "browser_close",
    "browser_click",
    "browser_type",
    "browser_scroll",
    "browser_screenshot",
];

/// The most characters an agent types into a field at once, as the script takes.
pub const MAX_TYPED_CHARS: usize = 4096;

/// The longest address taken, in bytes, as the person's address prompt takes.
pub const MAX_ADDRESS: usize = 4096;

/// A browser method's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// Opens `address` in a new agent's page, or in the agent's page `page`.
    Open { address: String, page: Option<u64> },
    /// Asks the person to open `address` in a page of their own.
    Show { address: String },
    /// Lists the agent's pages.
    Pages,
    /// The text of the agent's page `page`, from the byte `offset`, as `next_offset` gives it.
    Text { page: u64, offset: usize },
    /// The accessibility tree of the agent's page `page`, from the row `offset`.
    Tree { page: u64, offset: usize },
    /// Closes the agent's page `page`.
    Close { page: u64 },
    /// Clicks the node `reference` of the agent's page `page`'s last tree (B6b).
    Click { page: u64, reference: usize },
    /// Fills the field `reference` with `text`, then sends its form if `enter`.
    Type {
        page: u64,
        reference: usize,
        text: String,
        enter: bool,
    },
    /// Brings the node `reference` into view, or with none scrolls the page, `down` or up.
    Scroll {
        page: u64,
        reference: Option<usize>,
        down: bool,
    },
    /// A JPEG of what the agent's page `page` shows.
    Screenshot { page: u64 },
}

impl Call {
    /// The method's name, as `*Agent*` logs it.
    pub fn method(&self) -> &'static str {
        match self {
            Self::Open { .. } => "browser_open",
            Self::Show { .. } => "browser_show",
            Self::Pages => "browser_pages",
            Self::Text { .. } => "browser_text",
            Self::Tree { .. } => "browser_tree",
            Self::Close { .. } => "browser_close",
            Self::Click { .. } => "browser_click",
            Self::Type { .. } => "browser_type",
            Self::Scroll { .. } => "browser_scroll",
            Self::Screenshot { .. } => "browser_screenshot",
        }
    }

    /// How long the server holds its reply: `browser_open` and `browser_show` as long as the
    /// person takes to answer them; the others as any request.
    pub fn hold(&self) -> Hold {
        match self {
            Self::Open { .. } | Self::Show { .. } => Hold::Person,
            _ => Hold::Usual,
        }
    }

    /// Whether it changes what the agent's pages or the person's windows show, as opening,
    /// showing, closing and acting do; the others only read.
    pub fn changes(&self) -> bool {
        matches!(
            self,
            Self::Open { .. }
                | Self::Show { .. }
                | Self::Close { .. }
                | Self::Click { .. }
                | Self::Type { .. }
                | Self::Scroll { .. }
        )
    }
}

/// The call `method` with `params`, if `method` is one of [`METHODS`].
pub fn parse(method: &str, params: &Map<String, Value>) -> Option<Result<Call, String>> {
    Some(match method {
        "browser_open" => only(params, method, &["address", "page"]).and_then(|()| {
            let address = address(params, method)?;
            let page = match params.get("page") {
                None | Some(Value::Null) => None,
                Some(_) => Some(page(params, method)?),
            };
            Ok(Call::Open { address, page })
        }),
        "browser_show" => only(params, method, &["address"]).and_then(|()| {
            Ok(Call::Show {
                address: address(params, method)?,
            })
        }),
        "browser_pages" => only(params, method, &[]).map(|()| Call::Pages),
        "browser_text" => only(params, method, &["page", "offset"]).and_then(|()| {
            Ok(Call::Text {
                page: page(params, method)?,
                offset: offset(params, method)?,
            })
        }),
        "browser_tree" => only(params, method, &["page", "offset"]).and_then(|()| {
            Ok(Call::Tree {
                page: page(params, method)?,
                offset: offset(params, method)?,
            })
        }),
        "browser_close" => only(params, method, &["page"]).and_then(|()| {
            Ok(Call::Close {
                page: page(params, method)?,
            })
        }),
        "browser_click" => only(params, method, &["page", "ref"]).and_then(|()| {
            Ok(Call::Click {
                page: page(params, method)?,
                reference: reference(params, method)?
                    .ok_or_else(|| format!("{method} needs \"ref\", a node's from browser_tree"))?,
            })
        }),
        "browser_type" => parse_type(params, method),
        "browser_scroll" => parse_scroll(params, method),
        "browser_screenshot" => only(params, method, &["page"]).and_then(|()| {
            Ok(Call::Screenshot {
                page: page(params, method)?,
            })
        }),
        _ => return None,
    })
}

/// The parameters of `browser_type`.
fn parse_type(params: &Map<String, Value>, method: &str) -> Result<Call, String> {
    only(params, method, &["page", "ref", "text", "enter"]).and_then(|()| {
        let text = match params.get("text") {
            Some(Value::String(text)) if text.chars().count() <= MAX_TYPED_CHARS => text.clone(),
            Some(Value::String(_)) => {
                return Err(format!(
                    "{method} types at most {MAX_TYPED_CHARS} characters"
                ));
            }
            _ => return Err(format!("{method} needs a string parameter \"text\"")),
        };
        let enter = match params.get("enter") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(enter)) => *enter,
            Some(_) => return Err(format!("{method}'s \"enter\" must be true or false")),
        };
        Ok(Call::Type {
            page: page(params, method)?,
            reference: reference(params, method)?
                .ok_or_else(|| format!("{method} needs \"ref\", a field's from browser_tree"))?,
            text,
            enter,
        })
    })
}

/// The parameters of `browser_scroll`.
fn parse_scroll(params: &Map<String, Value>, method: &str) -> Result<Call, String> {
    only(params, method, &["page", "ref", "direction"]).and_then(|()| {
        let down = match params.get("direction") {
            None | Some(Value::Null) => true,
            Some(Value::String(direction)) if direction == "down" => true,
            Some(Value::String(direction)) if direction == "up" => false,
            Some(_) => return Err(format!("{method}'s \"direction\" is \"up\" or \"down\"")),
        };
        let reference = reference(params, method)?;
        if reference.is_some() && params.get("direction").is_some_and(|d| !d.is_null()) {
            return Err(format!("{method} takes \"ref\" or \"direction\", not both"));
        }
        Ok(Call::Scroll {
            page: page(params, method)?,
            reference,
            down,
        })
    })
}

/// The address `params` gives, of at most [`MAX_ADDRESS`] bytes.
fn address(params: &Map<String, Value>, method: &str) -> Result<String, String> {
    match params.get("address") {
        Some(Value::String(address)) if address.len() <= MAX_ADDRESS => Ok(address.clone()),
        Some(Value::String(_)) => Err(format!("an address is at most {MAX_ADDRESS} bytes")),
        _ => Err(format!("{method} needs a string parameter \"address\"")),
    }
}

/// The node `params` names by its `ref`, a number from 1, if it names one.
fn reference(params: &Map<String, Value>, method: &str) -> Result<Option<usize>, String> {
    match params.get("ref") {
        None | Some(Value::Null) => Ok(None),
        Some(reference) => reference
            .as_u64()
            .filter(|&n| n >= 1)
            .and_then(|n| usize::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("{method}'s \"ref\" is a number from browser_tree's [ref=n]")),
    }
}

/// The page `params` names, as `browser_pages` gives it.
fn page(params: &Map<String, Value>, method: &str) -> Result<u64, String> {
    params
        .get("page")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("{method} needs \"page\", a page's id from browser_pages"))
}

/// Where `params` asks to start, from 0.
fn offset(params: &Map<String, Value>, method: &str) -> Result<usize, String> {
    match params.get("offset") {
        None | Some(Value::Null) => Ok(0),
        Some(offset) => offset
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| format!("{method}'s \"offset\" must be a whole number")),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{Call, Hold, MAX_ADDRESS, MAX_TYPED_CHARS, METHODS, parse};

    fn params(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }

    fn call(method: &str, value: Value) -> Result<Call, String> {
        parse(method, &params(value)).expect(method)
    }

    #[test]
    fn each_method_reads_its_parameters_and_nothing_else() {
        let calls = [
            call(
                "browser_open",
                json!({"address": "https://docs.rs/", "page": 3}),
            ),
            call("browser_show", json!({"address": "https://docs.rs/"})),
            call("browser_pages", json!({})),
            call("browser_text", json!({"page": 3, "offset": 10})),
            call("browser_tree", json!({"page": 3})),
            call("browser_close", json!({"page": 3})),
            call("browser_click", json!({"page": 3, "ref": 5})),
            call(
                "browser_type",
                json!({"page": 3, "ref": 7, "text": "serde", "enter": true}),
            ),
            call("browser_scroll", json!({"page": 3, "direction": "up"})),
            call("browser_screenshot", json!({"page": 3})),
        ];
        assert_eq!(
            calls,
            [
                Ok(Call::Open {
                    address: "https://docs.rs/".into(),
                    page: Some(3)
                }),
                Ok(Call::Show {
                    address: "https://docs.rs/".into()
                }),
                Ok(Call::Pages),
                Ok(Call::Text {
                    page: 3,
                    offset: 10
                }),
                Ok(Call::Tree { page: 3, offset: 0 }),
                Ok(Call::Close { page: 3 }),
                Ok(Call::Click {
                    page: 3,
                    reference: 5
                }),
                Ok(Call::Type {
                    page: 3,
                    reference: 7,
                    text: "serde".into(),
                    enter: true
                }),
                Ok(Call::Scroll {
                    page: 3,
                    reference: None,
                    down: false
                }),
                Ok(Call::Screenshot { page: 3 }),
            ]
        );
        assert_eq!(
            call("browser_scroll", json!({"page": 3, "ref": 9})),
            Ok(Call::Scroll {
                page: 3,
                reference: Some(9),
                down: true
            })
        );
        for (call, method) in calls.iter().zip(METHODS) {
            assert_eq!(call.as_ref().map(Call::method), Ok(method));
        }
        assert_eq!(
            call("browser_open", json!({"address": "https://docs.rs/"})),
            Ok(Call::Open {
                address: "https://docs.rs/".into(),
                page: None
            })
        );
        assert!(parse("browser_script", &Map::new()).is_none());
    }

    #[test]
    fn what_is_wrong_is_refused() {
        for (method, value) in [
            ("browser_open", json!({})),
            ("browser_open", json!({"address": 3})),
            (
                "browser_open",
                json!({"address": "x".repeat(MAX_ADDRESS + 1)}),
            ),
            (
                "browser_open",
                json!({"address": "https://docs.rs/", "page": "3"}),
            ),
            (
                "browser_open",
                json!({"address": "https://docs.rs/", "script": "x"}),
            ),
            ("browser_show", json!({})),
            (
                "browser_show",
                json!({"address": "x".repeat(MAX_ADDRESS + 1)}),
            ),
            (
                "browser_show",
                json!({"address": "https://docs.rs/", "page": 3}),
            ),
            ("browser_pages", json!({"page": 1})),
            ("browser_text", json!({})),
            ("browser_text", json!({"page": -1})),
            ("browser_tree", json!({"page": 1, "offset": -1})),
            ("browser_close", json!({"page": 1.5})),
            ("browser_click", json!({"page": 1})),
            ("browser_click", json!({"page": 1, "ref": 0})),
            ("browser_click", json!({"page": 1, "ref": 2, "script": "x"})),
            ("browser_type", json!({"page": 1, "ref": 2})),
            (
                "browser_type",
                json!({"page": 1, "ref": 2, "text": "x".repeat(MAX_TYPED_CHARS + 1)}),
            ),
            (
                "browser_type",
                json!({"page": 1, "ref": 2, "text": "x", "enter": "yes"}),
            ),
            ("browser_scroll", json!({"page": 1, "direction": "left"})),
            (
                "browser_scroll",
                json!({"page": 1, "ref": 2, "direction": "up"}),
            ),
            ("browser_screenshot", json!({})),
        ] {
            assert!(call(method, value.clone()).is_err(), "{method} {value}");
        }
    }

    #[test]
    fn only_reads_change_nothing() {
        let open = Call::Open {
            address: String::new(),
            page: None,
        };
        assert!(open.changes());
        assert!(Call::Close { page: 1 }.changes());
        assert!(
            Call::Click {
                page: 1,
                reference: 1
            }
            .changes()
        );
        assert!(!Call::Screenshot { page: 1 }.changes());
        assert_eq!(open.hold(), Hold::Person);
        let show = Call::Show {
            address: String::new(),
        };
        assert!(show.changes());
        assert_eq!(show.hold(), Hold::Person);
        assert_eq!(Call::Pages.hold(), Hold::Usual);
        for reads in [
            Call::Pages,
            Call::Text { page: 1, offset: 0 },
            Call::Tree { page: 1, offset: 0 },
        ] {
            assert!(!reads.changes(), "{reads:?}");
        }
    }
}
