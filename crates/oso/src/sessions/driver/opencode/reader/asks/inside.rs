//! What a script's call asks, as oso's plugin says it of opencode's own request (ADR 0341): what would run and
//! where, or what a file's change is, before the script that makes the call.
//!
//! Must not depend on: threads or the UI; plain functions over a note's text.
//!
//! - What opencode judges the call by is in `resources` and `metadata`. `call` is what the script gave the call, which
//!   the plugin says only where one call alone can have asked.
//! - Nothing of them is left out but what is shown already, a file's counts of lines, and a resource that names
//!   everything beside the call itself. A note that is not
//!   as the plugin makes it is not shown, so its request may only be denied.

use serde_json::{Map, Value};

use super::{fields, shown};
use crate::sessions::driver::event::ask::{Inside, Part, Shown, Where};

/// The action by which opencode asks for a directory outside the project.
const OUTSIDE: &str = "external_directory";
/// The action by which each of its tools that change a file asks.
const EDIT: &str = "edit";
/// The action, and the tool, that runs a command.
const SHELL: &str = "shell";
/// The fields that say in which directory a command runs: opencode takes the second for the first.
const WORKDIR: [&str; 2] = ["workdir", "cwd"];
/// A resource that names everything, as opencode has it for a tool with none to name.
const ALL: &str = "*";

type Fields = Map<String, Value>;

/// What a call that asks for `action` says in `note`: every part before the script's own.
pub(super) fn parts(action: &str, note: &Fields) -> Option<Vec<Part>> {
    let known = |name: &String| matches!(name.as_str(), "resources" | "metadata" | "call");
    if !note.keys().all(known) {
        return None;
    }
    let object = |name: &str| match note.get(name) {
        None => Some(None),
        Some(Value::Object(object)) => Some(Some(object)),
        Some(_) => None,
    };
    let (metadata, call) = (object("metadata")?, object("call")?);
    let resources: Vec<&str> = (note.get("resources")?.as_array()?.iter())
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    let none = Fields::new();
    let its = Its {
        resources,
        metadata: metadata.unwrap_or(&none),
        call,
    };
    let (asks, rest) = match action {
        OUTSIDE => (Inside::Outside, its.outside()),
        SHELL => (Inside::Runs(action.to_owned()), its.command()),
        EDIT => (Inside::Changes(action.to_owned()), its.change()),
        _ => (Inside::Runs(action.to_owned()), its.others(&[], &[])),
    };
    let mut all = vec![Part::Inside(asks)];
    all.extend(rest);
    Some(all)
}

/// What a request of opencode's says, and what the script gave the call that made it, if that is one alone.
struct Its<'a> {
    resources: Vec<&'a str>,
    metadata: &'a Fields,
    call: Option<&'a Fields>,
}

impl Its<'_> {
    fn outside(&self) -> Vec<Part> {
        let file = |path: &&str| Part::File((*path).to_owned());
        let mut all: Vec<Part> = self.resources.iter().map(file).collect();
        all.extend(self.others(&self.resources, &[]));
        all
    }

    /// A command, whole where the call is known, as opencode asks about each command of a line by itself.
    fn command(&self) -> Vec<Part> {
        let whole = (self.call.and_then(|call| call.get("command")))
            .and_then(Value::as_str)
            .filter(|whole| self.resources.iter().all(|its| whole.contains(its)));
        let commands = whole.map_or_else(|| self.resources.clone(), |whole| vec![whole]);
        let mut all: Vec<Part> = (commands.iter())
            .map(|command| Part::Command((*command).to_owned()))
            .collect();
        let named = self
            .call
            .map(|call| (WORKDIR.into_iter()).find_map(|name| Some((name, call.get(name)?))));
        let mut but = Vec::new();
        let place = match named {
            None => Some(Where::Unknown),
            Some(None) => Some(Where::Session),
            Some(Some((name, Value::String(path)))) => {
                but.push(name);
                Some(Where::Directory(path.clone()))
            }
            // What it is, is among the fields.
            Some(Some(_)) => None,
        };
        but.extend(whole.map(|_| "command"));
        let others = self.others(&self.resources, &but);
        all.extend(place.map(Part::In));
        all.extend(others);
        all
    }

    /// What it would change, file by file, or where that cannot be read, all that the request says of it.
    fn change(&self) -> Vec<Part> {
        let Some(files) = self.metadata.get("files").and_then(changed) else {
            return self.others(&[], &[]);
        };
        let of = files.iter().map(|file| file.changes.len()).sum::<usize>();
        let mut all = Vec::new();
        let mut at = 0;
        for File {
            path,
            status,
            changes,
        } in &files
        {
            for (old, new) in changes {
                at += 1;
                if of > 1 {
                    all.push(Part::Nth(at, of));
                }
                all.push(Part::File((*path).to_owned()));
                all.extend(status.map(|status| Part::Field("status".to_owned(), shown(status))));
                let (old, new) = (old.clone(), new.clone());
                all.push(Part::Change { old, new });
            }
        }
        // opencode names a file of the project by its path in it.
        let named = |its: &&str| {
            let is = |file: &str| {
                file.strip_suffix(its)
                    .is_some_and(|before| before.is_empty() || before.ends_with(['/', '\\']))
            };
            files.iter().any(|file| is(file.path))
        };
        let told: Vec<&str> = self.resources.iter().copied().filter(named).collect();
        let others = self.others(&told, &["files"]);
        if !others.is_empty() {
            all.push(Part::Call);
            all.extend(others);
        }
        all
    }

    /// What is not shown yet: each resource but those in `told`, and each field of the call and of the request's own,
    /// but those named in `but`.
    fn others(&self, told: &[&str], but: &[&str]) -> Vec<Part> {
        let none = Fields::new();
        let call = self.call.unwrap_or(&none);
        let gave = |its: &str| call.values().any(|value| value.as_str() == Some(its));
        let named = (self.resources.iter())
            .filter(|its| !(told.contains(its) || gave(its) || self.call.is_some() && **its == ALL))
            .map(|its| Part::Field("for".to_owned(), shown(&Value::from(*its))));
        let mut of_call = call.clone();
        of_call.retain(|name, _| !but.contains(&name.as_str()));
        let mut own = self.metadata.clone();
        // Some requests carry the call's input whole, or fields of it.
        own.retain(|name, value| {
            !(call.get(name) == Some(value)
                || name == "files" && but.contains(&"files")
                || name == "input" && value.as_object() == self.call)
        });
        named.chain(fields(&of_call)).chain(fields(&own)).collect()
    }
}

/// A file that a request would change.
struct File<'a> {
    path: &'a str,
    /// What else happens to it than a change of its text, if anything.
    status: Option<&'a Value>,
    /// Each change, as the text before it and after.
    changes: Vec<(String, String)>,
}

/// The files of `files`, as a request lists them; `None` where not all of one can be shown.
fn changed(files: &Value) -> Option<Vec<File<'_>>> {
    let files = files.as_array().filter(|files| !files.is_empty())?;
    let known = |name: &String| {
        matches!(
            name.as_str(),
            "file" | "patch" | "status" | "additions" | "deletions"
        )
    };
    (files.iter())
        .map(|file| {
            let file = file.as_object().filter(|file| file.keys().all(known))?;
            Some(File {
                path: file.get("file")?.as_str()?,
                status: file.get("status").filter(|status| *status != "modified"),
                changes: hunks(file.get("patch")?.as_str()?)?,
            })
        })
        .collect()
}

/// The hunks of `patch`, a unified diff of one file, each as the lines before it and after; `None` for one that has
/// none, or whose lines are not as many as it says.
fn hunks(patch: &str) -> Option<Vec<(String, String)>> {
    let mut lines = patch.split_inclusive('\n').peekable();
    while lines.next_if(|line| !line.starts_with("@@ ")).is_some() {}
    let mut all = Vec::new();
    while let Some(head) = lines.next() {
        let (mut before, mut after) = counts(head)?;
        let (mut old, mut new) = (String::new(), String::new());
        let mut last = ' ';
        while before > 0 || after > 0 || lines.peek().is_some_and(|line| line.starts_with('\\')) {
            let line = lines.next()?;
            // A patch's own last line may lack its break, which only `\` says of the file's.
            let (sign, text) = (line.chars().next()?, line.get(1..)?);
            if sign == '\\' {
                if last != '+' {
                    old.truncate(old.strip_suffix('\n')?.len());
                }
                if last != '-' {
                    new.truncate(new.strip_suffix('\n')?.len());
                }
                // It is said once of a line.
                last = '\\';
                continue;
            }
            let text = text.strip_suffix('\n').unwrap_or(text);
            if matches!(sign, ' ' | '-') {
                before = before.checked_sub(1)?;
                old.extend([text, "\n"]);
            }
            if matches!(sign, ' ' | '+') {
                after = after.checked_sub(1)?;
                new.extend([text, "\n"]);
            }
            if !matches!(sign, ' ' | '-' | '+') {
                return None;
            }
            last = sign;
        }
        all.push((old, new));
        while lines.next_if(|line| line.trim().is_empty()).is_some() {}
        if lines.peek().is_some_and(|line| !line.starts_with("@@ ")) {
            return None;
        }
    }
    (!all.is_empty()).then_some(all)
}

/// How many lines the hunk under `head`, `@@ -1,2 +1,3 @@`, has before it and after.
fn counts(head: &str) -> Option<(usize, usize)> {
    let mut words = head.strip_prefix("@@ ")?.split(' ');
    let mut count = |sign: char| {
        let range = words.next()?.strip_prefix(sign)?;
        match range.split_once(',') {
            Some((_, count)) => count.parse().ok(),
            None => Some(1),
        }
    };
    let both = (count('-')?, count('+')?);
    (words.next()?.trim_end() == "@@").then_some(both)
}

/// The script, `parts` of its call as its request shows them: its text alone where it is given nothing else.
pub(super) fn script(parts: Vec<Part>) -> Vec<Part> {
    match <[Part; 1]>::try_from(parts) {
        Ok([Part::Field(name, Shown::Text(code) | Shown::Json(code))]) if name == "code" => {
            vec![Part::Script(Some(code))]
        }
        Ok(one) => std::iter::once(Part::Script(None)).chain(one).collect(),
        Err(parts) => std::iter::once(Part::Script(None)).chain(parts).collect(),
    }
}
