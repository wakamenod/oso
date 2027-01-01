//! The commands that a trusted project's own files offer in `compile`'s prompt (ADR 0361, step 3c):
//! reading the files on a thread, their rows below the commands that ran before, and which row an
//! answer is.
//!
//! Must not depend on: how a file's names are read (`runs/named.rs`), or how a process starts.
//!
//! - Nothing is read in a project that is not trusted. The trust is looked at again as a row is
//!   taken, and by the run's thread just before it starts the program (`shell_command/run.rs`).
//! - A row's text is what a person would type at the root, and just what runs: one of a few programs
//!   and its words, with no shell. Of a file below the root it says `cd DIRECTORY &&` first, which is
//!   where the program runs.
//! - The files are those at the root, and in the nearest directory above the buffer's file that has
//!   one. Only regular files under the root are read, links followed.
//! - Only a row picked in the list runs as one, and a command picked among those that ran before, or
//!   the last one that an empty answer takes, is what it was then ([`Ran`]). The text of the answer,
//!   typed, edited or put there by a key, is the person's own command, which their shell runs.
//! - A tool finds its own file, so the file read is the one that it would take there.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use oso_core::complete::Candidate;
use oso_core::minibuffer::PromptId;
use oso_platform::file_meta::open_regular_here;

use super::built::Builds;
use super::named::{MAX_BYTES, Reads, is_name, names};
use super::program::Program;
use super::results::TestTool;
use super::test_command::TestCommand;
use super::{App, UserEvent, haskell, ocaml, own};
use crate::config::OwnCommand;
use crate::git::TrustedRoot;

mod carried;

pub(super) use carried::{agreed_carried, agreed_to_carry};

/// The most rows of a project.
const MAX_ROWS: usize = 200;
/// The most directories looked in between a buffer's file and the root.
const MAX_ABOVE: usize = 32;
/// The most names of a directory looked through for a justfile.
const MAX_ENTRIES: usize = 10_000;

/// A second program of one run: one of oso's own few names, on `PATH`, and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Step {
    pub(in crate::app) program: &'static str,
    pub(in crate::app) words: Vec<String>,
}

/// A command that a project's file offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    /// What the row reads, and the run's buffer says.
    pub(super) text: String,
    /// The file that offers it.
    pub(super) file: Cow<'static, str>,
    pub(super) program: Program,
    pub(super) words: Vec<String>,
    /// The program that runs after it, if it ended well, and its words.
    pub(super) then: Option<Step>,
    /// The tool whose tests it runs, if they are read.
    pub(super) tests: Option<TestTool>,
    /// The one test that it runs, for a person, if one was asked for.
    pub(super) one: Option<String>,
    /// The person's own command that it is, as `[run]` has it.
    pub(super) own: Option<OwnCommand>,
    /// The variable, set to `true` for it alone, if it is a build of cargo's that tells its programs
    /// (ADR 0371).
    pub(super) builds: Option<Builds>,
    /// Where it runs, from the root: what the row says after `cd`.
    pub(super) below: String,
}

impl Row {
    /// The row of `command`, which runs the tests of `tests`, under `root`. `None` where its directory
    /// has a name that a row does not say.
    pub(super) fn of_tests(root: &Path, command: TestCommand, tests: TestTool) -> Option<Self> {
        let below = command.directory.strip_prefix(root).ok()?.to_str()?;
        if !(below.is_empty() || is_name(below)) {
            return None;
        }
        debug_assert!(
            command.program.is_listed(),
            "{} is not in program/carried.rs",
            command.program
        );
        let depth = Path::new(below).components().count();
        let shown = shown(&command.program.typed(depth), &command.words);
        Some(Self {
            text: in_directory(below, &shown),
            file: Cow::Borrowed(match tests {
                // The script gets the Gradle that the file beside it names, from the address there.
                TestTool::Gradle if matches!(command.program, Program::Wrapper(_)) => {
                    "may download Gradle, as gradle-wrapper.properties says, and packages"
                }
                TestTool::Maven if matches!(command.program, Program::Wrapper(_)) => {
                    "may download Maven, as maven-wrapper.properties says, and packages"
                }
                TestTool::Maven => "pom.xml, may get packages",
                TestTool::Gradle => "Gradle's build files, may get packages",
                TestTool::Cargo => "Cargo.toml",
                TestTool::Go { .. } => "go.mod",
                TestTool::Unittest => "unittest",
                TestTool::Pytest => "pytest",
                TestTool::Rspec => "rspec",
                TestTool::Minitest => "minitest",
                TestTool::Node { .. } | TestTool::Vitest { .. } | TestTool::Jest => "package.json",
                // The tool gets the package's dependencies first if they are not up to date.
                TestTool::Dart { .. } => "pubspec.yaml, may get packages",
                TestTool::Swift { .. } => "Package.swift, may get packages",
                // Only the person's own command, which says its own, has its output read so.
                TestTool::Xcodebuild => "xcodebuild",
                TestTool::Ctest => "CMakeLists.txt, may get packages",
                TestTool::Dune | TestTool::Alcotest(_) => "dune-project, may get packages",
                TestTool::Haskell { stack: true, .. } => {
                    "stack.yaml, may get packages and a compiler"
                }
                TestTool::Haskell { stack: false, .. } => ".cabal, may get packages",
            }),
            program: command.program,
            words: command.words,
            tests: Some(tests),
            one: None,
            own: None,
            builds: None,
            then: None,
            below: below.to_owned(),
        })
    }

    /// The row of a command that `file` offers, which reads `shown` and runs `below` the root.
    pub(super) fn plain(
        file: &'static str,
        (program, words): (Program, Vec<String>),
        shown: &str,
        below: &str,
    ) -> Self {
        Self {
            text: in_directory(below, shown),
            file: file.into(),
            program,
            words,
            tests: None,
            one: None,
            own: None,
            builds: None,
            then: None,
            below: below.to_owned(),
        }
    }

    /// This row with `step` after it, which runs only if the first program ended well.
    pub(super) fn followed_by(mut self, step: Step) -> Self {
        self.text = format!("{} && {}", self.text, shown(step.program, &step.words));
        self.then = Some(step);
        self
    }

    /// The row of the person's own command `own`, whose words are now `words`, at the root. `tests` is
    /// the tool whose output it writes, if they said so.
    pub(super) fn of_own(own: OwnCommand, words: Vec<String>, tests: Option<TestTool>) -> Self {
        Self {
            text: shown(&own.program, &words),
            file: "config.toml".into(),
            program: Program::Own(own.program.clone()),
            words,
            tests,
            one: None,
            own: Some(own),
            builds: None,
            then: None,
            below: String::new(),
        }
    }

    /// The row of cargo's build `words`, run `below` the root with `variable` set to `true`.
    pub(super) fn of_build(below: &str, words: &[String], variable: &str) -> Self {
        let command = format!("{variable}=true {}", shown("cargo", words));
        let of = if below.is_empty() {
            ""
        } else {
            &shown(below, &[])
        };
        Self {
            text: in_directory(of, &command),
            file: "Cargo.toml".into(),
            program: Program::Named("cargo"),
            words: words.to_vec(),
            tests: None,
            one: None,
            own: None,
            builds: Some(Builds::ByCargo(variable.to_owned())),
            then: None,
            below: below.to_owned(),
        }
    }

    /// The row of Go's build `words`, run `below` the root.
    pub(super) fn of_go_build(below: &str, words: Vec<String>) -> Self {
        let of = if below.is_empty() {
            String::new()
        } else {
            shown(below, &[])
        };
        let command = shown("go", &words);
        let mut row = Self::plain("go.mod", (Program::Named("go"), words), &command, &of);
        below.clone_into(&mut row.below);
        row.builds = Some(Builds::ByGo);
        row
    }

    /// Its text with `words` in the place of its own.
    pub(super) fn text_with(&self, program: &str, words: &[String]) -> String {
        in_directory(&self.below, &shown(program, words))
    }

    /// Whether it runs tests, by oso's own command or by the person's for them.
    pub(super) fn is_tests(&self) -> bool {
        self.tests.is_some() || self.own.is_some()
    }

    /// Where it runs, from the root.
    pub(super) fn below(&self) -> &str {
        &self.below
    }

    /// Where it runs, for a run in `base`.
    pub(super) fn directory(&self, base: &Path) -> PathBuf {
        if self.below.is_empty() {
            base.to_path_buf()
        } else {
            base.join(&self.below)
        }
    }
}

/// Which of the commands that ran for a root were rows, as they ran last. One picked again among
/// those that ran before, or run by `recompile`, is then of the same kind: a row never comes back
/// as text for a shell, nor the person's own command as a row.
#[derive(Debug, Default)]
pub(super) struct Ran(HashMap<PathBuf, Vec<Row>>);

impl Ran {
    /// Notes that `command` ran for `root`, as `row` if it was one. `kept` are the commands that
    /// `root`'s prompt lists now, and no other row is kept.
    pub(super) fn note(&mut self, root: &Path, command: &str, row: Option<&Row>, kept: &[String]) {
        let rows = self.0.entry(root.to_path_buf()).or_default();
        rows.retain(|before| before.text != command && kept.contains(&before.text));
        rows.extend(row.cloned());
        if rows.is_empty() {
            self.0.remove(root);
        }
    }

    /// The row that `command` was when it ran last for `root`, or `None` for the person's own.
    pub(super) fn of(&self, root: &Path, command: &str) -> Option<&Row> {
        self.0.get(root)?.iter().find(|row| row.text == command)
    }
}

/// The rows offered last, and for which root.
#[derive(Debug, Default)]
pub(super) struct Offered {
    root: PathBuf,
    /// The person's own `compile` for the project, which their shell runs.
    compile: Option<String>,
    rows: Vec<Row>,
}

impl Offered {
    fn is_empty(&self) -> bool {
        self.compile.is_none() && self.rows.is_empty()
    }
}

/// The rows of `root` for the prompt `prompt`, from their thread.
#[derive(Debug)]
pub(crate) struct RowsRead {
    prompt: PromptId,
    offered: Offered,
}

impl App {
    /// The trust of the project at `root`, if the person trusts it.
    pub(in crate::app) fn run_trust(&self, root: &Path) -> Option<TrustedRoot> {
        let project = self.trusted_project_of(root)?;
        TrustedRoot::of(&self.editor, project).filter(|trust| trust.path() == root)
    }

    /// Reads what the files of `root` offer, from the directory `from`, for the prompt `prompt`,
    /// if the project is trusted.
    pub(super) fn offer_commands(&mut self, prompt: PromptId, root: PathBuf, from: PathBuf) {
        self.runs.offered = Offered::default();
        let Some(trust) = self.run_trust(&root) else {
            return;
        };
        let run = self.configuration.run().clone();
        let trusted = self.trusted_roots();
        self.look_on_thread(move |_, _| {
            let (mut rows, mut compile) = (Vec::new(), None);
            if trust.check().is_ok() {
                rows = read(&root, &from, std::env::consts::OS);
                compile =
                    own::project(&run, &root, &trusted).and_then(|project| project.compile.clone());
            }
            // One that reads the same is the person's, not the file's.
            rows.retain(|row| Some(&row.text) != compile.as_ref());
            UserEvent::RunRows(RowsRead {
                prompt,
                offered: Offered {
                    root,
                    compile,
                    rows,
                },
            })
        });
    }

    /// The rows of a project came: they show if their prompt is still the innermost.
    pub(in crate::app) fn run_rows_read(&mut self, read: RowsRead) {
        let RowsRead { prompt, offered } = read;
        let open = self.editor.prompt().map(oso_core::minibuffer::Prompt::id) == Some(prompt);
        if !open || offered.is_empty() || self.run_trust(&offered.root).is_none() {
            return;
        }
        let before = self.editor.run_commands(&offered.root).to_vec();
        let last = self.editor.run_command(&offered.root).is_some();
        let earlier = before.iter().map(|text| {
            let row = self.runs.ran.of(&offered.root, text);
            Candidate::new(text.as_str(), "", row.map_or("", |row| &*row.file))
        });
        let new = offered
            .rows
            .iter()
            .filter(|row| !before.contains(&row.text));
        let new = new.map(|row| Candidate::new(row.text.as_str(), "", &*row.file));
        let compile = (offered.compile.as_ref())
            .filter(|compile| !before.contains(compile))
            .map(|compile| Candidate::new(compile.as_str(), "", "config.toml"));
        // An empty answer is the last command, else the person's own: never one of a file's.
        let first = last || compile.is_some();
        let rows: Arc<[Candidate]> = earlier.chain(compile).chain(new).collect();
        if self.editor.list_under_text(prompt, rows, first) {
            self.runs.offered = offered;
            self.request_redraw();
        }
    }

    /// The row of the project's files that `command` is, picked in `root`'s prompt or taken by an
    /// empty answer. One that ran before is what it was then.
    pub(super) fn row_picked(&self, root: &Path, command: &str) -> Option<Row> {
        if let Some(row) = self.runs.ran.of(root, command) {
            return Some(row.clone());
        }
        // The person's own. The last command is not always in the list.
        let last = self.editor.run_command(root).map(|(_, last, _)| last);
        let mut before = self.editor.run_commands(root).iter().map(String::as_str);
        if last == Some(command) || before.any(|before| before == command) {
            return None;
        }
        let offered = Some(&self.runs.offered).filter(|offered| offered.root == root)?;
        (offered.rows.iter())
            .find(|row| row.text == command)
            .cloned()
    }
}

/// What the files under `root` offer on `system`, those nearest to `from` first.
fn read(root: &Path, from: &Path, system: &str) -> Vec<Row> {
    let Ok(real) = root.canonicalize() else {
        return Vec::new();
    };
    let nearer = (from.ancestors().take(MAX_ABOVE))
        .take_while(|directory| *directory != root && directory.starts_with(root))
        .find_map(|directory| {
            let below = directory.strip_prefix(root).ok()?.to_str()?;
            // Its text goes before the command's, as a person would type it.
            let rows = is_name(below).then(|| read_in(directory, &real, below, system))?;
            (!rows.is_empty()).then_some(rows)
        });
    let mut rows = nearer.unwrap_or_default();
    rows.extend(read_in(root, &real, "", system));
    rows.extend(of_dune(root, &real, from));
    rows.truncate(MAX_ROWS);
    rows
}

/// The build and the tests of the dune project that a file in `from` is of, if it is of one.
fn of_dune(root: &Path, real: &Path, from: &Path) -> Vec<Row> {
    let Some((directory, file)) = ocaml::dune_root(root, real, from) else {
        return Vec::new();
    };
    let below = directory.strip_prefix(root).ok().and_then(Path::to_str);
    let Some(below) = below.filter(|below| below.is_empty() || is_name(below)) else {
        return Vec::new();
    };
    let program = ocaml::dune(root);
    let typed = program.typed(Path::new(below).components().count());
    (ocaml::ALL.into_iter())
        .map(|words| {
            let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
            let shown = shown(&typed, &words);
            Row::plain(file, (program.clone(), words), &shown, below)
        })
        .collect()
}

/// `program` and `words` as a person would type them: those with `^`, `$` or `|` are quoted there.
pub(super) fn shown(program: &str, words: &[String]) -> String {
    let quoted = |word: &str| {
        let plain = |c: char| c.is_alphanumeric() || "_-.:/#".contains(c);
        if !word.is_empty() && word.chars().all(plain) {
            word.to_owned()
        } else {
            format!("'{}'", word.replace('\'', r"'\''"))
        }
    };
    let words = words.iter().map(String::as_str);
    let shown: Vec<String> = [program].into_iter().chain(words).map(quoted).collect();
    shown.join(" ")
}

/// `command` as a row says it that runs `below` the root.
fn in_directory(below: &str, command: &str) -> String {
    if below.is_empty() {
        command.to_owned()
    } else {
        format!("cd {below} && {command}")
    }
}

/// The row that runs `name` of the justfile or the makefile `path`, under `root`. `None` where its tool takes
/// another file in that directory, or a row does not say the directory's name.
pub(super) fn recipe_row(root: &Path, path: &Path, reads: Reads, name: String) -> Option<Row> {
    let directory = path.parent()?;
    let below = directory.strip_prefix(root).ok()?.to_str()?;
    if !(below.is_empty() || is_name(below)) {
        return None;
    }
    let (taken, file, program) = match reads {
        Reads::Justfile => (justfile(directory)?, "justfile", "just"),
        Reads::Makefile => {
            let file = makefile(directory)?;
            (file.into(), file, "make")
        }
        Reads::PackageJson => return None,
    };
    // The real paths, as a disk may tell `Makefile` from `makefile` or not.
    let is_it = directory.join(taken).canonicalize().ok()? == path.canonicalize().ok()?;
    is_it.then(|| named_row(file, program, vec![name], below))
}

/// The row of one of oso's own few programs and its `words`, which `file` offers `below` the root.
fn named_row(file: &'static str, program: &'static str, words: Vec<String>, below: &str) -> Row {
    let shown = format!("{program} {}", words.join(" "));
    let program = Program::Named(program);
    debug_assert!(
        program.is_listed(),
        "{program} is not in program/carried.rs"
    );
    Row::plain(file, (program, words), &shown, below)
}

/// The file that `make` takes in `directory`: the first that is there, whatever it is.
fn makefile(directory: &Path) -> Option<&'static str> {
    let there = |file: &&str| directory.join(file).symlink_metadata().is_ok();
    (["GNUmakefile", "makefile", "Makefile"].into_iter()).find(there)
}

/// What the files in `directory` offer, `below` the root, whose real path is `real`.
fn read_in(directory: &Path, real: &Path, below: &str, system: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut add = |file: &'static str, program: &'static str, words: Vec<String>| {
        rows.push(named_row(file, program, words, below));
    };
    let read = |file: &OsStr, reads: Reads| {
        let bytes = bytes_of(&directory.join(file), real).unwrap_or_default();
        names(reads, &bytes, system)
    };
    let there = |file: &str| directory.join(file).symlink_metadata().is_ok();
    for name in justfile(directory).map_or_else(Vec::new, |file| read(&file, Reads::Justfile)) {
        add("justfile", "just", vec![name]);
    }
    if let Some(file) = makefile(directory) {
        for name in read(OsStr::new(file), Reads::Makefile) {
            add(file, "make", vec![name]);
        }
    }
    let program = package_program(there);
    for name in read(OsStr::new("package.json"), Reads::PackageJson) {
        add("package.json", program, vec!["run".to_owned(), name]);
    }
    for (file, program, all) in BUILDS {
        if inside(&directory.join(file), real).is_some_and(|file| file.is_file()) {
            for words in *all {
                add(
                    file,
                    program,
                    words.iter().map(|word| (*word).to_owned()).collect(),
                );
            }
        }
    }
    if let Some((file, tool)) = haskell::here(directory, real) {
        for words in tool.of_all() {
            add(file, tool.program(), words);
        }
    }
    rows
}

/// The file that `just` takes in `directory`: `justfile` in any case, or `.justfile`. It refuses two,
/// so there is none then, nor in a directory too large to look through.
fn justfile(directory: &Path) -> Option<OsString> {
    let mut found = None;
    for (seen, entry) in std::fs::read_dir(directory).ok()?.enumerate() {
        let name = entry.ok()?.file_name();
        if seen == MAX_ENTRIES {
            return None;
        }
        let is_one =
            name.eq_ignore_ascii_case("justfile") || name.eq_ignore_ascii_case(".justfile");
        if is_one && found.replace(name).is_some() {
            return None;
        }
    }
    found
}

/// The build and the tests that a file means by being there.
const BUILDS: &[(&str, &str, &[&[&str]])] = &[
    ("Cargo.toml", "cargo", &[&["build"], &["test"]]),
    ("go.mod", "go", &[&["build", "./..."], &["test", "./..."]]),
    ("Package.swift", "swift", &[&["build"], &["test"]]),
];

/// The programs that run a package's scripts, and the lock files of each.
const LOCKS: &[(&str, &[&str])] = &[
    ("npm", &["package-lock.json", "npm-shrinkwrap.json"]),
    ("pnpm", &["pnpm-lock.yaml"]),
    ("yarn", &["yarn.lock"]),
    ("bun", &["bun.lock", "bun.lockb"]),
];

/// The program that runs the scripts beside the lock files that are `there`: `npm`, unless those of
/// one other alone are.
fn package_program(there: impl Fn(&str) -> bool) -> &'static str {
    let mut found = (LOCKS.iter()).filter(|(_, files)| files.iter().any(|file| there(file)));
    match (found.next(), found.next()) {
        (Some((program, _)), None) => program,
        _ => "npm",
    }
}

/// The real path of `path`, links followed, if it is under `real`, the root's.
pub(super) fn inside(path: &Path, real: &Path) -> Option<PathBuf> {
    path.canonicalize()
        .ok()
        .filter(|path| path.starts_with(real))
}

/// The bytes of the regular file `path` if it is [`inside`] `real`;
/// one byte past [`MAX_BYTES`] at most, which no reader takes.
pub(in crate::app) fn bytes_of(path: &Path, real: &Path) -> Option<Vec<u8>> {
    let (file, _) = open_regular_here(&inside(path, real)?).ok()??;
    let mut bytes = Vec::new();
    let most = u64::try_from(MAX_BYTES).unwrap_or(u64::MAX) + 1;
    file.take(most).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(all(test, unix))]
mod tests;
