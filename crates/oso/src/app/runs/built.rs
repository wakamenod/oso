//! What `cargo build` or `cargo test --no-run` with `--message-format=json-render-diagnostics` wrote (ADR 0371): which programs it built,
//! told in lines of JSON between the lines for a person. And what a tool of Python's wrote last: where its Python is.
//!
//! Must not depend on: the editor, the file system, threads or processes.
//!
//! - The lines of JSON are left out of what is shown. Any other line goes on as it is.
//! - A program's path is only what cargo says: the caller looks at the file.
//! - Cargo writes one that it did not compile again too, and says that it is `fresh`.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The most programs kept of a build.
const MAX_BUILT: usize = 100;

/// What the lines of cargo's begin with that are for a program.
const MESSAGE: &str = "{\"reason\":\"";

/// Whose build it is that a debugging session made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum Builds {
    /// Cargo's, with this variable set to `true`. It tells what it built in lines of JSON.
    ByCargo(String),
    /// Go's, which is told where to put the program.
    ByGo,
    /// None: uv or Poetry makes the environment of a Python program ready, and the last line is its Python's path.
    OfTool,
}

/// A program that a build made, or found made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Built {
    pub name: String,
    pub path: PathBuf,
    /// Whether this build compiled it, so that it is of the files as they were during it.
    pub compiled: bool,
    /// Whether it is a program of tests, with the harness that runs them.
    pub tests: bool,
    /// The file that it begins in.
    pub from: PathBuf,
    /// The directory of its package.
    pub package: PathBuf,
}

/// The longest line taken for the path of a Python.
const MAX_PATH: usize = 4 * 1024;

/// Reads the output of one build.
#[derive(Debug)]
pub(in crate::app) enum Reader {
    /// Of cargo's, with what it built so far.
    Cargo(Vec<Built>),
    /// Of a tool of Python's, with the last line that is not empty.
    Tool(String),
}

impl Reader {
    /// What reads the output of the build that `builds` says, if it is read.
    pub(in crate::app) fn of(builds: &Builds) -> Option<Self> {
        match builds {
            Builds::ByCargo(_) => Some(Self::Cargo(Vec::new())),
            Builds::ByGo => None,
            Builds::OfTool => Some(Self::Tool(String::new())),
        }
    }

    /// Reads `text`, whole cleaned lines; those of them to show.
    pub(in crate::app) fn shown(&mut self, text: &str) -> String {
        (text.split_inclusive('\n'))
            .filter(|line| self.line(line.trim_end()))
            .collect()
    }

    /// Reads `line`; whether it is one to show.
    fn line(&mut self, line: &str) -> bool {
        let all = match self {
            Self::Cargo(all) => all,
            Self::Tool(last) => {
                if !line.is_empty() {
                    last.clear();
                    last.push_str(if line.len() <= MAX_PATH { line } else { "" });
                }
                return true;
            }
        };
        if !line.starts_with(MESSAGE) {
            return true;
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return true;
        };
        if message["reason"] == "compiler-artifact"
            && let Some(built) = built(&message)
            && all.len() < MAX_BUILT
        {
            all.push(built);
        }
        false
    }

    pub(in crate::app) fn finish(self) -> Vec<Built> {
        match self {
            Self::Cargo(all) => all,
            // Only a path from the top is one; whether it is a program is looked at by who takes it.
            Self::Tool(last) if Path::new(&last).is_absolute() => vec![Built {
                name: String::new(),
                path: last.into(),
                compiled: false,
                tests: false,
                from: PathBuf::new(),
                package: PathBuf::new(),
            }],
            Self::Tool(_) => Vec::new(),
        }
    }
}

/// The program that `message` tells of: none for a library, or for a build script, which no one asked for.
fn built(message: &Value) -> Option<Built> {
    let kinds = message["target"]["kind"].as_array()?;
    let tests = message["profile"]["test"] == true;
    if !tests && !(kinds.iter()).any(|kind| kind == "bin" || kind == "example") {
        return None;
    }
    Some(Built {
        name: message["target"]["name"].as_str()?.to_owned(),
        path: message["executable"].as_str()?.into(),
        // One that does not say so is not taken as compiled.
        compiled: message["fresh"] == false,
        tests,
        from: path_of(&message["target"]["src_path"]),
        package: (path_of(&message["manifest_path"]).parent())
            .map_or_else(PathBuf::new, Path::to_owned),
    })
}

/// The path that `said` is; an empty one if it is none.
fn path_of(said: &Value) -> PathBuf {
    said.as_str().map_or_else(PathBuf::new, PathBuf::from)
}

#[cfg(test)]
mod tests;
