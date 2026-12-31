//! What a project's runs left for the next one, carried over `oso-restart` (ADR 0361, step 8c): the commands that ran, where
//! the last one did, the test that ran last, and the test commands that the person saw and ran.
//!
//! Must not depend on: `app`; these are values. The app says what goes, never a command that a secret was yanked into, and
//! reads the rows as commands of oso's own.
//!
//! - **How a command runs goes with its text.** One from a project's file or for tests is a program and its words, which no
//!   shell reads and only a trusted project runs. An entry whose row does not read whole, or has a key that is not known
//!   here, is [`CarriedKind::Unread`], and the app drops it with its text: as text alone the person's shell would run it.
//! - The field guards nothing that agents may see, and an older reader ignores it, so that each command shows again before its
//!   first run. So it takes no version bump.
//! - It never refuses the restart: the projects that ran something longest ago are left out where there is no room, and what
//!   does not read.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// The most projects a state carries.
pub const MAX_ROOTS: usize = 64;
/// The most commands of a project, and the most of its commands that the person saw.
pub const MAX_COMMANDS: usize = 32;
/// The most bytes that all of them take in the state, which leaves room for what is added after.
const MAX_BYTES: usize = 128 * 1024;
const ROOM: usize = 64 * 1024;

/// The runs of the project, or the directory, at `root`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarriedRuns {
    pub root: PathBuf,
    /// Where the first of `commands` ran, if it was the last that ran here.
    pub directory: Option<PathBuf>,
    /// The newest first.
    pub commands: Vec<CarriedCommand>,
    /// The test command that ran last.
    pub test: Option<CarriedCommand>,
    /// The test commands that the person saw and ran.
    pub agreed: Vec<CarriedAgreed>,
    /// The builds of CMake's projects that the person took.
    pub builds: Vec<CarriedBuild>,
}

/// A build of the project in `below`, from the root, that the person took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarriedBuild {
    pub below: String,
    pub build: String,
    /// They took it among several.
    pub among: bool,
}

/// A command that ran.
#[derive(Clone, PartialEq, Eq)]
pub struct CarriedCommand {
    pub text: String,
    pub kind: CarriedKind,
}

/// Never the command, which the log must not hold.
impl std::fmt::Debug for CarriedCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CarriedCommand({} bytes)", self.text.len())
    }
}

/// How a command runs.
#[derive(Clone, PartialEq, Eq)]
pub enum CarriedKind {
    /// As the person typed it, by their shell.
    Typed,
    /// As a program and its words.
    Row(Box<CarriedRow>),
    /// It did not read: it must not run.
    Unread,
}

/// A program and its words, as the app spells them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CarriedRow {
    /// The file that offers it.
    pub file: String,
    /// The kind of program, and what names it.
    pub program: Vec<String>,
    pub words: Vec<String>,
    /// Where it runs, from the root.
    pub below: String,
    /// The tool whose tests it runs and what tells its output, if they are read.
    pub tests: Option<Vec<String>>,
    /// The one test that it runs.
    pub one: Option<String>,
    /// The person's own command that it is.
    pub own: Option<Vec<Vec<String>>>,
    /// The variable that makes cargo tell what it built.
    pub builds: Option<String>,
    /// The program that runs after it, in `build/`.
    pub then: Option<String>,
    /// The build whose tests run after it, if it is another: an older oso knows no such key and drops the row.
    pub tests_in: Option<String>,
}

/// A program for tests, and the person's own command if it is one.
#[derive(Clone, PartialEq, Eq)]
pub struct CarriedAgreed {
    pub program: Vec<String>,
    pub own: Option<Vec<Vec<String>>>,
}

impl std::fmt::Debug for CarriedAgreed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CarriedAgreed")
    }
}

/// Adds `runs`, the project that ran something last first, to the exported `state`, as many as there is room for.
pub fn add(state: &mut Value, runs: &[CarriedRuns]) {
    let taken = state.to_string().len() + ROOM;
    let mut left = super::MAX_STATE.saturating_sub(taken).min(MAX_BYTES);
    let mut entries = Vec::new();
    for entry in runs.iter().take(MAX_ROOTS).filter_map(entry) {
        // One more for the comma.
        let size = entry.to_string().len() + 1;
        if size > left {
            log::info!("the runs of some projects are left out of the restart's state");
            break;
        }
        left -= size;
        entries.push(entry);
    }
    if !entries.is_empty() {
        state["runs"] = Value::Array(entries);
    }
}

/// The entry of `runs`; `None` if a path of it is no text.
fn entry(runs: &CarriedRuns) -> Option<Value> {
    let mut entry = json!({ "root": runs.root.to_str()? });
    if let Some(directory) = &runs.directory {
        entry["directory"] = json!(directory.to_str()?);
    }
    let commands = runs.commands.iter().take(MAX_COMMANDS);
    entry["commands"] = commands.map(command).collect();
    if let Some(test) = &runs.test {
        entry["test"] = command(test);
    }
    let agreed = runs.agreed.iter().take(MAX_COMMANDS);
    entry["agreed"] = agreed
        .map(|agreed| {
            let mut value = json!({ "program": agreed.program });
            if let Some(own) = &agreed.own {
                value["own"] = json!(own);
            }
            value
        })
        .collect();
    if !runs.builds.is_empty() {
        let builds = runs.builds.iter().take(MAX_COMMANDS);
        entry["builds"] = builds
            .map(|of| json!({ "below": of.below, "build": of.build, "among": of.among }))
            .collect();
    }
    Some(entry)
}

fn command(command: &CarriedCommand) -> Value {
    let row = match &command.kind {
        CarriedKind::Typed => return json!({ "text": command.text }),
        CarriedKind::Row(row) => row_value(row),
        CarriedKind::Unread => Value::Null,
    };
    json!({ "text": command.text, "row": row })
}

fn row_value(row: &CarriedRow) -> Value {
    let mut value = json!({
        "file": row.file,
        "program": row.program,
        "words": row.words,
        "below": row.below,
    });
    let mut set = |key: &str, said: Option<Value>| {
        if let Some(said) = said {
            value[key] = said;
        }
    };
    set("tests", row.tests.as_ref().map(|tests| json!(tests)));
    set("one", row.one.as_ref().map(|one| json!(one)));
    set("own", row.own.as_ref().map(|own| json!(own)));
    set("builds", row.builds.as_ref().map(|builds| json!(builds)));
    set("then", row.then.as_ref().map(|then| json!(then)));
    set("tests_in", row.tests_in.as_ref().map(|build| json!(build)));
    value
}

/// The runs that `state` carries, at most [`MAX_ROOTS`]; none if it says none.
pub(super) fn parse(state: &Map<String, Value>) -> Vec<CarriedRuns> {
    let entries = state.get("runs").and_then(Value::as_array);
    let entries = entries.into_iter().flatten().take(MAX_ROOTS);
    entries
        .filter_map(|entry| parse_entry(entry.as_object()?))
        .collect()
}

fn parse_entry(entry: &Map<String, Value>) -> Option<CarriedRuns> {
    let path = |value: &Value| {
        let path = Path::new(value.as_str()?);
        path.is_absolute().then(|| path.to_path_buf())
    };
    let list = |name: &str| {
        let list = entry.get(name).and_then(Value::as_array);
        list.into_iter().flatten().take(MAX_COMMANDS)
    };
    Some(CarriedRuns {
        root: path(entry.get("root")?)?,
        directory: entry.get("directory").and_then(path),
        commands: list("commands").map(parse_command).collect(),
        test: entry.get("test").map(parse_command),
        agreed: list("agreed")
            .filter_map(|agreed| {
                let agreed = agreed.as_object()?;
                Some(CarriedAgreed {
                    program: strings(agreed.get("program")?)?,
                    own: optional(agreed, "own", lists)?,
                })
            })
            .collect(),
        builds: list("builds")
            .filter_map(|of| {
                Some(CarriedBuild {
                    below: text(of.get("below")?)?,
                    build: text(of.get("build")?)?,
                    among: of.get("among")?.as_bool()?,
                })
            })
            .collect(),
    })
}

/// The command that `entry` says, [`CarriedKind::Unread`] unless all of it reads.
fn parse_command(entry: &Value) -> CarriedCommand {
    let read = || {
        let entry = entry.as_object()?;
        let known = |key: &String| matches!(key.as_str(), "text" | "row");
        entry.keys().all(known).then_some(())?;
        Some(CarriedCommand {
            text: entry.get("text")?.as_str()?.to_owned(),
            kind: match entry.get("row") {
                None => CarriedKind::Typed,
                Some(row) => CarriedKind::Row(Box::new(parse_row(row.as_object()?)?)),
            },
        })
    };
    read().unwrap_or(CarriedCommand {
        text: String::new(),
        kind: CarriedKind::Unread,
    })
}

fn parse_row(row: &Map<String, Value>) -> Option<CarriedRow> {
    const KEYS: [&str; 10] = [
        "file", "program", "words", "below", "tests", "one", "own", "builds", "then", "tests_in",
    ];
    // What is not known here may say how it runs.
    (row.keys().all(|key| KEYS.contains(&key.as_str()))).then_some(())?;
    Some(CarriedRow {
        file: text(row.get("file")?)?,
        program: strings(row.get("program")?)?,
        words: strings(row.get("words")?)?,
        below: text(row.get("below")?)?,
        tests: optional(row, "tests", strings)?,
        one: optional(row, "one", text)?,
        own: optional(row, "own", lists)?,
        builds: optional(row, "builds", text)?,
        then: optional(row, "then", text)?,
        tests_in: optional(row, "tests_in", text)?,
    })
}

/// What `read` makes of `name` in `of`, which need not have it: `None` if it has one that does not read.
#[expect(
    clippy::option_option,
    reason = "a value that is not there is no fault, one that does not read is"
)]
fn optional<T>(
    of: &Map<String, Value>,
    name: &str,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<Option<T>> {
    match of.get(name) {
        None => Some(None),
        Some(value) => read(value).map(Some),
    }
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn strings(value: &Value) -> Option<Vec<String>> {
    value.as_array()?.iter().map(text).collect()
}

fn lists(value: &Value) -> Option<Vec<Vec<String>>> {
    value.as_array()?.iter().map(strings).collect()
}

#[cfg(test)]
mod tests;
