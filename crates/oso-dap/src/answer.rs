//! What an adapter tells (ADR 0371): the bodies of its answers and events, within the bounds.
//!
//! Must not depend on: `ask` or `message`, threads or processes; this reads values.
//!
//! - Text for a row is ready for it: cut, one line, with what no eye sees written out. A program's
//!   output is as it came.
//! - A line is a row, from 0; the protocol counts from 1.
//! - Whatever is missing or of another kind is said to be unknown, never guessed.

use std::path::{Path, PathBuf};

use oso_lsp::json::{array, uinteger};
use serde_json::Value;

use crate::limits::{
    EXPRESSION_BYTES_MAX, FILTERS_MAX, FRAMES_MAX, HIT_MAX, NAME_BYTES_MAX, PATH_BYTES_MAX,
    SCOPES_MAX, THREADS_MAX, TYPE_BYTES_MAX, VALUE_BYTES_MAX, VARIABLES_MAX, WORDS_BYTES_MAX,
    shown,
};

/// An answer with no list, no value or no place, where the protocol has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoList;

/// A language's exceptions, at which a program can stop where they are thrown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Throw {
    Cpp,
    ObjectiveC,
    Swift,
}

impl Throw {
    pub const ALL: [Self; 3] = [Self::Cpp, Self::ObjectiveC, Self::Swift];

    /// The filter by which `lldb-dap` is asked for it.
    pub const fn filter(self) -> &'static str {
        match self {
            Self::Cpp => "cpp_throw",
            Self::ObjectiveC => "objc_throw",
            Self::Swift => "swift_throw",
        }
    }

    /// What `lldb-dap` calls that filter, and says of a stop by it.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cpp => "C++ Throw",
            Self::ObjectiveC => "Objective-C Throw",
            Self::Swift => "Swift Throw",
        }
    }
}

/// How a Go program fails, which delve stops at by a filter of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoFailure {
    /// A panic that ends the program: none that it recovers from.
    Panic,
    /// An error of the runtime that nothing can recover from, as where every goroutine waits.
    Fatal,
}

impl GoFailure {
    pub const ALL: [Self; 2] = [Self::Panic, Self::Fatal];

    /// The filter by which delve is asked for it.
    pub const fn filter(self) -> &'static str {
        match self {
            Self::Panic => "unrecovered-panic",
            Self::Fatal => "runtime-fatal-throw",
        }
    }

    /// What delve says of a stop by it.
    pub const fn said(self) -> &'static str {
        match self {
            Self::Panic => "panic",
            Self::Fatal => "fatal error",
        }
    }
}

/// The filter by which debugpy is asked to stop a Python program at an exception that nothing catches.
pub const PYTHON_UNCAUGHT: &str = "uncaught";

/// The one at an exception that leaves the project's code for a library's, as the one that fails a test does.
pub const PYTHON_ESCAPES: &str = "userUnhandled";

/// What debugpy writes behind an exception's class, and behind a call's name, where the program stands at an exception
/// that leaves the project's code.
const PYTHON_NOTE: &str = "       (note: full exception trace is shown";
const PYTHON_STANDS: &str = " (Current frame)";

/// What an adapter said it can do, of what oso asks about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Able {
    /// It waits for `configurationDone`, which is sent only then.
    pub configuration_done: bool,
    /// It tells a stack in parts, and how long it is.
    pub stack_in_parts: bool,
    /// It can look at the value of a text and run nothing for it.
    pub looks: bool,
    /// It can stop at a breakpoint only if its condition holds.
    pub conditions: bool,
    /// It takes breakpoints on functions.
    pub functions: bool,
    /// It can stop where each of [`Throw::ALL`] is thrown.
    pub throws: [bool; Throw::ALL.len()],
    /// It can stop where a Go program fails, by each of [`GoFailure::ALL`].
    pub go_failures: bool,
    /// It can stop where a Python program raises an exception that nothing catches.
    pub python_uncaught: bool,
    /// It can stop at one that leaves the project's code.
    pub python_escapes: bool,
}

impl Able {
    /// Takes in `told`, the body of `initialize`'s answer, or the `capabilities` of the event that
    /// changes them: what it does not name stays as it was.
    pub fn take(&mut self, told: &Value) {
        for (field, name) in [
            (
                &mut self.configuration_done,
                "supportsConfigurationDoneRequest",
            ),
            (&mut self.stack_in_parts, "supportsDelayedStackTraceLoading"),
            (&mut self.looks, "supportsEvaluateForHovers"),
            (&mut self.conditions, "supportsConditionalBreakpoints"),
            (&mut self.functions, "supportsFunctionBreakpoints"),
        ] {
            if let Some(able) = told[name].as_bool() {
                *field = able;
            }
        }
        if let Some(offered) = told["exceptionBreakpointFilters"].as_array() {
            let offers = |filter: &str| {
                (offered.iter().take(FILTERS_MAX)).any(|one| one["filter"] == filter)
            };
            self.throws = Throw::ALL.map(|throw| offers(throw.filter()));
            self.go_failures = GoFailure::ALL.iter().all(|of| offers(of.filter()));
            self.python_uncaught = offers(PYTHON_UNCAUGHT);
            self.python_escapes = offers(PYTHON_ESCAPES);
        }
    }
}

/// What became of a breakpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    /// The adapter's number for it, by which an event tells of it later.
    pub id: Option<i64>,
    /// Whether the program can stop there.
    pub verified: bool,
    /// The row it is really on, if the adapter says one.
    pub row: Option<u32>,
    /// Why it is not placed, or what else there is to say.
    pub words: Option<String>,
}

/// What became of `asked` breakpoints, one each, in the order they were asked for. Any that the
/// answer does not tell of is not placed; any past them is dropped.
///
/// # Errors
///
/// [`NoList`].
pub fn placed(body: &Value, asked: usize) -> Result<Vec<Placed>, NoList> {
    let told = list(body, "breakpoints", asked)?;
    let mut placed: Vec<Placed> = told.iter().map(one_placed).collect();
    placed.resize_with(asked, Placed::default);
    Ok(placed)
}

fn one_placed(value: &Value) -> Placed {
    Placed {
        id: value["id"].as_i64(),
        verified: value["verified"].as_bool().unwrap_or(false),
        row: row(&value["line"]),
        words: words(&value["message"], WORDS_BYTES_MAX),
    }
}

/// A thread of the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    pub name: String,
}

/// The program's threads, at most [`THREADS_MAX`]. One with no number is left out.
///
/// # Errors
///
/// [`NoList`].
pub fn threads(body: &Value) -> Result<Vec<Thread>, NoList> {
    let threads = list(body, "threads", THREADS_MAX)?;
    Ok((threads.iter())
        .filter_map(|thread| {
            Some(Thread {
                id: thread["id"].as_i64()?,
                name: words(&thread["name"], NAME_BYTES_MAX).unwrap_or_default(),
            })
        })
        .collect())
}

/// A call on the stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    /// The file, as the adapter names it: an absolute path, not looked at. `None` where there is no
    /// file, as in a function without source.
    pub path: Option<PathBuf>,
    /// The row in that file.
    pub row: Option<u32>,
}

/// Part of a stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frames {
    /// From the innermost call out, at most [`FRAMES_MAX`].
    pub frames: Vec<Frame>,
    /// How many there are in all, if the adapter says so.
    pub total: Option<u32>,
}

/// A stack, or a part of it. A frame with no number is left out.
///
/// # Errors
///
/// [`NoList`].
pub fn frames(body: &Value) -> Result<Frames, NoList> {
    let frames = list(body, "stackFrames", FRAMES_MAX)?;
    Ok(Frames {
        frames: (frames.iter())
            .filter_map(|frame| {
                let path = path(&frame["source"]);
                Some(Frame {
                    id: frame["id"].as_i64()?,
                    name: words_before(&frame["name"], PYTHON_STANDS, NAME_BYTES_MAX)
                        .unwrap_or_default(),
                    row: path.as_ref().and_then(|_| row(&frame["line"])),
                    path,
                })
            })
            .collect(),
        total: uinteger(&body["totalFrames"]),
    })
}

/// The file a source is, unless its text is the adapter's to give, when its path names no file.
fn path(source: &Value) -> Option<PathBuf> {
    if source["sourceReference"]
        .as_i64()
        .is_some_and(|given| given != 0)
    {
        return None;
    }
    let path = source["path"].as_str()?;
    let read =
        path.len() <= PATH_BYTES_MAX && !path.contains('\0') && Path::new(path).is_absolute();
    read.then(|| PathBuf::from(path))
}

/// A group of a frame's variables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    /// What to ask for with its variables, `None` if it has none.
    pub holds: Option<i64>,
    /// Whether they are not to be asked for unless the person wants them.
    pub slow: bool,
}

/// A frame's scopes, at most [`SCOPES_MAX`].
///
/// # Errors
///
/// [`NoList`].
pub fn scopes(body: &Value) -> Result<Vec<Scope>, NoList> {
    let scopes = list(body, "scopes", SCOPES_MAX)?;
    Ok((scopes.iter())
        .map(|scope| Scope {
            name: words(&scope["name"], NAME_BYTES_MAX).unwrap_or_default(),
            holds: holds(scope),
            slow: scope["expensive"].as_bool().unwrap_or(false),
        })
        .collect())
}

/// A variable, or a part of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub kind: Option<String>,
    /// What to ask for with its parts, `None` if it has none.
    pub holds: Option<i64>,
    /// What to ask for the place with where it is declared, `None` if the adapter knows none. It holds as long as
    /// the program stands.
    pub declared: Option<i64>,
    /// The text by which it can be looked at in its call, `None` if the adapter gives none. It is the inner
    /// variable's where one name is declared twice.
    pub path: Option<String>,
}

/// The variables of a scope or the parts of a value, at most [`VARIABLES_MAX`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variables {
    pub variables: Vec<Variable>,
    /// Whether the answer held more, which were dropped.
    pub cut: bool,
}

/// Reads [`Variables`].
///
/// # Errors
///
/// [`NoList`].
pub fn variables(body: &Value) -> Result<Variables, NoList> {
    let told = list(body, "variables", VARIABLES_MAX)?;
    Ok(Variables {
        variables: (told.iter())
            .map(|variable| Variable {
                name: words(&variable["name"], NAME_BYTES_MAX).unwrap_or_default(),
                value: words(&variable["value"], VALUE_BYTES_MAX).unwrap_or_default(),
                kind: words(&variable["type"], TYPE_BYTES_MAX),
                holds: holds(variable),
                declared: reference(&variable["declarationLocationReference"]),
                path: whole(&variable["evaluateName"], EXPRESSION_BYTES_MAX),
            })
            .collect(),
        cut: body["variables"]
            .as_array()
            .is_some_and(|all| all.len() > told.len()),
    })
}

/// The value of the expression `name`.
///
/// # Errors
///
/// [`NoList`] if the answer has none.
pub fn evaluated(name: &str, body: &Value) -> Result<Variable, NoList> {
    if !body["result"].is_string() {
        return Err(NoList);
    }
    Ok(Variable {
        name: shown(name, NAME_BYTES_MAX),
        value: words(&body["result"], VALUE_BYTES_MAX).unwrap_or_default(),
        kind: words(&body["type"], TYPE_BYTES_MAX),
        holds: holds(body),
        declared: None,
        path: None,
    })
}

/// A line of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    /// From 0.
    pub row: u32,
}

/// Where a variable is declared.
///
/// # Errors
///
/// [`NoList`] if the answer names no line of a file.
pub fn place(body: &Value) -> Result<Place, NoList> {
    let path = path(&body["source"]).ok_or(NoList)?;
    let row = row(&body["line"]).ok_or(NoList)?;
    Ok(Place { path, row })
}

/// Something that happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The adapter takes breakpoints now.
    Initialized,
    /// The program stands.
    Stopped(Stopped),
    /// The program, or the thread, goes on.
    Continued { thread: Option<i64> },
    /// The program ended, with this code if it is known.
    Exited { code: Option<i64> },
    /// The debugging ended.
    Terminated,
    /// Text for the person, not cleaned.
    Output { kind: OutputKind, text: String },
    /// The program was started.
    Process { pid: Option<u32> },
    /// A breakpoint changed.
    Breakpoint(Placed),
    /// Capabilities changed: for [`Able::take`].
    Capabilities(Value),
    /// One that oso has no use for.
    Other,
}

/// Why the program stands, and which thread stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stopped {
    pub why: Why,
    /// The adapter's own words for it.
    pub words: Option<String>,
    /// The kind of stop as the adapter calls it, where it says that beside `words`.
    pub kind: Option<String>,
    pub thread: Option<i64>,
    /// The numbers of the breakpoints it stopped at, if the adapter says them, at most [`HIT_MAX`].
    pub hit: Vec<i64>,
}

/// Why the program stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Breakpoint,
    Step,
    Pause,
    /// By `^C`, or another `SIGINT`.
    Interrupt,
    Entry,
    /// A crash, or an exception that nothing catches.
    Exception,
    /// A panic: one of Rust's, which the session tells by the breakpoint, or one of Go's.
    Panic,
    /// An error of Go's runtime that ends the program.
    Fatal,
    /// An exception where it is thrown, as the person asked for.
    Thrown,
    /// An exception of Python's that nothing catches, or none of the project's code: [`Stopped::words`] is its class, and [`Stopped::kind`] its text.
    Uncaught,
    Other,
}

/// Whose text an output is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputKind {
    /// The program's standard output.
    Program,
    /// The program's error stream.
    ProgramErrors,
    /// The adapter's.
    Adapter,
    /// Not for the person: numbers the adapter keeps about itself.
    Telemetry,
}

/// What LLDB calls an exception and is none: the signal by which it pauses a program itself, and that of `^C`. It names the
/// signal beside it, and gives no text, which another adapter would have from the program.
fn by_signal(body: &Value) -> Option<Why> {
    match body["description"]
        .as_str()
        .filter(|_| body["text"].is_null())?
    {
        "signal SIGSTOP" => Some(Why::Pause),
        "signal SIGINT" => Some(Why::Interrupt),
        _ => None,
    }
}

/// Reads the event `name` with `body`.
pub fn event(name: &str, body: &Value) -> Event {
    match name {
        "initialized" => Event::Initialized,
        "stopped" => Event::Stopped(Stopped {
            why: match body["reason"].as_str() {
                Some("breakpoint" | "function breakpoint" | "data breakpoint") => Why::Breakpoint,
                Some("step") => Why::Step,
                Some("pause") => Why::Pause,
                Some("entry") => Why::Entry,
                Some("exception") => by_signal(body).unwrap_or(Why::Exception),
                _ => Why::Other,
            },
            words: words_before(&body["text"], PYTHON_NOTE, WORDS_BYTES_MAX)
                .or_else(|| words(&body["description"], WORDS_BYTES_MAX)),
            kind: words(&body["description"], WORDS_BYTES_MAX),
            thread: body["threadId"].as_i64(),
            hit: (body["hitBreakpointIds"].as_array().into_iter().flatten())
                .take(HIT_MAX)
                .filter_map(Value::as_i64)
                .collect(),
        }),
        "continued" => Event::Continued {
            // All of them go on unless it says that only one does.
            thread: body["threadId"]
                .as_i64()
                .filter(|_| body["allThreadsContinued"].as_bool() == Some(false)),
        },
        "exited" => Event::Exited {
            code: body["exitCode"].as_i64(),
        },
        "terminated" => Event::Terminated,
        "output" => Event::Output {
            kind: match body["category"].as_str() {
                Some("stdout") => OutputKind::Program,
                Some("stderr") => OutputKind::ProgramErrors,
                Some("telemetry") => OutputKind::Telemetry,
                _ => OutputKind::Adapter,
            },
            text: body["output"].as_str().unwrap_or_default().to_owned(),
        },
        "process" => Event::Process {
            // 0 and 1 are no program's, and what is no `pid_t` is none.
            pid: uinteger(&body["systemProcessId"]).filter(|pid| *pid > 1),
        },
        "breakpoint" => Event::Breakpoint(one_placed(&body["breakpoint"])),
        "capabilities" => Event::Capabilities(body["capabilities"].clone()),
        _ => Event::Other,
    }
}

fn list<'a>(body: &'a Value, name: &str, max: usize) -> Result<&'a [Value], NoList> {
    array(&body[name], max).ok_or(NoList)
}

/// The text `value` as it is, unless it is empty or longer than `max` bytes: a part of it would say something else.
fn whole(value: &Value, max: usize) -> Option<String> {
    let text = value.as_str()?;
    (!text.is_empty() && text.len() <= max).then(|| text.to_owned())
}

/// `value` as text for a row, `None` if it is no text or empty.
fn words(value: &Value, max: usize) -> Option<String> {
    let text = value.as_str().filter(|text| !text.is_empty())?;
    Some(shown(text, max))
}

/// As [`words`], without `note` and what follows it: an adapter's remark to its own person, which would push what
/// matters out of the row.
fn words_before(value: &Value, note: &str, max: usize) -> Option<String> {
    let text = value.as_str()?;
    let text = text.split_once(note).map_or(text, |(before, _)| before);
    (!text.is_empty()).then(|| shown(text, max))
}

fn row(line: &Value) -> Option<u32> {
    uinteger(line)?.checked_sub(1)
}

fn holds(value: &Value) -> Option<i64> {
    reference(&value["variablesReference"])
}

/// A number to ask for more with.
fn reference(value: &Value) -> Option<i64> {
    value.as_i64().filter(|of| *of > 0)
}

#[cfg(test)]
mod tests;
