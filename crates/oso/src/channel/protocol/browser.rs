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
//! - `browser_read`: `{"page": 12, "view": "elements", "limit": 8192, "offset": 0}`, a view of
//!   an agent's page, its text, its accessibility tree, the elements one acts on or its outline,
//!   in a part of at most `limit` bytes from `offset`, a byte of the text or a row (ADR 0276).
//! - `browser_open`, `browser_click`, `browser_type` and `browser_scroll` take `view` and
//!   `limit` too: their reply then carries that read.
//! - `browser_close`: `{"page": 12}` closes an agent's page.
//! - `browser_click`: `{"page": 12, "ref": 5}` clicks the node the tree named `[ref=5]` (B6b).
//! - `browser_type`: `{"page": 12, "ref": 7, "text": "serde", "enter": true}` fills a field
//!   with `text`, then sends its form if `enter`, which is optional.
//! - `browser_fill`: `{"page": 12, "fields": [{"ref": 7, "text": "Ada"}, …], "click": 9}`
//!   fills 1 to 20 fields, all or none, then clicks `click` or, with `"enter": true`, sends the
//!   last field's form; neither is needed (ADR 0276, step 3).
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
    "browser_read",
    "browser_close",
    "browser_click",
    "browser_type",
    "browser_scroll",
    "browser_screenshot",
    "browser_fill",
];

/// The most characters an agent types into a field at once, as the script takes.
pub const MAX_TYPED_CHARS: usize = 4096;

/// The most fields `browser_fill` fills at once, and the most bytes of all their texts, within
/// the channel's line.
pub const MOST_FIELDS: usize = 20;
pub const MOST_FILLED_BYTES: usize = 16 << 10;

/// The longest address taken, in bytes, as the person's address prompt takes.
pub const MAX_ADDRESS: usize = 4096;

/// The most bytes of a read's part unless the call says more, the least it may say, and the
/// most (ADR 0276, Q7).
pub const DEFAULT_LIMIT: usize = 8 << 10;
pub const LEAST_LIMIT: usize = 1 << 10;
pub const MOST_LIMIT: usize = 64 << 10;

/// What a read gives of a page (ADR 0276).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Its text as it shows, links marked.
    Text,
    /// Its whole accessibility tree.
    Tree,
    /// The rows of its tree one acts on.
    Elements,
    /// Its headings and landmarks.
    Outline,
}

impl View {
    /// The view of its name.
    fn named(name: &str) -> Option<Self> {
        [Self::Text, Self::Tree, Self::Elements, Self::Outline]
            .into_iter()
            .find(|view| view.name() == name)
    }

    /// Its name, as a call says it and a reply's field is named.
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Tree => "tree",
            Self::Elements => "elements",
            Self::Outline => "outline",
        }
    }
}

/// The most characters of the words `find` looks for, or of the heading `section` names, and
/// the most words `find` takes (ADR 0276, step 4).
pub const MOST_FIND_CHARS: usize = 200;
pub const MOST_FIND_WORDS: usize = 8;

/// What a read gives: a view, the places that hold some words (`find`), or one section, from
/// a heading that holds some words to the next of its level (`section`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    View(View),
    Find(String),
    Section(String),
}

/// A read a call asks for: what it gives, and the most bytes of its part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub what: What,
    pub limit: usize,
}

/// A browser method's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// Opens `address` in a new agent's page, or in the agent's page `page`, and reads it as
    /// `read` asks.
    Open {
        address: String,
        page: Option<u64>,
        read: Option<Ask>,
    },
    /// Asks the person to open `address` in a page of their own.
    Show { address: String },
    /// Lists the agent's pages.
    Pages,
    /// A read of the agent's page `page`, from `offset`, as `next_offset` gives it.
    Read { page: u64, ask: Ask, offset: usize },
    /// Closes the agent's page `page`.
    Close { page: u64 },
    /// Clicks the node `reference` of the agent's page `page` (B6b), and reads it as `read`
    /// asks.
    Click {
        page: u64,
        reference: usize,
        read: Option<Ask>,
    },
    /// Fills the field `reference` with `text`, then sends its form if `enter`.
    Type {
        page: u64,
        reference: usize,
        text: String,
        enter: bool,
        read: Option<Ask>,
    },
    /// Fills each of `fields`, a node's reference and its text, only if every one can be, then
    /// clicks the node `click`, or sends the last field's form if `enter`.
    Fill {
        page: u64,
        fields: Vec<(usize, String)>,
        click: Option<usize>,
        enter: bool,
        read: Option<Ask>,
    },
    /// Brings the node `reference` into view, or with none scrolls the page, `down` or up.
    Scroll {
        page: u64,
        reference: Option<usize>,
        down: bool,
        read: Option<Ask>,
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
            Self::Read { .. } => "browser_read",
            Self::Close { .. } => "browser_close",
            Self::Click { .. } => "browser_click",
            Self::Type { .. } => "browser_type",
            Self::Fill { .. } => "browser_fill",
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
                | Self::Fill { .. }
                | Self::Scroll { .. }
        )
    }
}

/// The call `method` with `params`, if `method` is one of [`METHODS`].
pub fn parse(method: &str, params: &Map<String, Value>) -> Option<Result<Call, String>> {
    Some(match method {
        "browser_open" => only(
            params,
            method,
            &["address", "page", "view", "find", "section", "limit"],
        )
        .and_then(|()| {
            let address = address(params, method)?;
            let page = match params.get("page") {
                None | Some(Value::Null) => None,
                Some(_) => Some(page(params, method)?),
            };
            let read = ask(params, method)?;
            Ok(Call::Open {
                address,
                page,
                read,
            })
        }),
        "browser_show" => only(params, method, &["address"]).and_then(|()| {
            Ok(Call::Show {
                address: address(params, method)?,
            })
        }),
        "browser_pages" => only(params, method, &[]).map(|()| Call::Pages),
        "browser_read" => only(
            params,
            method,
            &["page", "view", "find", "section", "limit", "offset"],
        )
        .and_then(|()| {
            Ok(Call::Read {
                page: page(params, method)?,
                ask: ask(params, method)?.ok_or_else(|| {
                    format!("{method} needs \"view\" ({VIEWS}), \"find\" or \"section\"")
                })?,
                offset: offset(params, method)?,
            })
        }),
        "browser_close" => only(params, method, &["page"]).and_then(|()| {
            Ok(Call::Close {
                page: page(params, method)?,
            })
        }),
        "browser_click" => only(
            params,
            method,
            &["page", "ref", "view", "find", "section", "limit"],
        )
        .and_then(|()| {
            Ok(Call::Click {
                page: page(params, method)?,
                reference: reference(params, method)?.ok_or_else(|| {
                    format!("{method} needs \"ref\", a node's [ref=n] from a read")
                })?,
                read: ask(params, method)?,
            })
        }),
        "browser_type" => parse_type(params, method),
        "browser_fill" => parse_fill(params, method),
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
    only(
        params,
        method,
        &[
            "page", "ref", "text", "enter", "view", "find", "section", "limit",
        ],
    )
    .and_then(|()| {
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
                .ok_or_else(|| format!("{method} needs \"ref\", a field's [ref=n] from a read"))?,
            text,
            enter,
            read: ask(params, method)?,
        })
    })
}

/// The parameters of `browser_fill`: 1 to [`MOST_FIELDS`] fields, each `{"ref", "text"}` and
/// named once, their texts of at most [`MAX_TYPED_CHARS`] characters each and
/// [`MOST_FILLED_BYTES`] in all; at most one of `click` and `enter`.
fn parse_fill(params: &Map<String, Value>, method: &str) -> Result<Call, String> {
    only(
        params,
        method,
        &[
            "page", "fields", "click", "enter", "view", "find", "section", "limit",
        ],
    )?;
    let wrong = || {
        format!("{method} needs \"fields\", 1 to {MOST_FIELDS} of {{\"ref\": n, \"text\": \"…\"}}")
    };
    let listed = match params.get("fields") {
        Some(Value::Array(listed)) if (1..=MOST_FIELDS).contains(&listed.len()) => listed,
        _ => return Err(wrong()),
    };
    let mut fields: Vec<(usize, String)> = Vec::with_capacity(listed.len());
    for field in listed {
        let Value::Object(field) = field else {
            return Err(wrong());
        };
        only(field, method, &["ref", "text"])?;
        let reference = reference(field, method)?.ok_or_else(wrong)?;
        let text = match field.get("text") {
            Some(Value::String(text)) if text.chars().count() <= MAX_TYPED_CHARS => text.clone(),
            Some(Value::String(_)) => {
                return Err(format!(
                    "{method} types at most {MAX_TYPED_CHARS} characters in a field"
                ));
            }
            _ => return Err(wrong()),
        };
        if fields.iter().any(|(named, _)| *named == reference) {
            return Err(format!("{method} names each field once"));
        }
        fields.push((reference, text));
    }
    if fields.iter().map(|(_, text)| text.len()).sum::<usize>() > MOST_FILLED_BYTES {
        return Err(format!(
            "{method} types at most {MOST_FILLED_BYTES} bytes in all its fields"
        ));
    }
    let click = match params.get("click") {
        None | Some(Value::Null) => None,
        Some(click) => Some(
            (click.as_u64())
                .filter(|&n| n >= 1)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| format!("{method}'s \"click\" is a node's [ref=n] from a read"))?,
        ),
    };
    let enter = match params.get("enter") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(enter)) => *enter,
        Some(_) => return Err(format!("{method}'s \"enter\" must be true or false")),
    };
    if click.is_some() && enter {
        return Err(format!("{method} takes \"click\" or \"enter\", not both"));
    }
    Ok(Call::Fill {
        page: page(params, method)?,
        fields,
        click,
        enter,
        read: ask(params, method)?,
    })
}

/// The parameters of `browser_scroll`.
fn parse_scroll(params: &Map<String, Value>, method: &str) -> Result<Call, String> {
    only(
        params,
        method,
        &[
            "page",
            "ref",
            "direction",
            "view",
            "find",
            "section",
            "limit",
        ],
    )
    .and_then(|()| {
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
            read: ask(params, method)?,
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
            .ok_or_else(|| format!("{method}'s \"ref\" is a number from a read's [ref=n]")),
    }
}

/// The views a read takes, as a refusal names them.
const VIEWS: &str = "\"text\", \"tree\", \"elements\" or \"outline\"";

/// The read `params` asks for by `view`, `find` or `section`, at most one of them, and
/// `limit`: `limit` alone is refused, as it limits nothing.
fn ask(params: &Map<String, Value>, method: &str) -> Result<Option<Ask>, String> {
    let view = match params.get("view") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => {
            Some(View::named(name).ok_or_else(|| format!("{method}'s \"view\" is {VIEWS}"))?)
        }
        Some(_) => return Err(format!("{method}'s \"view\" is {VIEWS}")),
    };
    let find = words(params, method, "find")?;
    let section = words(params, method, "section")?;
    let limit = match params.get("limit") {
        None | Some(Value::Null) => None,
        Some(limit) => Some(
            limit
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| (LEAST_LIMIT..=MOST_LIMIT).contains(n))
                .ok_or_else(|| {
                    format!("{method}'s \"limit\" is from {LEAST_LIMIT} to {MOST_LIMIT} bytes")
                })?,
        ),
    };
    let what = match (view, find, section) {
        (Some(view), None, None) => What::View(view),
        (None, Some(find), None) => {
            if find.split_whitespace().count() > MOST_FIND_WORDS {
                return Err(format!(
                    "{method}'s \"find\" takes at most {MOST_FIND_WORDS} words"
                ));
            }
            What::Find(find)
        }
        (None, None, Some(section)) => What::Section(section),
        (None, None, None) if limit.is_none() => return Ok(None),
        (None, None, None) => {
            return Err(format!(
                "{method}'s \"limit\" goes with a \"view\", \"find\" or \"section\""
            ));
        }
        _ => {
            return Err(format!(
                "{method} takes one of \"view\", \"find\" and \"section\""
            ));
        }
    };
    Ok(Some(Ask {
        what,
        limit: limit.unwrap_or(DEFAULT_LIMIT),
    }))
}

/// The words `params` gives as `name`, `find`'s or `section`'s: some letters, at most
/// [`MOST_FIND_CHARS`] characters.
fn words(params: &Map<String, Value>, method: &str, name: &str) -> Result<Option<String>, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(words))
            if !words.trim().is_empty() && words.chars().count() <= MOST_FIND_CHARS =>
        {
            Ok(Some(words.clone()))
        }
        Some(_) => Err(format!(
            "{method}'s \"{name}\" is some words, at most {MOST_FIND_CHARS} characters"
        )),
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

    use super::{
        Ask, Call, DEFAULT_LIMIT, Hold, MAX_ADDRESS, MAX_TYPED_CHARS, METHODS, MOST_FIELDS,
        MOST_FILLED_BYTES, MOST_FIND_CHARS, MOST_FIND_WORDS, MOST_LIMIT, View, What, parse,
    };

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
            call(
                "browser_read",
                json!({"page": 3, "view": "elements", "limit": 2048, "offset": 10}),
            ),
            call("browser_close", json!({"page": 3})),
            call(
                "browser_click",
                json!({"page": 3, "ref": 5, "view": "outline"}),
            ),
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
                    page: Some(3),
                    read: None,
                }),
                Ok(Call::Show {
                    address: "https://docs.rs/".into()
                }),
                Ok(Call::Pages),
                Ok(Call::Read {
                    page: 3,
                    ask: Ask {
                        what: What::View(View::Elements),
                        limit: 2048
                    },
                    offset: 10
                }),
                Ok(Call::Close { page: 3 }),
                Ok(Call::Click {
                    page: 3,
                    reference: 5,
                    read: Some(Ask {
                        what: What::View(View::Outline),
                        limit: DEFAULT_LIMIT
                    }),
                }),
                Ok(Call::Type {
                    page: 3,
                    reference: 7,
                    text: "serde".into(),
                    enter: true,
                    read: None,
                }),
                Ok(Call::Scroll {
                    page: 3,
                    reference: None,
                    down: false,
                    read: None,
                }),
                Ok(Call::Screenshot { page: 3 }),
            ]
        );
        for (call, method) in calls.iter().zip(METHODS) {
            assert_eq!(call.as_ref().map(Call::method), Ok(method));
        }
        assert!(parse("browser_script", &Map::new()).is_none());
    }

    #[test]
    fn a_read_is_asked_by_its_view_and_one_tool_reads() {
        assert_eq!(
            call(
                "browser_open",
                json!({"address": "https://docs.rs/", "view": "text", "limit": 65536})
            ),
            Ok(Call::Open {
                address: "https://docs.rs/".into(),
                page: None,
                read: Some(Ask {
                    what: What::View(View::Text),
                    limit: MOST_LIMIT
                }),
            })
        );
        assert_eq!(
            call("browser_scroll", json!({"page": 3, "ref": 9})),
            Ok(Call::Scroll {
                page: 3,
                reference: Some(9),
                down: true,
                read: None,
            })
        );
        // ADR 0276, Q5: browser_read took their place.
        assert!(parse("browser_text", &Map::new()).is_none());
        assert!(parse("browser_tree", &Map::new()).is_none());
    }

    #[test]
    fn a_read_finds_words_or_one_section_in_place_of_a_view() {
        assert_eq!(
            call("browser_read", json!({"page": 2, "find": "total price"})),
            Ok(Call::Read {
                page: 2,
                ask: Ask {
                    what: What::Find("total price".into()),
                    limit: DEFAULT_LIMIT
                },
                offset: 0,
            })
        );
        assert_eq!(
            call(
                "browser_click",
                json!({"page": 2, "ref": 4, "section": "Pricing", "limit": 1024})
            ),
            Ok(Call::Click {
                page: 2,
                reference: 4,
                read: Some(Ask {
                    what: What::Section("Pricing".into()),
                    limit: 1024
                }),
            })
        );
        let refused = [
            json!({"page": 2, "find": "a", "view": "text"}),
            json!({"page": 2, "find": "a", "section": "b"}),
            json!({"page": 2, "find": "   "}),
            json!({"page": 2, "find": 3}),
            json!({"page": 2, "section": "x".repeat(MOST_FIND_CHARS + 1)}),
            json!({"page": 2, "find": "w ".repeat(MOST_FIND_WORDS + 1)}),
            json!({"page": 2, "limit": 1024}),
        ];
        for params in refused {
            assert!(call("browser_read", params.clone()).is_err(), "{params}");
        }
        assert!(call("browser_read", json!({"page": 2})).is_err());
        assert!(
            call(
                "browser_read",
                json!({"page": 2, "find": "w ".repeat(MOST_FIND_WORDS)})
            )
            .is_ok()
        );
    }

    #[test]
    fn a_fill_reads_its_fields_and_then_a_click_or_enter() {
        let fill = call(
            "browser_fill",
            json!({
                "page": 3,
                "fields": [{"ref": 7, "text": "Ada"}, {"ref": 8, "text": ""}],
                "click": 9,
                "view": "outline",
            }),
        );
        assert_eq!(
            fill,
            Ok(Call::Fill {
                page: 3,
                fields: vec![(7, "Ada".into()), (8, String::new())],
                click: Some(9),
                enter: false,
                read: Some(Ask {
                    what: What::View(View::Outline),
                    limit: DEFAULT_LIMIT
                }),
            })
        );
        assert_eq!(fill.as_ref().map(Call::method), Ok(METHODS[9]));
        assert!(fill.unwrap().changes());
        assert!(matches!(
            call(
                "browser_fill",
                json!({"page": 3, "fields": [{"ref": 7, "text": "Ada"}], "find": "total"}),
            ),
            Ok(Call::Fill {
                read: Some(Ask {
                    what: What::Find(_),
                    ..
                }),
                ..
            })
        ));
        let enter = call(
            "browser_fill",
            json!({"page": 3, "fields": [{"ref": 7, "text": "Ada"}], "enter": true}),
        );
        assert!(matches!(
            enter,
            Ok(Call::Fill {
                enter: true,
                click: None,
                ..
            })
        ));
        let most: Vec<Value> = (1..=MOST_FIELDS)
            .map(|n| json!({"ref": n, "text": "x".repeat(MOST_FILLED_BYTES / MOST_FIELDS)}))
            .collect();
        assert!(call("browser_fill", json!({"page": 3, "fields": most})).is_ok());
        let field = |text: String| json!({"ref": 1, "text": text});
        for value in [
            json!({"page": 3}),
            json!({"page": 3, "fields": []}),
            json!({"page": 3, "fields": (0..=MOST_FIELDS).map(|n| json!({"ref": n + 1, "text": ""})).collect::<Vec<_>>()}),
            json!({"page": 3, "fields": [{"ref": 1}]}),
            json!({"page": 3, "fields": [{"ref": 0, "text": ""}]}),
            json!({"page": 3, "fields": [{"ref": 1, "text": "", "value": "x"}]}),
            json!({"page": 3, "fields": [field("x".repeat(MAX_TYPED_CHARS + 1))]}),
            json!({"page": 3, "fields": [{"ref": 1, "text": "a"}, {"ref": 1, "text": "b"}]}),
            json!({"page": 3, "fields": [field(String::new())], "click": 2, "enter": true}),
            json!({"page": 3, "fields": [field(String::new())], "click": 0}),
            json!({"page": 3, "fields": [field(String::new())], "enter": "yes"}),
            json!({"page": 3, "fields": [field(String::new())], "limit": 2048}),
            json!({"page": 3, "fields": "x"}),
        ] {
            assert!(call("browser_fill", value.clone()).is_err(), "{value}");
        }
        // All the texts, past the most bytes, are refused though each is short enough.
        let many: Vec<Value> = (1..=5)
            .map(|n| json!({"ref": n, "text": "x".repeat(MAX_TYPED_CHARS)}))
            .collect();
        assert!(call("browser_fill", json!({"page": 3, "fields": many})).is_err());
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
            ("browser_read", json!({"page": 1})),
            ("browser_read", json!({"page": -1, "view": "text"})),
            (
                "browser_read",
                json!({"page": 1, "view": "tree", "offset": -1}),
            ),
            ("browser_read", json!({"page": 1, "view": "html"})),
            (
                "browser_read",
                json!({"page": 1, "view": "text", "limit": 100}),
            ),
            (
                "browser_read",
                json!({"page": 1, "view": "text", "limit": 70000}),
            ),
            ("browser_click", json!({"page": 1, "ref": 2, "limit": 2048})),
            ("browser_click", json!({"page": 1, "ref": 2, "view": 3})),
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
            read: None,
        };
        assert!(open.changes());
        assert!(Call::Close { page: 1 }.changes());
        assert!(
            Call::Click {
                page: 1,
                reference: 1,
                read: None,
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
        let ask = Ask {
            what: What::View(View::Text),
            limit: DEFAULT_LIMIT,
        };
        for reads in [
            Call::Pages,
            Call::Read {
                page: 1,
                ask,
                offset: 0,
            },
        ] {
            assert!(!reads.changes(), "{reads:?}");
        }
    }
}
