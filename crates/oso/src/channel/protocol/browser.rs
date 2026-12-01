//! The agent channel's browser methods (ADR 0206, "The agent", B6a), one for each browser
//! tool of `oso mcp`, parsed into plain data. What each may do is the app's to say; this only
//! reads what was sent. A build without the browser parses them too, and refuses them.
//!
//! Must not depend on: sockets, threads, editor state or CEF.
//!
//! - `browser_open`: `{"address": "https://docs.rs/serde", "page": 12}` opens an address the
//!   agent's list holds in a new agent's page, or in its page `page`; `page` is optional.
//! - `browser_pages`: the agent's pages.
//! - `browser_text`: `{"page": 12, "offset": 0}`, the text of an agent's page from the byte
//!   `offset`.
//! - `browser_tree`: `{"page": 12, "offset": 0}`, its accessibility tree from row `offset`.
//! - `browser_close`: `{"page": 12}` closes an agent's page.

use serde_json::{Map, Value};

use super::only;
use super::sessions::Hold;

/// The methods of this module, as the tools that call them are named.
pub const METHODS: [&str; 5] = [
    "browser_open",
    "browser_pages",
    "browser_text",
    "browser_tree",
    "browser_close",
];

/// The longest address taken, in bytes, as the person's address prompt takes.
pub const MAX_ADDRESS: usize = 4096;

/// A browser method's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// Opens `address` in a new agent's page, or in the agent's page `page`.
    Open { address: String, page: Option<u64> },
    /// Lists the agent's pages.
    Pages,
    /// The text of the agent's page `page`, from the byte `offset`, as `next_offset` gives it.
    Text { page: u64, offset: usize },
    /// The accessibility tree of the agent's page `page`, from the row `offset`.
    Tree { page: u64, offset: usize },
    /// Closes the agent's page `page`.
    Close { page: u64 },
}

impl Call {
    /// The method's name, as `*Agent*` logs it.
    pub fn method(&self) -> &'static str {
        match self {
            Self::Open { .. } => "browser_open",
            Self::Pages => "browser_pages",
            Self::Text { .. } => "browser_text",
            Self::Tree { .. } => "browser_tree",
            Self::Close { .. } => "browser_close",
        }
    }

    /// How long the server holds its reply: `browser_open` as long as the person takes to
    /// answer whether the browser starts, when it is not running; the others as any request.
    pub fn hold(&self) -> Hold {
        match self {
            Self::Open { .. } => Hold::Person,
            _ => Hold::Usual,
        }
    }

    /// Whether it changes what the agent's pages show, as `browser_open` and `browser_close`
    /// do; the others only read.
    pub fn changes(&self) -> bool {
        matches!(self, Self::Open { .. } | Self::Close { .. })
    }
}

/// The call `method` with `params`, if `method` is one of [`METHODS`].
pub fn parse(method: &str, params: &Map<String, Value>) -> Option<Result<Call, String>> {
    Some(match method {
        "browser_open" => only(params, method, &["address", "page"]).and_then(|()| {
            let address = match params.get("address") {
                Some(Value::String(address)) if address.len() <= MAX_ADDRESS => address.clone(),
                Some(Value::String(_)) => {
                    return Err(format!("an address is at most {MAX_ADDRESS} bytes"));
                }
                _ => return Err(format!("{method} needs a string parameter \"address\"")),
            };
            let page = match params.get("page") {
                None | Some(Value::Null) => None,
                Some(_) => Some(page(params, method)?),
            };
            Ok(Call::Open { address, page })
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
        _ => return None,
    })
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

    use super::{Call, Hold, MAX_ADDRESS, METHODS, parse};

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
            call("browser_pages", json!({})),
            call("browser_text", json!({"page": 3, "offset": 10})),
            call("browser_tree", json!({"page": 3})),
            call("browser_close", json!({"page": 3})),
        ];
        assert_eq!(
            calls,
            [
                Ok(Call::Open {
                    address: "https://docs.rs/".into(),
                    page: Some(3)
                }),
                Ok(Call::Pages),
                Ok(Call::Text {
                    page: 3,
                    offset: 10
                }),
                Ok(Call::Tree { page: 3, offset: 0 }),
                Ok(Call::Close { page: 3 }),
            ]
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
            ("browser_pages", json!({"page": 1})),
            ("browser_text", json!({})),
            ("browser_text", json!({"page": -1})),
            ("browser_tree", json!({"page": 1, "offset": -1})),
            ("browser_close", json!({"page": 1.5})),
        ] {
            assert!(call(method, value.clone()).is_err(), "{method} {value}");
        }
    }

    #[test]
    fn only_open_and_close_change_anything() {
        let open = Call::Open {
            address: String::new(),
            page: None,
        };
        assert!(open.changes());
        assert!(Call::Close { page: 1 }.changes());
        assert_eq!(open.hold(), Hold::Person);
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
