//! What the command and oso say to each other on the edit socket (ADR 0394): one line of JSON with
//! the files, and one word back.
//!
//! Must not depend on: the socket, or where the files are.
//!
//! - A request is taken whole or not at all: one bad path, place or number refuses it.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::arguments::{MAX_FILES, Place};

/// The longest path taken, in bytes.
const MAX_PATH: usize = 4096;

/// A file to open: its absolute path, and the place in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    pub place: Option<Place>,
}

/// What oso answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Opened,
    /// The asker does not have the keyboard of a terminal of this oso's.
    NotYours,
    /// It sent nothing that is a request.
    NoRequest,
    /// Oso cannot take it now.
    Busy,
    /// The terminal is a session's, and the person did not just press a key there.
    TooLate,
    /// To one that waits, after `Opened`: the person is done with every file, each saved.
    Done,
    /// To one that waits, after `Opened`: the person gave up.
    GaveUp,
}

impl Answer {
    const ALL: [Self; 7] = [
        Self::Opened,
        Self::NotYours,
        Self::NoRequest,
        Self::Busy,
        Self::TooLate,
        Self::Done,
        Self::GaveUp,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::NotYours => "not-yours",
            Self::NoRequest => "no-request",
            Self::Busy => "busy",
            Self::TooLate => "too-late",
            Self::Done => "done",
            Self::GaveUp => "gave-up",
        }
    }

    pub fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|answer| answer.word() == word)
    }
}

/// What the command asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub files: Vec<File>,
    /// Whether the command's standard input is a terminal. It says this of itself, so it stops
    /// accidents, such as a session's hook that runs a command, and nobody who means harm.
    pub at_terminal: bool,
    /// Whether the command waits until the person is done with the files.
    pub waits: bool,
}

impl Request {
    /// The request on one line. A path that is no UTF-8 cannot be said: [`sayable`] tells.
    pub fn line(&self) -> String {
        let files: Vec<Value> = (self.files.iter())
            .map(|file| {
                let place = file.place.map(|place| json!([place.line, place.column]));
                json!({ "path": file.path.to_string_lossy(), "place": place })
            })
            .collect();
        json!({ "open": files, "terminal": self.at_terminal, "wait": self.waits }).to_string()
    }

    /// What `line` asks for, if it is a request.
    pub fn of(line: &str) -> Option<Self> {
        let request: Value = serde_json::from_str(line).ok()?;
        let asked = request.get("open")?.as_array()?;
        if asked.is_empty() || asked.len() > MAX_FILES {
            return None;
        }
        Some(Self {
            files: asked.iter().map(file).collect::<Option<_>>()?,
            at_terminal: request.get("terminal")?.as_bool()?,
            waits: request.get("wait")?.as_bool()?,
        })
    }
}

/// Whether a request can name `path` as it is, and oso takes it.
pub fn sayable(path: &Path) -> bool {
    path.to_str().is_some_and(taken)
}

fn taken(path: &str) -> bool {
    path.len() <= MAX_PATH && !path.contains('\0') && Path::new(path).is_absolute()
}

fn file(asked: &Value) -> Option<File> {
    let path = asked.get("path")?.as_str().filter(|path| taken(path))?;
    let place = match asked.get("place")? {
        Value::Null => None,
        place => {
            let [line, column] = place.as_array()?.as_slice() else {
                return None;
            };
            let number = |value: &Value| usize::try_from(value.as_u64()?).ok().filter(|n| *n > 0);
            Some(Place {
                line: number(line)?,
                column: number(column)?,
            })
        }
    };
    Some(File {
        path: path.into(),
        place,
    })
}

#[cfg(test)]
mod tests {
    use super::{Answer, File, MAX_FILES, MAX_PATH, Request};
    use crate::arguments::Place;

    /// An absolute path on this system.
    fn absolute(name: &str) -> String {
        if cfg!(windows) {
            format!(r"C:\{name}")
        } else {
            format!("/{name}")
        }
    }

    fn named(name: &str, place: Option<(usize, usize)>) -> File {
        File {
            path: absolute(name).into(),
            place: place.map(|(line, column)| Place { line, column }),
        }
    }

    #[test]
    fn a_request_comes_back_as_it_was_on_one_line() {
        for (at_terminal, waits) in [(true, false), (false, true)] {
            let files = vec![
                named("a b.rs", Some((120, 8))),
                named("new\nline \"日本\"", None),
            ];
            let asked = Request {
                files,
                at_terminal,
                waits,
            };
            let line = asked.line();
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(Request::of(&line), Some(asked));
        }
    }

    #[test]
    fn a_request_with_anything_wrong_is_none() {
        let (path, long) = (absolute("a"), absolute(&"a".repeat(MAX_PATH)));
        let one = |path: &str, place: &str| {
            let path = serde_json::json!(path);
            format!(
                r#"{{"open":[{{"path":{path},"place":{place}}}],"terminal":true,"wait":false}}"#
            )
        };
        assert!(Request::of(&one(&path, "null")).is_some());
        for bad in [
            String::new(),
            "[]".into(),
            r#"{"open":[],"terminal":true}"#.into(),
            r#"{"open":{},"terminal":true}"#.into(),
            one("a", "null"),
            one("../a", "null"),
            one("", "null"),
            one("/a\0b", "null"),
            one(&long, "null"),
            one(&path, "[1]"),
            one(&path, "[0,1]"),
            one(&path, "[-1,1]"),
            one(&path, "[1.5,1]"),
            one(&path, r#""1""#),
            one(&path, "null").replace(r#","place":null"#, ""),
            one(&path, "null").replace(r#","terminal":true"#, ""),
            one(&path, "null").replace("true", "1"),
            one(&path, "null").replace(r#","wait":false"#, ""),
        ] {
            assert_eq!(Request::of(&bad), None, "{bad:.80}");
        }
        let many = |n| {
            let (files, at_terminal) = (vec![named("a", None); n], true);
            Request {
                files,
                at_terminal,
                waits: false,
            }
            .line()
        };
        assert!(Request::of(&many(MAX_FILES)).is_some());
        assert_eq!(Request::of(&many(MAX_FILES + 1)), None);
    }

    #[test]
    fn answers_are_known_by_their_words() {
        for answer in Answer::ALL {
            assert_eq!(Answer::of(answer.word()), Some(answer));
        }
        assert_eq!(Answer::of("yes"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_no_text_cannot_be_said() {
        use super::sayable;
        use std::os::unix::ffi::OsStrExt as _;
        let odd = std::ffi::OsStr::from_bytes(b"/a\xff");
        assert!(!sayable(odd.as_ref()));
        assert!(sayable("/a".as_ref()));
        assert!(!sayable("a".as_ref()));
    }
}
