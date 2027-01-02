//! What oso asks an adapter (ADR 0371): each request it may send, and no other.
//!
//! Must not depend on: `answer`, threads or processes; this builds values.
//!
//! - oso claims neither `runInTerminal` nor `startDebugging`, so an adapter may ask for neither.
//! - **An expression goes in two ways alone** ([`How`]): to be looked at, which runs nothing of the program,
//!   or to be worked out, which can. The protocol has others, in one of which LLDB takes the text as a
//!   command of its own, and none of them can be said here. A breakpoint's condition is one more expression
//!   ([`Breakpoint`]), which the adapter works out as the program passes.
//! - **Delve reads more into a text than LLDB does:** in a look too it calls a function of the program if the text
//!   says so, and one that begins with its own name is a command to it. So a Go program's texts are looked at
//!   before they go (`By::refuses`).
//! - **Debugpy works every text out as Python**, in a look too. So a look in a Python program is a way of names, fields
//!   and indexes (`python_way`) and nothing else. That can still run code of the program: a property, or how a class
//!   shows itself, as with every debugger of Python's (ADR 0371).
//! - Nothing else here changes the program or is a command for the debugger, but for the settings that
//!   [`Launch::lldb`] makes and the formatters that [`Launch::with_rust`] and [`Launch::with_objc_items`] load. A caller adds no other.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

mod python_way;

use crate::limits::{BREAKPOINTS_MAX, EXPRESSION_BYTES_MAX, FRAMES_MAX, VARIABLES_MAX};

/// A request.
#[derive(Clone, PartialEq)]
pub enum Ask {
    /// The first: who asks, and what oso can do.
    Initialize,
    /// Starts the program. Its answer may come only after [`Ask::ConfigurationDone`].
    Launch(Launch),
    /// All the breakpoints of a file, in place of those before.
    SetBreakpoints(FileBreakpoints),
    /// All the breakpoints on functions, by their names, in place of those before.
    SetFunctions(Vec<&'static str>),
    /// All the filters by which the program stops at an exception, in place of those before.
    SetExceptions(Vec<&'static str>),
    /// Every breakpoint was sent: the program may run.
    ConfigurationDone,
    Threads,
    /// Frames of a thread, from the one numbered `from`, at most [`FRAMES_MAX`].
    Frames {
        thread: i64,
        from: u32,
    },
    Scopes {
        frame: i64,
    },
    /// What a scope or a value holds, from the part numbered `from`, at most [`VARIABLES_MAX`]. An
    /// adapter that cannot give a part gives all, and the reading of its answer keeps the first.
    Variables {
        of: i64,
        from: u32,
    },
    /// Where a variable is declared, by the number that came with it ([`Variable::declared`]).
    ///
    /// [`Variable::declared`]: crate::answer::Variable::declared
    Locations {
        of: i64,
    },
    /// The value of `text` in the call `frame`.
    Evaluate {
        frame: i64,
        text: Expression,
        how: How,
    },
    Continue {
        thread: i64,
    },
    /// One line further, over calls.
    Next {
        thread: i64,
    },
    /// One line further, into a call.
    StepIn {
        thread: i64,
    },
    /// On until the function returns.
    StepOut {
        thread: i64,
    },
    Pause {
        thread: i64,
    },
    /// The end, of the program too.
    Disconnect,
}

/// What an adapter may do for the value of an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum How {
    /// It follows the way to a value that is there, and runs nothing of the program (ADR 0371).
    Look,
    /// It works the text out in the program: it can call its functions and change what it holds.
    WorkOut,
}

/// A text whose value is asked for: one line of at most [`EXPRESSION_BYTES_MAX`] bytes, with no control
/// character. It can hold a secret, so no `Debug` output has it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Expression(Arc<str>);

impl Expression {
    /// `text` without the blanks around it, `None` if it is no such text.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.trim();
        let good = !text.is_empty()
            && text.len() <= EXPRESSION_BYTES_MAX
            && !text.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'));
        good.then(|| Self(text.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Expression {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Expression({} bytes)", self.0.len())
    }
}

/// Whether `text` calls something as Go writes it, or turns a value into another type, which looks the same: with a
/// `(` after a name, a `]`, a `)` or a `}`, blanks between them or not. Delve names the parts of a value with others,
/// `(*cart).items` and `shape.(data)`. What stands in quotes is a key of a map. A comment can hide what stands before,
/// so a text with one counts as a call.
fn calls(text: &str) -> bool {
    let (mut quote, mut before) = (None, ' ');
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(_) if c == '\\' && quote != Some('`') => drop(chars.next()),
            Some(end) if c == end => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'' | '`') => quote = Some(c),
            None if c == '(' && (before.is_alphanumeric() || "_])}\"'`".contains(before)) => {
                return true;
            }
            None if before == '/' && matches!(c, '/' | '*') => return true,
            None => {}
        }
        if !c.is_whitespace() {
            before = c;
        }
    }
    false
}

/// A path that is not UTF-8, or not absolute, or that a command cannot hold: the file cannot be named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoSuchName;

/// Has LLDB show a value as its declared type.
const DECLARED_TYPES: &str = "settings set target.prefer-dynamic-value no-dynamic-values";

/// How a program is started, as its adapter wants it said.
#[derive(Clone, PartialEq)]
pub struct Launch(Value, By);

/// Which adapter a program is started by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    Lldb,
    Delve,
    Debugpy,
}

/// What Python runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PythonTarget<'a> {
    File(&'a Path),
    /// A module by its dotted name.
    Module(&'a str),
}

/// Said of a text that delve could run the program's code for, or take as a command of its own.
const RUNS: &str = "this debugger could run a function for it; look at names, fields and indexes";
const COMMAND: &str = "this debugger would take it as a command of its own";

impl By {
    /// Why `text` is not to go to this adapter in the way `how`, for a person; `None` if it may.
    pub(crate) fn refuses(self, text: &Expression, how: How) -> Option<&'static str> {
        match self {
            Self::Lldb => return None,
            Self::Debugpy => {
                let good = how == How::WorkOut || python_way::is_way(text.as_str());
                return (!good).then_some(RUNS);
            }
            Self::Delve => {}
        }
        let first = text.as_str().split(char::is_whitespace).next();
        match how {
            _ if first == Some("dlv") => Some(COMMAND),
            How::Look if first == Some("call") || calls(text.as_str()) => Some(RUNS),
            How::Look | How::WorkOut => None,
        }
    }
}

impl Launch {
    /// For `lldb-dap`: `program` with `args`, in the directory `cwd`. LLDB is told first, before there
    /// is a program: to take no script from a program's debug information, to download no debug
    /// information, and to show a value as its declared type. With its search for the real type, a look
    /// at another thread's variables left a program hanging (ADR 0371).
    ///
    /// # Errors
    ///
    /// [`NoSuchName`] if a path is not absolute UTF-8.
    pub fn lldb(program: &Path, args: &[String], cwd: &Path) -> Result<Self, NoSuchName> {
        Ok(Self(
            json!({
                "program": name(program)?,
                "args": args,
                "cwd": name(cwd)?,
                "stopOnEntry": false,
                "initCommands": [
                    "settings set target.load-script-from-symbol-file false",
                    "settings set symbols.auto-download off",
                    DECLARED_TYPES,
                ],
            }),
            By::Lldb,
        ))
    }

    /// For `dlv dap`: `program`, which is built already, with `args`, in the directory `cwd`. Delve builds
    /// nothing. The goroutines of Go's own runtime are left out of the threads.
    ///
    /// # Errors
    ///
    /// [`NoSuchName`] if a path is not absolute UTF-8.
    pub fn delve(program: &Path, args: &[String], cwd: &Path) -> Result<Self, NoSuchName> {
        let start = json!({
            "mode": "exec",
            "program": name(program)?,
            "args": args,
            "cwd": name(cwd)?,
            "stopOnEntry": false,
            "hideSystemGoroutines": true,
            "env": {},
        });
        Ok(Self(start, By::Delve))
    }

    /// For `debugpy-adapter`: `target` run by `python`, whose own words are `flags`, with `args`, in the directory
    /// `cwd`. What the program prints comes as messages. Programs that it starts run as ever, not debugged, as oso
    /// takes no further session. The program gets the adapter's environment, and by this message only what
    /// [`Self::with_variable`] adds.
    ///
    /// # Errors
    ///
    /// [`NoSuchName`] if a path is not absolute UTF-8.
    pub fn debugpy(
        (python, flags): (&Path, &[String]),
        target: PythonTarget<'_>,
        args: &[String],
        cwd: &Path,
    ) -> Result<Self, NoSuchName> {
        let mut start = json!({
            "python": [name(python)?],
            "pythonArgs": flags,
            "args": args,
            "cwd": name(cwd)?,
            "console": "internalConsole",
            "subProcess": false,
        });
        match target {
            PythonTarget::File(file) => start["program"] = json!(name(file)?),
            PythonTarget::Module(module) => start["module"] = json!(module),
        }
        Ok(Self(start, By::Debugpy))
    }

    pub(crate) fn by(&self) -> By {
        self.1
    }

    /// The same start, in which LLDB looks for the real type of each value, as it does by itself. That can
    /// leave the program hanging: only for a program that the person said it for (ADR 0371).
    #[must_use]
    pub fn with_real_types(mut self) -> Self {
        if let Some(Value::Array(commands)) = self.0.get_mut("initCommands") {
            commands.retain(|command| command != DECLARED_TYPES);
        }
        self
    }

    /// The same start by debugpy, in which `file` runs its launcher in place of the project's Python, and the program keeps the
    /// launcher's output: in a terminal it writes there and not by way of the adapter.
    ///
    /// # Errors
    ///
    /// If the path of `file` is not UTF-8.
    pub fn in_terminal(mut self, file: &Path) -> Result<Self, NoSuchName> {
        self.0["debugLauncherPython"] = json!(name(file)?);
        self.0["redirectOutput"] = json!(false);
        Ok(self)
    }

    /// The same start, whose program gets the variable `name` with `value` on top of the adapter's.
    #[must_use]
    pub fn with_variable(mut self, name: &str, value: &str) -> Self {
        let variable = json!(format!("{name}={value}"));
        if self.1 == By::Debugpy && self.0.get("env").is_none() {
            self.0["env"] = json!({});
        }
        match self.0.get_mut("env") {
            Some(Value::Array(set)) => set.push(variable),
            // Delve and debugpy want each by its name.
            Some(Value::Object(set)) => drop(set.insert(name.to_owned(), json!(value))),
            _ => self.0["env"] = json!([variable]),
        }
        self
    }

    /// The same start, in which LLDB also loads, after its settings and before the program, what shows Rust's
    /// values: the formatters in `etc`, a toolchain's `lib/rustlib/etc`, and then oso's own for enums, the
    /// file `enums`, which takes the place of theirs. Each is Python that LLDB runs.
    ///
    /// # Errors
    ///
    /// [`NoSuchName`] if a path is not absolute UTF-8, or holds what LLDB reads as more than a path.
    pub fn with_rust(mut self, etc: &Path, enums: &Path) -> Result<Self, NoSuchName> {
        let (etc, enums) = (quotable(etc)?, quotable(enums)?);
        if let Some(Value::Array(commands)) = self.0.get_mut("initCommands") {
            commands.extend([
                json!(format!("command script import \"{etc}/lldb_lookup.py\"")),
                json!(format!("command source -s 0 \"{etc}/lldb_commands\"")),
                json!(format!("command script import \"{enums}\"")),
            ]);
        }
        Ok(self)
    }

    /// The same start, in which LLDB also loads the file `items`, oso's own formatter for what the lists of Objective-C
    /// hold. It is Python that LLDB runs.
    ///
    /// # Errors
    ///
    /// As [`Launch::with_rust`].
    pub fn with_objc_items(mut self, items: &Path) -> Result<Self, NoSuchName> {
        let items = quotable(items)?;
        if let Some(Value::Array(commands)) = self.0.get_mut("initCommands") {
            commands.push(json!(format!("command script import \"{items}\"")));
        }
        Ok(self)
    }

    /// The program of this start, for a caller that starts it itself, halted. `None` if the adapter of this start is not known to
    /// attach to one: only LLDB's is.
    pub(crate) fn command(&self) -> Option<Command> {
        let words = |of: &Value| -> Option<Vec<String>> {
            let words = of.as_array()?.iter();
            words.map(|word| word.as_str().map(str::to_owned)).collect()
        };
        (self.1 == By::Lldb).then_some(())?;
        let env = self.0.get("env").map_or(Some(Vec::new()), words)?;
        Some(Command {
            program: self.0["program"].as_str()?.into(),
            args: words(&self.0["args"])?,
            cwd: self.0["cwd"].as_str()?.into(),
            env: (env.iter())
                .filter_map(|one| one.split_once('='))
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
        })
    }

    /// The same start, for the program that runs already as the process `number`: the adapter attaches to it, and is told
    /// nothing of its arguments, its directory or its variables.
    pub(crate) fn attached(mut self, number: u32) -> Self {
        if let Some(said) = self.0.as_object_mut() {
            for no_more in ["args", "cwd", "env"] {
                said.remove(no_more);
            }
            said.insert("pid".into(), json!(number));
        }
        self
    }
}

/// A program for a caller that starts it itself, halted before its first instruction.
#[derive(Clone, PartialEq, Eq)]
pub struct Command {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// The variables that it gets beside those that the caller gives any program.
    pub env: Vec<(String, String)>,
}

/// Without its arguments and the values of its variables, which can be secrets.
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("Command")
            .field("program", &self.program)
            .field("env", &names)
            .finish_non_exhaustive()
    }
}

/// A breakpoint, at the line `row` from 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Breakpoint {
    pub row: u32,
    /// What must hold for the program to stop there. The adapter works it out in the program at each pass,
    /// which can run the program's code. It never goes without its condition: an adapter that cannot stop by
    /// one is not asked for the breakpoint.
    pub condition: Option<Expression>,
}

/// The breakpoints of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileBreakpoints {
    path: String,
    points: Vec<Breakpoint>,
}

impl FileBreakpoints {
    /// The breakpoints `points` of the file `path`, in order of their rows; those past [`BREAKPOINTS_MAX`] are
    /// left out.
    ///
    /// # Errors
    ///
    /// [`NoSuchName`] if the path is not absolute UTF-8.
    pub fn new(path: &Path, points: &[Breakpoint]) -> Result<Self, NoSuchName> {
        Ok(Self {
            path: name(path)?.to_owned(),
            points: points[..points.len().min(BREAKPOINTS_MAX)].to_vec(),
        })
    }

    /// The file.
    pub fn path(&self) -> &Path {
        Path::new(&self.path)
    }

    /// The breakpoints, in the order in which an answer tells of them.
    pub fn points(&self) -> &[Breakpoint] {
        &self.points
    }

    /// The same without those that have a condition.
    pub(crate) fn unconditional(mut self) -> Self {
        self.points.retain(|point| point.condition.is_none());
        self
    }
}

fn source_breakpoint(point: &Breakpoint) -> Value {
    let mut said = json!({"line": u64::from(point.row) + 1});
    if let Some(condition) = &point.condition {
        said["condition"] = json!(condition.as_str());
    }
    said
}

fn name(path: &Path) -> Result<&str, NoSuchName> {
    let absolute = path.is_absolute().then_some(path).ok_or(NoSuchName)?;
    absolute.to_str().ok_or(NoSuchName)
}

/// A path that stands between double quotes in a command of LLDB's as it is. There a quote ends it, a
/// backslash changes what follows, and backquotes work an expression out.
fn quotable(path: &Path) -> Result<&str, NoSuchName> {
    let special = |c: char| matches!(c, '"' | '\\' | '`') || c.is_control();
    let name = name(path)?;
    (!name.contains(special)).then_some(name).ok_or(NoSuchName)
}

impl Ask {
    /// The request's name in the protocol.
    pub fn command(&self) -> &'static str {
        match self {
            Self::Initialize => "initialize",
            Self::Launch(launch) if launch.0.get("pid").is_some() => "attach",
            Self::Launch(_) => "launch",
            Self::SetBreakpoints(_) => "setBreakpoints",
            Self::SetFunctions(_) => "setFunctionBreakpoints",
            Self::SetExceptions(_) => "setExceptionBreakpoints",
            Self::ConfigurationDone => "configurationDone",
            Self::Threads => "threads",
            Self::Frames { .. } => "stackTrace",
            Self::Scopes { .. } => "scopes",
            Self::Variables { .. } => "variables",
            Self::Locations { .. } => "locations",
            Self::Evaluate { .. } => "evaluate",
            Self::Continue { .. } => "continue",
            Self::Next { .. } => "next",
            Self::StepIn { .. } => "stepIn",
            Self::StepOut { .. } => "stepOut",
            Self::Pause { .. } => "pause",
            Self::Disconnect => "disconnect",
        }
    }

    /// Whether the program goes on after it, so that every frame and variable known is of the past.
    pub const fn runs(&self) -> bool {
        matches!(
            self,
            Self::Continue { .. } | Self::Next { .. } | Self::StepIn { .. } | Self::StepOut { .. }
        )
    }

    /// The message with the number `seq`, not framed.
    pub fn body(&self, seq: i64) -> Vec<u8> {
        let mut message = json!({"seq": seq, "type": "request", "command": self.command()});
        if let Some(arguments) = self.arguments() {
            message["arguments"] = arguments;
        }
        message.to_string().into_bytes()
    }

    fn arguments(&self) -> Option<Value> {
        Some(match self {
            Self::Initialize => json!({
                "clientID": "oso",
                "clientName": "oso",
                "adapterID": "oso",
                "pathFormat": "path",
                "linesStartAt1": true,
                "columnsStartAt1": true,
                "supportsVariableType": true,
                "supportsVariablePaging": true,
                "supportsRunInTerminalRequest": false,
                "supportsStartDebuggingRequest": false,
            }),
            Self::Launch(launch) => launch.0.clone(),
            Self::SetBreakpoints(file) => json!({
                "source": {"path": file.path},
                "breakpoints": (file.points.iter()).map(source_breakpoint).collect::<Vec<_>>(),
            }),
            Self::SetFunctions(names) => {
                let points = names.iter().map(|name| json!({"name": name}));
                json!({"breakpoints": points.collect::<Vec<_>>()})
            }
            Self::SetExceptions(filters) => json!({"filters": filters}),
            Self::ConfigurationDone | Self::Threads => return None,
            Self::Frames { thread, from } => {
                json!({"threadId": thread, "startFrame": from, "levels": FRAMES_MAX})
            }
            Self::Scopes { frame } => json!({"frameId": frame}),
            Self::Variables { of, from } => {
                json!({"variablesReference": of, "start": from, "count": VARIABLES_MAX})
            }
            Self::Locations { of } => json!({"locationReference": of}),
            Self::Evaluate { frame, text, how } => {
                let context = match how {
                    How::Look => "hover",
                    How::WorkOut => "watch",
                };
                json!({"expression": text.as_str(), "frameId": frame, "context": context})
            }
            Self::Continue { thread }
            | Self::Next { thread }
            | Self::StepIn { thread }
            | Self::StepOut { thread }
            | Self::Pause { thread } => json!({"threadId": thread}),
            Self::Disconnect => json!({"restart": false, "terminateDebuggee": true}),
        })
    }
}

#[cfg(test)]
mod tests;
