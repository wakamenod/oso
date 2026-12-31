//! The agent channel's methods (ADR 0085), over the JSON Lines framing in `wire`. There are
//! only these, and none of the dev socket's; and the permission modes oso gives a native
//! session's `claude`, which no method carries (`mode`).
//!
//! Must not depend on: sockets, threads or editor state; it only parses requests.
//!
//! - `version`: the channel's protocol, which a client asks first. `{"session": ID}` names the
//!   hosted session whose bridge asks, which the channel believes only as ADR 0121 has it.
//! - `state`: what the editor may show an agent; `{"buffer_offset": 100}` lists the buffers
//!   from the 101st.
//! - `commands`: the commands an agent may run, with their reach.
//! - `run`: `{"name": "forward-word", "arg": 3, "reach": "look"}` runs a `Look` or `Change`
//!   command; `arg` is optional, a count or a number, or text for a command that reads text,
//!   and `reach` must be the command's.
//! - `cancel`: closes a question the channel caused.
//! - `open`: `{"path": "/abs/notes.md", "line": 40}` visits a file that exists, shown once it
//!   is judged ordinary; `line` is optional.
//! - `text`: `{"buffer": 3, "start_row": 0, "rows": 200}` gives whole rows of a buffer, or
//!   `{"region": true}` the selected window's region.
//! - `diagnostics`: `{"buffer": 3, "project": true}` gives the language servers' diagnostics
//!   of a buffer, the selected one by default, or of its whole project (ADR 0138, step 11).
//! - `outline`: `{"path": "/abs/main.rs"}` gives the definitions of a file as text, read from
//!   disk, whether a buffer holds it or not (ADR 0350).
//! - `picture`: `{"window": 2}` gives a PNG of the window as the person sees it, all but the
//!   windows the agent may read painted over, or of one window alone (ADR 0259). The dev
//!   socket's `screenshot` is not this.
//! - `screen`: no parameters. Gives oso's frame as text: each window where it is, with its rows
//!   as drawn, its point, its region and its modeline, or its kind alone where the agent may not
//!   read it; the echo area, the prompts and the floats, as `state` tells them (ADR 0294).
//! - The session methods, one for each session tool (ADR 0121), in [`sessions`].
//! - The browser methods, one for each browser tool (ADR 0206, B6a), in [`browser`].
//! - `device_look`: `{"what": "both"}` looks at the simulator the person lent (ADR 0357), in
//!   [`device`]; `device_act`, which acts on it if they lent it for that; and `device_ask`, which asks them
//!   for one (ADR 0382).
//! - `permission`: a native session's bridge asks the person about a call (ADR 0165, step 2), in
//!   [`permission`]. Only the sessions' socket answers it; the agent channel refuses it.
//! - `move_wait`: no parameters. Held up to [`MOVE_WAIT_WITHIN`] and answered only for the
//!   bridge of a session that moves into a space, once its turn ended (ADR 0151, step 2). No
//!   tool names it.
//! - The permission modes oso ever gives a native session's `claude` are [`mode`]'s (ADR 0165,
//!   part 3b): no method sets one.

use std::path::PathBuf;

use oso_core::buffer::Buffer;
use oso_core::command::Reach;
use serde_json::{Map, Value};

use super::wire::{self, BadRequest};

/// The channel's protocol version. Bump it on incompatible changes.
pub const PROTOCOL_VERSION: u32 = 2;

/// The longest command name `run` takes, in bytes.
const MAX_COMMAND_NAME: usize = 256;

/// The longest text `run` passes on, in bytes (ADR 0085).
pub const MAX_TEXT_ARG: usize = 64 * 1024;

/// The longest path `open` takes, in bytes.
pub const MAX_PATH: usize = 4096;

/// The longest session id `version` takes, in bytes: a UUID's text is 36.
pub const MAX_SESSION: usize = 64;

/// The rows `text` gives when not asked for a number, and the most it gives.
pub const DEFAULT_ROWS: usize = 200;
pub const MAX_ROWS: usize = 2000;

/// The methods, and the ones the dev socket has, which the channel must never answer. A
/// unit test checks that no name is in both.
#[cfg(test)]
pub const METHODS: [&str; 16] = [
    "version",
    "state",
    "commands",
    "run",
    "cancel",
    "open",
    "text",
    "diagnostics",
    "outline",
    "picture",
    "screen",
    "move_wait",
    "permission",
    device::LOOK,
    device::ACT,
    device::ASK,
];

pub mod browser;
pub mod device;
pub mod mode;
pub mod permission;
pub mod sessions;

/// A parsed request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Echoed in the response.
    pub id: Value,
    pub method: Method,
}

/// What a request asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    /// The protocol version, which needs no UI, and the session a hosted session's bridge
    /// claims, as the bridge gave it (ADR 0121). `early`: the bridge connects before any call
    /// needs it, so a claim that is not believed is refused at once rather than asked about.
    Version {
        session: Option<String>,
        early: bool,
    },
    /// Work for the UI thread.
    Ui(Op),
}

/// What the UI thread answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    State {
        buffer_offset: usize,
    },
    Commands,
    Run {
        name: String,
        arg: Option<Arg>,
        reach: Reach,
    },
    Cancel,
    Open {
        path: PathBuf,
        line: Option<usize>,
    },
    Text(TextOf),
    /// The language servers' diagnostics of a buffer or its project (ADR 0138, step 11).
    Diagnostics(DiagnosticsOf),
    /// The definitions of the file at this path (ADR 0350).
    Outline {
        path: PathBuf,
    },
    /// A picture of the window, or of the tiled window of this id alone (ADR 0259).
    Picture {
        window: Option<u64>,
    },
    /// The frame as text (ADR 0294).
    Screen,
    /// A session tool's call (ADR 0121).
    Session(sessions::Call),
    /// A browser tool's call (ADR 0206, B6a).
    Browser(browser::Call),
    /// A look at the simulator the person lent (ADR 0357, step 7).
    DeviceLook(device::What),
    /// An act on the simulator the person lent to act on (ADR 0357, step 8).
    DeviceAct(device::Act),
    /// An ask for a simulator, which the person answers (ADR 0382): the one it names, if any.
    DeviceAsk(Option<String>),
    /// The bridge of a session that moves into a space waits for its turn to end (ADR 0151,
    /// step 2): the reply names the process the bridge stops, if its own parent. No tool calls
    /// it: the bridge does, after the reply to its `move_to_space`.
    MoveWait,
    /// A native session's bridge asks the person about a call (ADR 0165, step 2). Held until
    /// the person answers or the bridge goes.
    Permission(permission::Call),
}

#[cfg(target_os = "macos")]
impl Op {
    /// Whether it is about a device lent to who asks, or to be.
    pub fn is_of_device(&self) -> bool {
        matches!(
            self,
            Self::DeviceLook(_) | Self::DeviceAct(_) | Self::DeviceAsk(_)
        )
    }
}

/// How long the server holds `move_wait`: the app answers it by the wait's 120 s.
pub const MOVE_WAIT_WITHIN: std::time::Duration = std::time::Duration::from_secs(130);

/// How long an `outline` may take, its wait among other agents' included (ADR 0350).
pub const OUTLINE_WITHIN: std::time::Duration = std::time::Duration::from_secs(8);
/// What the agent is told of one that took longer.
pub const NO_OUTLINE: &str = "no outline within 8 s; try again in a moment";

/// What `text` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOf {
    /// Whole rows of a buffer, by id: its lines, what a fold hides included (ADR 0229).
    Rows {
        buffer: u64,
        start_row: usize,
        rows: usize,
    },
    /// The selected window's region.
    Region,
}

/// What `diagnostics` reads: the buffer `buffer`, the selected one if `None`, or with
/// `project`, its whole project's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiagnosticsOf {
    pub buffer: Option<u64>,
    pub project: bool,
}

/// An argument given with `run`. Its `Debug` gives a text's length only.
#[derive(Clone, PartialEq, Eq)]
pub enum Arg {
    Count(isize),
    Text(String),
}

impl std::fmt::Debug for Arg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Count(n) => write!(f, "Count({n})"),
            Self::Text(text) => write!(f, "Text({} bytes)", text.len()),
        }
    }
}

/// Parses one request line.
pub fn parse(line: &str) -> Result<Request, BadRequest> {
    let parts = wire::envelope(line)?;
    let id = parts.id.clone();
    let bad = |message: String| BadRequest::new(&id, message);
    let none = |params: &Map<String, Value>| match params.keys().next() {
        Some(name) => Err(bad(format!(
            "{} takes no parameter {:?}",
            parts.method,
            short(name)
        ))),
        None => Ok(()),
    };
    let method = match parts.method.as_str() {
        "version" => {
            let (session, early) = parse_version(&parts.params).map_err(bad)?;
            Method::Version { session, early }
        }
        "state" => Method::Ui(parse_state(&parts.params).map_err(bad)?),
        "commands" => none(&parts.params).map(|()| Method::Ui(Op::Commands))?,
        "cancel" => none(&parts.params).map(|()| Method::Ui(Op::Cancel))?,
        "screen" => none(&parts.params).map(|()| Method::Ui(Op::Screen))?,
        "move_wait" => none(&parts.params).map(|()| Method::Ui(Op::MoveWait))?,
        "permission" => Method::Ui(Op::Permission(
            permission::parse(&parts.params).map_err(bad)?,
        )),
        "run" => Method::Ui(parse_run(&parts.params).map_err(bad)?),
        "open" => Method::Ui(parse_open(&parts.params).map_err(bad)?),
        "text" => Method::Ui(Op::Text(parse_text(&parts.params).map_err(bad)?)),
        "diagnostics" => Method::Ui(Op::Diagnostics(
            parse_diagnostics(&parts.params).map_err(bad)?,
        )),
        "outline" => Method::Ui(parse_outline(&parts.params).map_err(bad)?),
        "picture" => Method::Ui(parse_picture(&parts.params).map_err(bad)?),
        device::LOOK => Method::Ui(Op::DeviceLook(device::parse(&parts.params).map_err(bad)?)),
        device::ASK => Method::Ui(Op::DeviceAsk(
            device::parse_ask(&parts.params).map_err(bad)?,
        )),
        device::ACT => Method::Ui(Op::DeviceAct(
            device::parse_act(&parts.params).map_err(bad)?,
        )),
        other => match (
            sessions::parse(other, &parts.params),
            browser::parse(other, &parts.params),
        ) {
            (Some(call), _) => Method::Ui(Op::Session(call.map_err(bad)?)),
            (None, Some(call)) => Method::Ui(Op::Browser(call.map_err(bad)?)),
            (None, None) => return Err(parts.unknown()),
        },
    };
    Ok(Request { id, method })
}

/// The parameters of `version`: the session a bridge claims, if it claims one.
fn parse_version(params: &Map<String, Value>) -> Result<(Option<String>, bool), String> {
    if let Some(other) = (params.keys()).find(|name| !matches!(name.as_str(), "session" | "early"))
    {
        return Err(format!("version takes no parameter {:?}", short(other)));
    }
    let session = match params.get("session") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) if id.len() <= MAX_SESSION => Some(id.clone()),
        Some(_) => {
            return Err(format!(
                "version's \"session\" is a session's id of at most {MAX_SESSION} bytes"
            ));
        }
    };
    let early = match params.get("early") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(early)) => *early,
        Some(_) => return Err("version's \"early\" is true or false".into()),
    };
    Ok((session, early))
}

/// The parameters of `state`: where its list of buffers starts.
fn parse_state(params: &Map<String, Value>) -> Result<Op, String> {
    if let Some(other) = params.keys().find(|name| name.as_str() != "buffer_offset") {
        return Err(format!("state takes no parameter {:?}", short(other)));
    }
    let buffer_offset = match params.get("buffer_offset") {
        None | Some(Value::Null) => 0,
        Some(offset) => offset
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("state's \"buffer_offset\" must be a whole number")?,
    };
    Ok(Op::State { buffer_offset })
}

/// The parameters of `run`.
fn parse_run(params: &Map<String, Value>) -> Result<Op, String> {
    if let Some(other) = params
        .keys()
        .find(|name| !["name", "arg", "reach"].contains(&name.as_str()))
    {
        return Err(format!("run takes no parameter {:?}", short(other)));
    }
    let Some(Value::String(name)) = params.get("name") else {
        return Err("run needs a string parameter \"name\"".into());
    };
    if name.len() > MAX_COMMAND_NAME {
        return Err(format!(
            "a command name is at most {MAX_COMMAND_NAME} bytes"
        ));
    }
    let arg = match params.get("arg") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.len() > MAX_TEXT_ARG => {
            return Err(format!("run's text is at most {MAX_TEXT_ARG} bytes"));
        }
        Some(Value::String(text)) => Some(Arg::Text(text.clone())),
        Some(arg) => Some(Arg::Count(
            arg.as_i64()
                .and_then(|n| isize::try_from(n).ok())
                .ok_or("run's \"arg\" must be a whole number or text")?,
        )),
    };
    let reach = match params.get("reach").and_then(Value::as_str) {
        Some("look") => Reach::Look,
        Some("change") => Reach::Change,
        _ => return Err("run needs \"reach\": \"look\" or \"change\"".into()),
    };
    Ok(Op::Run {
        name: name.clone(),
        arg,
        reach,
    })
}

/// The parameters of `open`. The path must be absolute, so that nothing depends on where
/// the editor runs, and its name must not say it may hold secrets.
fn parse_open(params: &Map<String, Value>) -> Result<Op, String> {
    only(params, "open", &["path", "line"])?;
    let path = file_path(params, "open")?;
    let line = match params.get("line") {
        None | Some(Value::Null) => None,
        Some(line) => Some(
            line.as_u64()
                .filter(|&line| line >= 1)
                .and_then(|line| usize::try_from(line).ok())
                .ok_or("open's \"line\" must be a whole number of at least 1")?,
        ),
    };
    Ok(Op::Open { path, line })
}

/// The parameters of `outline`: a file's path, as `open` takes it.
fn parse_outline(params: &Map<String, Value>) -> Result<Op, String> {
    only(params, "outline", &["path"])?;
    file_path(params, "outline").map(|path| Op::Outline { path })
}

/// The `path` of `method`'s parameters: absolute, and with a name that does not say it may hold
/// secrets.
fn file_path(params: &Map<String, Value>, method: &str) -> Result<PathBuf, String> {
    let Some(Value::String(path)) = params.get("path") else {
        return Err(format!("{method} needs a string parameter \"path\""));
    };
    if path.len() > MAX_PATH {
        return Err(format!("a path is at most {MAX_PATH} bytes"));
    }
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(format!("{method} needs an absolute path"));
    }
    if Buffer::name_may_hold_secrets(&path) {
        return Err("the path's name says it may hold secrets; ask the person".into());
    }
    Ok(path)
}

/// The parameters of `picture`: the window, if one alone.
fn parse_picture(params: &Map<String, Value>) -> Result<Op, String> {
    only(params, "picture", &["window"])?;
    let window = match params.get("window") {
        None | Some(Value::Null) => None,
        Some(window) => Some(
            window
                .as_u64()
                .ok_or("picture's \"window\" must be a window's id from state")?,
        ),
    };
    Ok(Op::Picture { window })
}

/// The parameters of `text`.
fn parse_text(params: &Map<String, Value>) -> Result<TextOf, String> {
    only(params, "text", &["buffer", "start_row", "rows", "region"])?;
    if params.get("region") == Some(&Value::Bool(true)) {
        if params.len() > 1 {
            return Err("text with \"region\" takes nothing else".into());
        }
        return Ok(TextOf::Region);
    }
    let size = |name: &str, default: Option<usize>| match params.get(name) {
        None if default.is_some() => Ok(default.unwrap_or_default()),
        Some(value) => value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(format!("text's {name:?} must be a whole number")),
        None => Err(format!(
            "text needs a parameter {name:?}, or \"region\": true"
        )),
    };
    let rows = size("rows", Some(DEFAULT_ROWS))?;
    if rows > MAX_ROWS {
        return Err(format!("text gives at most {MAX_ROWS} rows"));
    }
    Ok(TextOf::Rows {
        buffer: size("buffer", None)? as u64,
        start_row: size("start_row", Some(0))?,
        rows,
    })
}

/// The parameters of `diagnostics`: a buffer's id, and whether its whole project's.
fn parse_diagnostics(params: &Map<String, Value>) -> Result<DiagnosticsOf, String> {
    only(params, "diagnostics", &["buffer", "project"])?;
    let buffer = match params.get("buffer") {
        None | Some(Value::Null) => None,
        Some(id) => Some(
            id.as_u64()
                .ok_or("diagnostics's \"buffer\" must be a buffer's id")?,
        ),
    };
    let project = match params.get("project") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(project)) => *project,
        Some(_) => return Err("diagnostics's \"project\" must be true or false".into()),
    };
    Ok(DiagnosticsOf { buffer, project })
}

/// Refuses a parameter of `method` other than `names`.
/// `params`' boolean `name`, false when not given.
fn flag(params: &Map<String, Value>, method: &str, name: &str) -> Result<bool, String> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(set)) => Ok(*set),
        Some(_) => Err(format!("{method}'s {name:?} must be true or false")),
    }
}

fn only(params: &Map<String, Value>, method: &str, names: &[&str]) -> Result<(), String> {
    match params.keys().find(|name| !names.contains(&name.as_str())) {
        Some(other) => Err(format!("{method} takes no parameter {:?}", short(other))),
        None => Ok(()),
    }
}

/// A parameter name a client sent, cut short to echo.
fn short(name: &str) -> String {
    name.chars().take(32).collect()
}

#[cfg(test)]
mod tests {
    use super::{
        Arg, DEFAULT_ROWS, DiagnosticsOf, MAX_ROWS, MAX_TEXT_ARG, METHODS, Method, Op, TextOf,
        parse,
    };
    use oso_core::command::Reach;
    use serde_json::Value;
    use serde_json::json;

    fn op(line: &str) -> Op {
        match parse(line).unwrap().method {
            Method::Ui(op) => op,
            Method::Version { .. } => panic!("version"),
        }
    }

    fn error(line: &str) -> String {
        parse(line).unwrap_err().message
    }

    #[test]
    fn diagnostics_take_a_buffer_and_a_project_and_nothing_else() {
        assert_eq!(
            op(r#"{"method": "diagnostics"}"#),
            Op::Diagnostics(DiagnosticsOf {
                buffer: None,
                project: false
            })
        );
        assert_eq!(
            op(r#"{"method": "diagnostics", "params": {"buffer": 3, "project": true}}"#),
            Op::Diagnostics(DiagnosticsOf {
                buffer: Some(3),
                project: true
            })
        );
        assert!(error(r#"{"method": "diagnostics", "params": {"x": 1}}"#).contains("no parameter"));
        assert!(
            error(r#"{"method": "diagnostics", "params": {"project": 1}}"#)
                .contains("true or false")
        );
        assert!(error(r#"{"method": "diagnostics", "params": {"buffer": "a"}}"#).contains("id"));
    }

    #[test]
    fn parses_each_method() {
        assert_eq!(
            parse(r#"{"id": 1, "method": "version"}"#).unwrap().method,
            Method::Version {
                session: None,
                early: false
            }
        );
        assert_eq!(
            parse(r#"{"method": "version", "params": {"session": "abc"}}"#)
                .unwrap()
                .method,
            Method::Version {
                session: Some("abc".into()),
                early: false
            }
        );
        assert_eq!(
            parse(r#"{"method": "version", "params": {"session": "abc", "early": true}}"#)
                .unwrap()
                .method,
            Method::Version {
                session: Some("abc".into()),
                early: true
            }
        );
        assert!(error(r#"{"method": "version", "params": {"early": "yes"}}"#).contains("early"));
        let long = "a".repeat(super::MAX_SESSION + 1);
        let line = format!(r#"{{"method": "version", "params": {{"session": "{long}"}}}}"#);
        assert!(error(&line).contains("at most"));
        assert!(error(r#"{"method": "version", "params": {"session": 3}}"#).contains("session"));
        assert!(error(r#"{"method": "version", "params": {"x": 3}}"#).contains("no parameter"));
        assert_eq!(
            parse(r#"{"id": 1, "method": "version"}"#).unwrap().id,
            json!(1)
        );
        assert_eq!(op(r#"{"method": "state"}"#), Op::State { buffer_offset: 0 });
        assert_eq!(
            op(r#"{"method": "state", "params": {"buffer_offset": 100}}"#),
            Op::State { buffer_offset: 100 }
        );
        assert_eq!(op(r#"{"method": "commands"}"#), Op::Commands);
        assert_eq!(op(r#"{"method": "cancel"}"#), Op::Cancel);
        assert_eq!(op(r#"{"method": "move_wait"}"#), Op::MoveWait);
        assert!(parse(r#"{"method": "move_wait", "params": {"pid": 1}}"#).is_err());
        assert_eq!(
            op(
                r#"{"method": "run", "params": {"name": "forward-word", "arg": -3, "reach": "look"}}"#
            ),
            Op::Run {
                name: "forward-word".into(),
                arg: Some(Arg::Count(-3)),
                reach: Reach::Look
            }
        );
        assert_eq!(
            op(r#"{"method": "run", "params": {"name": "undo", "reach": "change"}}"#),
            Op::Run {
                name: "undo".into(),
                arg: None,
                reach: Reach::Change
            }
        );
    }

    #[test]
    fn refuses_what_it_does_not_know() {
        assert!(error(r#"{"method": "run", "params": {"name": "undo"}}"#).contains("reach"));
        assert!(
            error(r#"{"method": "run", "params": {"name": "undo", "reach": "person"}}"#)
                .contains("reach")
        );
        assert!(error(r#"{"method": "run", "params": {"reach": "look"}}"#).contains("name"));
        assert!(
            error(r#"{"method": "run", "params": {"name": "a", "reach": "look", "arg": 1.5}}"#)
                .contains("whole number")
        );
        assert!(
            error(r#"{"method": "run", "params": {"name": "a", "reach": "look", "keys": "y"}}"#)
                .contains("no parameter")
        );
        let long =
            json!({ "method": "run", "params": { "name": "a".repeat(257), "reach": "look" } });
        assert!(error(&long.to_string()).contains("at most"));
        assert!(error(r#"{"method": "state", "params": {"x": 1}}"#).contains("no parameter"));
    }

    #[test]
    fn run_takes_text_up_to_its_limit_and_hides_it_in_debug() {
        let line = json!({ "method": "run", "params": { "name": "insert", "arg": "secret-ish", "reach": "change" } });
        let parsed = op(&line.to_string());
        assert_eq!(
            parsed,
            Op::Run {
                name: "insert".into(),
                arg: Some(Arg::Text("secret-ish".into())),
                reach: Reach::Change
            }
        );
        assert!(!format!("{parsed:?}").contains("secret-ish"));
        let long = json!({ "method": "run", "params": { "name": "insert", "arg": "a".repeat(MAX_TEXT_ARG + 1), "reach": "change" } });
        assert!(error(&long.to_string()).contains("at most"));
    }

    // Its paths are Unix ones, and the channel has no transport elsewhere yet (ADR 0032).
    #[cfg(unix)]
    #[test]
    fn open_takes_an_absolute_path_whose_name_is_ordinary() {
        let open = |params: Value| json!({ "method": "open", "params": params }).to_string();
        assert_eq!(
            op(&open(json!({ "path": "/tmp/notes.md", "line": 40 }))),
            Op::Open {
                path: "/tmp/notes.md".into(),
                line: Some(40)
            }
        );
        assert!(error(&open(json!({ "path": "notes.md" }))).contains("absolute"));
        assert!(error(&open(json!({ "path": "/home/a/.env" }))).contains("may hold secrets"));
        assert!(
            error(&open(json!({ "path": "/home/a/.ssh/config" }))).contains("may hold secrets")
        );
        assert!(error(&open(json!({ "path": "/a", "line": 0 }))).contains("at least 1"));
        let long = format!("/{}", "a".repeat(super::MAX_PATH));
        assert!(error(&open(json!({ "path": long }))).contains("at most"));
    }

    #[cfg(unix)]
    #[test]
    fn outline_takes_a_path_as_open_does_and_nothing_else() {
        let outline = |params: Value| json!({ "method": "outline", "params": params }).to_string();
        assert_eq!(
            op(&outline(json!({ "path": "/w/a.rs" }))),
            Op::Outline {
                path: "/w/a.rs".into()
            }
        );
        assert!(error(&outline(json!({}))).contains("\"path\""));
        assert_eq!(
            error(&outline(json!({ "path": "a.rs" }))),
            "outline needs an absolute path"
        );
        assert!(error(&outline(json!({ "path": "/w/.env" }))).contains("may hold secrets"));
        assert!(error(&outline(json!({ "path": "/a.rs", "line": 1 }))).contains("no parameter"));
    }

    #[test]
    fn text_gives_rows_of_a_buffer_or_the_region() {
        let text = |params: Value| json!({ "method": "text", "params": params }).to_string();
        assert_eq!(
            op(&text(json!({ "buffer": 3 }))),
            Op::Text(TextOf::Rows {
                buffer: 3,
                start_row: 0,
                rows: DEFAULT_ROWS
            })
        );
        assert_eq!(
            op(&text(json!({ "region": true }))),
            Op::Text(TextOf::Region)
        );
        assert!(error(&text(json!({}))).contains("\"buffer\""));
        assert!(error(&text(json!({ "buffer": 1, "rows": MAX_ROWS + 1 }))).contains("at most"));
        assert!(error(&text(json!({ "region": true, "buffer": 1 }))).contains("nothing else"));
    }

    #[test]
    fn picture_takes_a_window_or_nothing() {
        let picture = |params: Value| json!({ "method": "picture", "params": params }).to_string();
        assert_eq!(op(&picture(json!({}))), Op::Picture { window: None });
        assert_eq!(
            op(&picture(json!({ "window": null }))),
            Op::Picture { window: None }
        );
        assert_eq!(
            op(&picture(json!({ "window": 4 }))),
            Op::Picture { window: Some(4) }
        );
        assert!(error(&picture(json!({ "window": -1 }))).contains("window's id"));
        assert!(error(&picture(json!({ "window": "4" }))).contains("window's id"));
        assert!(error(&picture(json!({ "buffer": 1 }))).contains("no parameter"));
    }

    #[test]
    fn screen_takes_nothing() {
        assert_eq!(op(r#"{"method": "screen"}"#), Op::Screen);
        assert!(error(r#"{"method": "screen", "params": {"window": 1}}"#).contains("no parameter"));
    }

    /// The channel answers none of the dev socket's methods, whatever the build.
    #[test]
    fn no_dev_method_reaches_the_channel() {
        let dev = [
            "send-keys",
            "mouse",
            "wheel",
            "screenshot",
            "get-state",
            "get-text",
            "run-command",
            "show-buffer",
            "fold",
            "unfold",
            "check-handover",
            "export-state",
            "import-state",
            "exit",
            "take-timings",
            "open-file",
            "dev-panic",
            "dev-end-unasked",
            "ime",
            "clipboard",
        ];
        for method in dev {
            assert!(!METHODS.contains(&method), "{method}");
            assert!(!super::sessions::METHODS.contains(&method), "{method}");
            assert!(!super::browser::METHODS.contains(&method), "{method}");
            let message = error(&json!({ "method": method }).to_string());
            assert!(message.starts_with("unknown method"), "{method}: {message}");
        }
    }
}
