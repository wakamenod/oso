//! The compiler's and the linker's commands in what `xcodebuild` writes (ADR 0360, step 6c), so that
//! one edited file can be built again without it.
//!
//! Must not depend on: processes or the file system: it is given the text as it comes.
//!
//! - **What a build writes is outside text:** a build step of the project can print what it likes. A
//!   line is taken only in the form Xcode writes, of a program of two names alone, and [`words`] knows
//!   no shell: a word that would mean more to one gives no command.
//! - A build leaves out the steps that had nothing to do, so what an earlier one said stays until a
//!   later one says it anew. After a restart of oso no link may be known until Xcode links again, and till
//!   then only `xcodebuild` draws.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The most bytes kept of a line, and of all commands, and the most commands.
const MAX_LINE: usize = 1024 * 1024;
const MAX_KEPT: usize = 8 * 1024 * 1024;
const MAX_STEPS: usize = 4000;

/// A command as a build ran it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Step {
    /// Where it ran.
    pub(super) dir: PathBuf,
    /// The program's name without its folder.
    pub(super) program: String,
    pub(super) args: Vec<String>,
}

impl Step {
    /// The command in `line`, if it is one of `programs`.
    pub(super) fn read(dir: &Path, line: &str, programs: &[&str]) -> Option<Self> {
        let mut args = words(line)?;
        let program = (!args.is_empty()).then(|| args.remove(0))?;
        let (folder, name) = program.rsplit_once('/')?;
        (folder.starts_with('/') && programs.contains(&name)).then(|| Self {
            dir: dir.to_owned(),
            program: name.to_owned(),
            args,
        })
    }

    /// What follows `option`, if it is there once.
    pub(super) fn after(&self, option: &str) -> Option<&str> {
        let mut places = self
            .args
            .iter()
            .enumerate()
            .filter(|(_, arg)| *arg == option);
        let (at, _) = places.next()?;
        let value = self.args.get(at + 1)?;
        places.next().is_none().then_some(value)
    }

    /// What it takes in memory, about.
    fn size(&self) -> usize {
        let words = self.args.iter().chain([&self.program]);
        let words = words.map(|word| word.len() + size_of::<String>());
        words.sum::<usize>() + self.dir.as_os_str().len()
    }
}

/// The commands of the builds so far.
#[derive(Default)]
pub(super) struct Steps {
    /// By the module, the compiler's.
    modules: HashMap<String, Step>,
    /// By the file it writes, the linker's, each with its place in the order they were said last.
    links: HashMap<String, (usize, Step)>,
    said: usize,
    kept: usize,
    line: Vec<u8>,
    /// The step that the lines are of now.
    dir: Option<PathBuf>,
    is_link: bool,
    /// More than is kept was said: nothing is known then.
    over: bool,
}

impl Steps {
    /// Reads on in what a build writes.
    pub(super) fn take(&mut self, piece: &[u8]) {
        for part in piece.split_inclusive(|byte| *byte == b'\n') {
            if self.line.len() + part.len() > MAX_LINE {
                self.over = true;
                self.line.clear();
            } else {
                self.line.extend_from_slice(part);
            }
            if part.ends_with(b"\n") {
                let line = std::mem::take(&mut self.line);
                if let Ok(line) = std::str::from_utf8(&line) {
                    self.read_line(line.trim_end());
                }
            }
        }
    }

    /// The compiler's command for each module, and the linker's in order. `None` if they were too long
    /// or too many to keep.
    pub(super) fn all(&self) -> Option<(&HashMap<String, Step>, Vec<&Step>)> {
        let mut links: Vec<_> = self.links.values().collect();
        links.sort_unstable_by_key(|(at, _)| *at);
        let links = links.into_iter().map(|(_, link)| link).collect();
        (!self.over).then_some((&self.modules, links))
    }

    fn read_line(&mut self, line: &str) {
        if self.over {
            return;
        }
        let Some(inner) = line.strip_prefix("    ") else {
            // A step's head, or the empty line after one.
            self.dir = None;
            self.is_link = line.starts_with("Ld ");
            return;
        };
        if let Some(dir) = inner.strip_prefix("cd ") {
            self.dir = words(dir)
                .and_then(|mut words| words.pop().filter(|_| words.is_empty()))
                .map(PathBuf::from)
                .filter(|dir| dir.is_absolute());
            return;
        }
        let Some(dir) = &self.dir else { return };
        let compiler = ["builtin-SwiftDriver -- ", "builtin-Swift-Compilation -- "]
            .iter()
            .find_map(|head| inner.strip_prefix(head));
        if let Some(command) = compiler {
            let step = Step::read(dir, command, &["swiftc"]);
            let named = step.and_then(|step| Some((step.after("-module-name")?.to_owned(), step)));
            if let Some((module, step)) = named {
                self.kept += step.size();
                if let Some(old) = self.modules.insert(module, step) {
                    self.kept -= old.size();
                }
            }
        } else if self.is_link
            && let Some(step) = Step::read(dir, inner, &["clang", "swiftc"])
            && let Some(output) = step.after("-o").map(str::to_owned)
        {
            self.kept += step.size();
            self.said += 1;
            if let Some((_, old)) = self.links.insert(output, (self.said, step)) {
                self.kept -= old.size();
            }
        }
        if self.kept > MAX_KEPT || self.modules.len() + self.links.len() > MAX_STEPS {
            self.over = true;
            self.modules.clear();
            self.links.clear();
        }
    }
}

/// The words of `line`, as Xcode and the compiler write them: apart by spaces, with `\` before a
/// character that stands for itself, or in quotes. `None` if it has anything else a shell would act on.
pub(super) fn words(line: &str) -> Option<Vec<String>> {
    let (mut words, mut word) = (Vec::new(), None::<String>);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' => words.extend(word.take()),
            '\\' => word.get_or_insert_default().push(chars.next()?),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '$' | '`' => return None,
                        '\\' => match chars.next()? {
                            c @ ('"' | '\\' | '$' | '`') => word.push(c),
                            _ => return None,
                        },
                        c => word.push(c),
                    }
                }
            }
            '$' | '`' | ';' | '&' | '|' | '<' | '>' | '(' | ')' | '*' | '?' => return None,
            c if c.is_control() => return None,
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    (!words.iter().any(|word| word.contains(char::is_control))).then_some(words)
}

#[cfg(test)]
mod tests;
