//! `[lsp]`: when language servers start, and oso's built-in table of servers with the
//! person's changes to it (ADR 0138, Q2 and Q3). The table needs no configuration:
//! `[lsp.servers.<name>]` changes only the keys it names, turns an entry off, or adds one.
//! A mode has at most one server: an entry of the person's wins over a built-in one, and of
//! two of the person's, the first in the file wins and the second is reported. `options` is
//! turned from TOML into JSON here, on the configuration's thread.
//!
//! Must not depend on: `app`, `dispatch` or the file system; nothing is looked for on disk
//! here. The program is found when its server starts, on the server's thread.

use oso_core::buffer::Mode;
use serde_json::{Map, Number, Value};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::modes::{MODES, server_mode_names};
use super::problems::{Found, cut, quoted};
use super::sessions::env_names;
use super::settings::switch;
use super::{table, type_name, unknown};

mod builtin;

use builtin::{builtin, entry};

/// The most entries `[lsp.servers]` takes.
pub(super) const MAX_SERVERS: usize = 64;
/// The longest entry name, in bytes.
pub(super) const MAX_NAME: usize = 64;
/// The most words in a `command`, and the longest word, in bytes.
pub(super) const MAX_WORDS: usize = 64;
pub(super) const MAX_WORD: usize = 4096;
/// How deep `options` may nest.
pub(super) const MAX_DEPTH: usize = 32;

/// When a server starts (ADR 0138, Q4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum StartWhen {
    /// At the person's first visit of a buffer in a trusted project.
    #[default]
    Trusted,
    /// Only on `lsp-start`.
    Manual,
}

/// One server of the table, with the person's changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub modes: Vec<Mode>,
    /// The programs inside the project tried first, in order (ADR 0138, A server inside the
    /// project): only a built-in entry has them.
    pub in_project: Vec<InProject>,
    /// A file under the root that, when there, picks another program than all the others
    /// (ADR 0138, as amended 2026-12-22): only a built-in entry has one.
    pub when_there: Option<WhenThere>,
    /// The program is the Dart of the SDK found for the file's package, which replaces
    /// `command`'s first word (ADR 0343): only a built-in entry has it.
    pub in_sdk: Option<InSdk>,
    /// The program, a name on `PATH` or an absolute path, and its arguments.
    pub command: Vec<String>,
    /// Where the program is also looked for after `PATH`, from oso's own environment.
    pub also_in: AlsoIn,
    /// More names from oso's environment.
    pub env: Vec<String>,
    /// The section of the settings it asks `workspace/configuration` for.
    pub section: Option<String>,
    /// Its first settings go under that section too, in `settings` (ADR 0356): only a built-in
    /// entry has it.
    pub settings_by_section: bool,
    pub options: Option<Value>,
    /// The programs it runs itself, which oso finds and names in its settings (ADR 0192): only
    /// a built-in entry has them.
    pub helpers: &'static [Helper],
    /// The files of its modes it does not follow, by name or shebang (ADR 0192, Q5).
    pub skips: Skips,
    /// The files under the root it takes its compile flags from: with none there, its start
    /// says so once a project (ADR 0192, Q7).
    pub flags_from: &'static [&'static str],
    /// Its program may be the system's shim of Xcode's, and it reads no Xcode project itself: a
    /// start judges the one and says the other (ADR 0346). Only a built-in entry has it.
    pub xcode: bool,
    /// It is told of files changed on disk (ADR 0346). Only a built-in entry has it.
    pub watches: bool,
    /// In a worktree with no `.venv` it is given the main repository's, by `VIRTUAL_ENV`
    /// (ADR 0347), unless `env` names that variable. Only a built-in entry has it.
    pub main_venv: bool,
    /// oso gives it a directory for its data, one for each root, unless `command` names one
    /// (ADR 0356). Only a built-in entry has it.
    pub keeps_data: bool,
    /// How it imports the project again (ADR 0356): only a built-in entry has it.
    pub imports_by: Option<oso_lsp::server::Import>,
    /// Its definitions in a library's class are shown (ADR 0356): only a built-in entry has it.
    pub shows_classes: bool,
    /// It stands beside its modes' own server (ADR 0347, step 6): it formats, and both report
    /// and offer code actions. Only a built-in entry has it.
    pub beside: bool,
}

impl Entry {
    /// Whether it follows a buffer of `mode` visiting `path`, whose first line names the
    /// interpreter `interpreter` gives ([`oso_core::buffer::Buffer::interpreter`]), read only
    /// for a skip that needs it.
    pub fn follows(
        &self,
        mode: Mode,
        path: &std::path::Path,
        interpreter: impl FnOnce() -> Option<&'static str>,
    ) -> bool {
        self.modes.contains(&mode) && !self.skips.covers(path, interpreter)
    }

    /// Whether a mode would have both it and `other` in the same place: as its own server, or as
    /// the one beside it.
    fn clashes(&self, other: &Self) -> bool {
        self.beside == other.beside && self.modes.iter().any(|mode| other.modes.contains(mode))
    }
}

/// A program a server runs itself, which oso finds as it finds every program (`PATH`, never
/// the project) and whose absolute path, or `""` when it is not installed, goes in the server's
/// settings, unless the person's `options` name one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Helper {
    pub program: &'static str,
    /// Where its path goes in the settings, as a JSON pointer (`/shfmt/path`).
    pub setting: &'static str,
    /// What the server goes without when it is not installed, for the person (`lint`).
    pub without: &'static str,
}

/// The files of an entry's modes it does not follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skips {
    Nothing,
    /// zsh's: `.zsh` files, ignoring ASCII case, zsh's own start-up files, and a file whose
    /// shebang runs zsh, which Bash's mode holds but ShellCheck refuses.
    Zsh,
}

/// The names of zsh's start-up files, compared exactly, as `Mode::for_path` does.
pub(super) const ZSH_NAMES: [&str; 5] = [".zshrc", ".zshenv", ".zprofile", ".zlogin", ".zlogout"];

impl Skips {
    /// Whether a file at `path`, whose first line names the interpreter `interpreter` gives,
    /// is one of those skipped. The first line is read only once the name has not decided.
    pub fn covers(
        self,
        path: &std::path::Path,
        interpreter: impl FnOnce() -> Option<&'static str>,
    ) -> bool {
        match self {
            Self::Nothing => false,
            Self::Zsh => {
                let named = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        ZSH_NAMES.contains(&name)
                            || std::path::Path::new(name)
                                .extension()
                                .is_some_and(|extension| extension.eq_ignore_ascii_case("zsh"))
                    });
                named || interpreter() == Some("zsh")
            }
        }
    }
}

/// A program in the project's directory `dir`, such as `node_modules/.bin`, run with `args`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InProject {
    pub dir: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
}

/// A program of a Flutter or Dart SDK.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InSdk {
    /// `[flutter] sdk`, as written, which decides alone when given.
    pub sdk: Option<String>,
}

/// While anything is at `file`'s name under the root, `program` is run with `args`: the
/// project's in `node_modules/.bin`, else the one on `PATH`, once `file` passes the checks a
/// program inside the project does; and nothing else of the entry, even when neither is found
/// (ADR 0138, as amended 2026-12-22). Likewise, when the entry's command, as found, is
/// `<package>/bin/<name>` once links are followed and `<package>/<in_package>` is there,
/// `program` on `PATH` runs in its place, or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhenThere {
    pub file: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// What `file` there means, for a person.
    pub means: &'static str,
    /// The file that tells the command's package, as `file` tells the project's.
    pub in_package: &'static str,
    /// What `in_package` there means, for a person, before the command's path.
    pub means_in_package: &'static str,
}

/// Where a program is looked for after `PATH`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlsoIn {
    Nowhere,
    /// `$CARGO_HOME/bin`, else `~/.cargo/bin`.
    CargoBin,
    /// `$GOBIN`, else the first `$GOPATH` entry's `bin`, else `~/go/bin`.
    GoBin,
    /// `~/.local/bin`, where `uv tool install` puts programs (ADR 0347).
    LocalBin,
}

/// `[lsp]`, with the table it leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lsp {
    pub start: StartWhen,
    pub servers: Vec<Entry>,
}

impl Default for Lsp {
    fn default() -> Self {
        Self {
            start: StartWhen::default(),
            servers: builtin(),
        }
    }
}

impl Lsp {
    /// Gives `[flutter] sdk` to the entries whose program is in an SDK, so that a change of it is
    /// a change of theirs.
    pub(super) fn take_sdk(&mut self, sdk: Option<&str>) {
        for in_sdk in self.servers.iter_mut().filter_map(|e| e.in_sdk.as_mut()) {
            in_sdk.sdk = sdk.map(str::to_owned);
        }
    }

    /// The server of `mode`, if one is on: its own, not the one beside it.
    #[cfg(test)]
    pub fn for_mode(&self, mode: Mode) -> Option<&Entry> {
        self.of_mode(mode, false)
    }

    /// The server of `mode` that stands beside its own, if `beside`, or its own.
    fn of_mode(&self, mode: Mode, beside: bool) -> Option<&Entry> {
        self.servers
            .iter()
            .find(|entry| entry.beside == beside && entry.modes.contains(&mode))
    }

    /// The mode's own server of a buffer, as [`Lsp::all_for_file`] reads one.
    #[cfg(test)]
    pub fn for_file(
        &self,
        mode: Mode,
        path: &std::path::Path,
        interpreter: impl Fn() -> Option<&'static str>,
    ) -> Option<&Entry> {
        self.all_for_file(mode, path, interpreter)
            .find(|entry| !entry.beside)
    }

    /// The servers of a buffer of `mode` visiting `path`, whose first line names the interpreter
    /// `interpreter` gives, that are on and follow that file: the mode's own, which may skip some
    /// of its files (ADR 0192, Q5), then the one beside it.
    pub fn all_for_file(
        &self,
        mode: Mode,
        path: &std::path::Path,
        interpreter: impl Fn() -> Option<&'static str>,
    ) -> impl Iterator<Item = &Entry> {
        [false, true]
            .into_iter()
            .filter_map(move |beside| self.of_mode(mode, beside))
            .filter(move |entry| entry.follows(mode, path, &interpreter))
    }
}

/// The changes one `[lsp.servers.<name>]` names.
#[derive(Debug, Default)]
struct Change {
    name: String,
    at: usize,
    enabled: Option<bool>,
    modes: Option<Vec<Mode>>,
    command: Option<Vec<String>>,
    env: Option<Vec<String>>,
    options: Option<Value>,
}

/// `[lsp]`.
pub(super) fn lsp(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Lsp {
    let mut lsp = Lsp::default();
    let Some(entries) = table(value, "[lsp]", found) else {
        return lsp;
    };
    let mut changes = Vec::new();
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "start" => {
                if let Some(start) = start(value, found) {
                    lsp.start = start;
                }
            }
            "servers" => changes = servers(value, found),
            other => unknown(found, name.span().start, other, "[lsp]"),
        }
    }
    lsp.servers = apply(builtin(), changes, found);
    lsp
}

fn start(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<StartWhen> {
    match value.get_ref() {
        DeValue::String(text) if text == "trusted" => Some(StartWhen::Trusted),
        DeValue::String(text) if text == "manual" => Some(StartWhen::Manual),
        other => {
            let what = match other {
                DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
                other => type_name(other).to_owned(),
            };
            found.at(
                value.span().start,
                format_args!("[lsp] start takes \"trusted\" or \"manual\", not {what}"),
            );
            None
        }
    }
}

/// `[lsp.servers]`'s tables, in the file's order.
fn servers(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<Change> {
    let Some(entries) = table(value, "[lsp.servers]", found) else {
        return Vec::new();
    };
    if entries.len() > MAX_SERVERS {
        found.at(
            value.span().start,
            format_args!("[lsp.servers] takes at most {MAX_SERVERS} servers"),
        );
        return Vec::new();
    }
    let mut changes = Vec::new();
    for (name, value) in entries {
        let key = name.get_ref().as_ref();
        let plain = !key.is_empty()
            && key.len() <= MAX_NAME
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        if !plain {
            found.at(
                name.span().start,
                format_args!(
                    "a server's name takes letters, digits, -, _ and ., at most {MAX_NAME}, not {}",
                    quoted(cut(key))
                ),
            );
            continue;
        }
        if let Some(change) = server(key, name.span().start, value, found) {
            changes.push(change);
        }
    }
    changes
}

/// One `[lsp.servers.<name>]`.
fn server(
    name: &str,
    at: usize,
    value: &Spanned<DeValue<'_>>,
    found: &mut Found,
) -> Option<Change> {
    let label = format!("[lsp.servers.{name}]");
    let entries = table(value, &label, found)?;
    let mut change = Change {
        name: name.to_owned(),
        at,
        ..Change::default()
    };
    for (key, value) in entries {
        match key.get_ref().as_ref() {
            "enabled" => change.enabled = switch(value, &label, "enabled", found),
            "modes" => change.modes = modes(value, &label, found),
            "command" => change.command = command(value, &label, found),
            "env" => change.env = Some(env_names(value, &label, found)),
            "options" => change.options = options(value, &label, found),
            other => unknown(found, key.span().start, other, &label),
        }
    }
    Some(change)
}

/// `modes`: names of [`MODES`] but `fundamental`, at least one.
fn modes(value: &Spanned<DeValue<'_>>, label: &str, found: &mut Found) -> Option<Vec<Mode>> {
    let DeValue::Array(names) = value.get_ref() else {
        found.at(
            value.span().start,
            format_args!(
                "{label} modes takes a list of modes, such as [\"toml\"], not {}",
                type_name(value.get_ref())
            ),
        );
        return None;
    };
    let mut kept = Vec::new();
    for name in names {
        let mode = match name.get_ref() {
            DeValue::String(text) => MODES
                .iter()
                .find(|(known, mode)| *known == text.as_ref() && *mode != Mode::Fundamental)
                .map(|(_, mode)| *mode),
            _ => None,
        };
        match mode {
            Some(mode) if !kept.contains(&mode) => kept.push(mode),
            Some(_) => {}
            None => found.at(
                name.span().start,
                format_args!("{label} modes takes {}, skipped", server_mode_names()),
            ),
        }
    }
    (!kept.is_empty()).then_some(kept)
}

/// `command`: a program, a name on `PATH` or an absolute path, then its arguments.
fn command(value: &Spanned<DeValue<'_>>, label: &str, found: &mut Found) -> Option<Vec<String>> {
    let refuse = |found: &mut Found, what: &str| {
        found.at(
            value.span().start,
            format_args!("{label} command takes a list of words, the program first: {what}"),
        );
        None
    };
    let DeValue::Array(words) = value.get_ref() else {
        return refuse(found, type_name(value.get_ref()));
    };
    if words.is_empty() || words.len() > MAX_WORDS {
        return refuse(found, &format!("from 1 to {MAX_WORDS} words"));
    }
    let mut kept = Vec::with_capacity(words.len());
    for word in words {
        match word.get_ref() {
            DeValue::String(text) if text.len() <= MAX_WORD && !text.contains('\0') => {
                kept.push(text.as_ref().to_owned());
            }
            _ => return refuse(found, &format!("words of at most {MAX_WORD} bytes")),
        }
    }
    let program = std::path::Path::new(&kept[0]);
    let plain = program.file_name() == Some(program.as_os_str());
    if !plain && !program.is_absolute() {
        return refuse(found, "the program is a name on PATH or an absolute path");
    }
    Some(kept)
}

/// `options`: a table, as JSON.
fn options(value: &Spanned<DeValue<'_>>, label: &str, found: &mut Found) -> Option<Value> {
    let DeValue::Table(entries) = value.get_ref() else {
        found.at(
            value.span().start,
            format_args!(
                "{label} options takes a table, not {}",
                type_name(value.get_ref())
            ),
        );
        return None;
    };
    match table_json(entries, 0) {
        Ok(json) => Some(json),
        Err(why) => {
            found.at(
                value.span().start,
                format_args!("{label} options {why}, skipped"),
            );
            None
        }
    }
}

fn table_json(entries: &DeTable<'_>, depth: usize) -> Result<Value, String> {
    let mut map = Map::new();
    for (key, value) in entries {
        map.insert(
            key.get_ref().to_string(),
            json_of(value.get_ref(), depth + 1)?,
        );
    }
    Ok(Value::Object(map))
}

/// `value` as JSON: a date as its text, and no number JSON cannot hold.
fn json_of(value: &DeValue<'_>, depth: usize) -> Result<Value, String> {
    if depth > MAX_DEPTH {
        return Err(format!("nests more than {MAX_DEPTH} deep"));
    }
    Ok(match value {
        DeValue::String(text) => Value::String(text.to_string()),
        DeValue::Integer(n) => i64::from_str_radix(n.as_str(), n.radix())
            .map(Value::from)
            .map_err(|_| format!("holds a number out of range: {}", cut(n)))?,
        DeValue::Float(n) => n
            .as_str()
            .parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number)
            .ok_or_else(|| format!("holds a number JSON cannot: {}", cut(n)))?,
        DeValue::Boolean(on) => Value::Bool(*on),
        DeValue::Datetime(at) => Value::String(at.to_string()),
        DeValue::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| json_of(item.get_ref(), depth + 1))
                .collect::<Result<_, _>>()?,
        ),
        DeValue::Table(entries) => table_json(entries, depth)?,
    })
}

/// The table after `changes`, in the file's order: each changes the built-in entry of its
/// name, or adds one. Each mode then keeps the first entry that names it, the person's before
/// the built-in ones; a later one of the person's is reported.
fn apply(mut entries: Vec<Entry>, changes: Vec<Change>, found: &mut Found) -> Vec<Entry> {
    let mut mine: Vec<Entry> = Vec::new();
    let mut off: Vec<String> = Vec::new();
    for change in changes {
        let existing = entries.iter().position(|entry| entry.name == change.name);
        if change.enabled == Some(false) {
            mine.retain(|kept| kept.name != change.name);
            off.push(change.name);
            continue;
        }
        let mut entry = match existing {
            Some(index) => entries[index].clone(),
            None => entry(&change.name, &[], &[]),
        };
        if let Some(modes) = change.modes {
            entry.modes = modes;
        }
        if let Some(command) = change.command {
            entry.command = command;
            // A command of the person's is looked for where it says, on `PATH` or at its path.
            entry.in_project.clear();
            entry.when_there = None;
            entry.in_sdk = None;
            entry.also_in = AlsoIn::Nowhere;
        }
        if let Some(env) = change.env {
            for name in env {
                if !entry.env.contains(&name) {
                    entry.env.push(name);
                }
            }
        }
        if let Some(options) = &change.options {
            let base = entry
                .options
                .get_or_insert_with(|| Value::Object(Map::new()));
            oso_lsp::protocol::merge(base, options);
        }
        if entry.command.is_empty() || entry.modes.is_empty() {
            found.at(
                change.at,
                format_args!(
                    "[lsp.servers.{}] needs a command and modes, skipped",
                    change.name
                ),
            );
            continue;
        }
        if let Some(clash) = mine.iter().find(|kept| kept.clashes(&entry)) {
            found.at(
                change.at,
                format_args!(
                    "[lsp.servers.{}] names a mode [lsp.servers.{}] has already, skipped",
                    change.name, clash.name
                ),
            );
            continue;
        }
        if let Some(index) = existing {
            entries.remove(index);
        }
        mine.retain(|kept| kept.name != entry.name);
        mine.push(entry);
    }
    entries.retain(|entry| !off.contains(&entry.name));
    // The person's entries win the modes they name, from the modes' own servers only: one that
    // stands beside those stays (ADR 0347, step 6).
    entries.retain(|entry| !mine.iter().any(|kept| kept.clashes(entry)));
    mine.extend(entries);
    mine
}
