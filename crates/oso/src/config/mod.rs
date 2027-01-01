//! The user configuration file, `config.toml`, from its text to the user's keymaps and settings
//! (ADR 0108, ADR 0110), with the line `C-c ?` says of a session's keys (ADR 0132). Only what the file says: nothing in it can run anything, and it names
//! only registered commands, built-in themes and values of the types below.
//!
//! Must not depend on: `app`, `dispatch` or winit; the dispatcher takes the keymap it builds.
//!
//! [`parse`] and the files under it do no I/O: text in, a finished value out, so they run on any
//! thread and their tests need no files. `watch` is the thread that reads the file, at start and
//! when it changes, and parses it. `outcome`, `in_force` and `changes` say what that comes to.
//! `trust` reads and writes the record of trusted projects beside it, as `watch` reads the file
//! (ADR 0114).
//! `agent_rules` reads the local agent rules file beside it on the same thread (ADR 0121).
//! `checked` reads each of them, and a file the configuration names (migemo's dictionary,
//! ADR 0116), with ADR 0108's checks.
//!
//! - A syntax error rejects the whole file: no keys and no settings, and every syntax error is
//!   a problem.
//! - Otherwise each entry that is wrong is skipped with a problem, and the rest applies.
//!   Unknown tables and names are skipped too, so a file written for a newer oso still loads.

mod agent_rules;
mod browser;
mod changes;
mod checked;
mod claude_settings;
mod debug;
mod defaults;
mod device;
mod dictation;
mod editing;
mod enghi;
mod flutter;
mod git;
mod in_force;
mod indentation;
mod jejeje;
mod jump;
mod key_list;
mod keys;
mod launch_only;
mod lsp;
mod menus;
mod modes;
mod org;
mod outcome;
mod paths;
mod problems;
mod projects;
mod run;
mod save;
mod session_driver;
mod session_mode;
mod session_sound;
mod session_wake;
mod session_widths;
mod sessions;
mod settings;
mod snippets;
mod source;
mod spaces;
mod sql;
mod terminal;
mod trust;
mod ui;
mod watch;

use std::fmt;

use oso_core::command::Registry;
use oso_core::keymap::Keymap;
use oso_core::menu::Menus;
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::bindings;

pub use agent_rules::RulesReport;
pub use browser::{Browser, BrowserStart, OwnExtension};
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub use browser::{EVERY_SITE, read_site_entry};
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(crate) use browser::{is_id, is_package};
pub use changes::{Changes, Look};
pub use checked::read_checked;
#[cfg(all(test, unix))]
pub use debug::DebugProject;
pub use debug::{DebugSettings, OwnAdapter};
pub use device::Device;
pub use dictation::Dictation;
pub use enghi::Enghi;
pub use flutter::Flutter;
pub use git::GitSettings;
pub use in_force::{InForce, JUMP_TIMEOUT};
pub(crate) use jejeje::typed_run;
pub use jejeje::{Jejeje, RunCommand};
pub use key_list::{DELAY as KEY_LIST_DELAY, KeyList};
pub use launch_only::{AgentStarts, LaunchOnly, next_launch};
pub use lsp::{
    AlsoIn, Entry as LspEntry, Helper, InProject, Keeps, Lsp, Needs, StartWhen, WhenThere, Withheld,
};
pub use modes::{MODE_COUNT, MODES};
pub use outcome::{group_writes_note, outcome};
pub use paths::expand;
pub use problems::Problem;
pub use projects::Projects;
pub use run::{OwnCommand, OwnProject, OwnTests, Part, Reads, RunSettings};
pub use session_driver::AgentDrivers;
pub use settings::Settings;
pub use snippets::{OwnSnippets, SnippetsReport, new as new_snippet};
#[cfg(test)]
pub use source::FILE_NAME;
pub use source::Source;
pub use spaces::{Spaces, SpacesNaming};
pub use sql::Sql;
pub use terminal::Terminal;
pub use trust::{Record, TRUST_FILE_NAME, TrustFile};
pub use ui::Ui;
pub use watch::{Reader, Report};

use problems::{Found, MAX_QUOTED, quoted};

/// What a configuration file holds, and what is wrong in it.
#[derive(Debug)]
pub struct Loaded {
    /// The user's keymap, empty if the file binds no keys. `None` if the file was rejected, and
    /// then nothing in it applies: what was in force stays (ADR 0108).
    pub keys: Option<Keymap>,
    /// The user's keys of a session's terminal, from `[keys.session]` (ADR 0132). `None` if the
    /// file was rejected.
    pub session: Option<SessionKeys>,
    /// The menus in force: the built-in ones with what the file adds, replaces and removes
    /// (ADR 0117). `None` if the file was rejected.
    pub menus: Option<Menus>,
    /// The settings the file gives. All unset if it was rejected.
    pub settings: Settings,
    /// What is wrong, in the order of the file: the first [`MAX_PROBLEMS`](problems::MAX_PROBLEMS)
    /// problems.
    pub problems: Vec<Problem>,
    /// How many problems there were after those.
    pub more: usize,
}

/// The user's keys of a session's terminal, and what `C-c ?` says with them (ADR 0132).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SessionKeys {
    /// The keys from `[keys.session]`, empty without any.
    pub keys: Keymap,
    /// What `C-c ?` says with them over the defaults; `None` says the default line.
    pub help: Option<String>,
}

impl Loaded {
    /// Whether a syntax error rejected the whole file.
    #[cfg(test)]
    pub fn rejected(&self) -> bool {
        self.keys.is_none()
    }
}

/// The built-in parts of oso a file is read against.
#[derive(Clone, Copy)]
pub struct Builtin<'b> {
    /// The commands it may name.
    pub registry: &'b Registry,
    /// The default keys its keys are checked against.
    pub defaults: &'b Keymap,
    /// A session's terminal's default keys, which its `[keys.session]` is checked against
    /// (ADR 0132).
    pub session: &'b Keymap,
    /// The built-in menus it may replace or remove.
    pub menus: &'b Menus,
    /// The built-in themes' names.
    pub themes: &'b [&'b str],
}

/// Parses `text`, the file's contents, and builds the user's keymap and the menus over what is
/// built in. Never panics, whatever the text.
pub fn parse(text: &str, builtin: Builtin<'_>) -> Loaded {
    let mut found = Found::default();
    let (keys, session, menus, settings) = match DeTable::parse(text) {
        Ok(root) => {
            let (keys, menus, settings) = apply(root.get_ref(), builtin, &mut found);
            tear_down(root.into_inner());
            let help =
                bindings::session_help(builtin.session, &keys.session, builtin.registry, &menus);
            let session = SessionKeys {
                keys: keys.session,
                help: Some(help),
            };
            (Some(keys.global), Some(session), Some(menus), settings)
        }
        Err(first) => {
            syntax_errors(text, &first, &mut found);
            (None, None, None, Settings::default())
        }
    };
    let (problems, more) = found.placed(text);
    Loaded {
        keys,
        session,
        menus,
        settings,
        problems,
        more,
    }
}

/// The stack a thread that calls [`parse`] needs. The parser bounds a key at 80 parts and the
/// nesting of inline tables and arrays at 80, but a dotted key in each nested inline table
/// multiplies the two: a file of a few KiB nests some 6,500 tables, and dropping nested tables
/// recurses. [`parse`] drops what it holds a level at a time; what the parser drops itself, when
/// it rejects a file of any size, took up to 2 MiB in debug and release builds. This is four
/// times that.
pub const STACK: usize = 8 * 1024 * 1024;

/// The largest file whose every syntax error is reported. The parser keeps each one it finds,
/// a few hundred bytes apiece, and a crafted file can hold one every other byte: a larger file
/// reports its first only (ADR 0110).
const RECOVER_UP_TO: usize = 64 * 1024;

/// The syntax errors of `text`, which does not parse: every one, or for a file over
/// [`RECOVER_UP_TO`], the `first`.
fn syntax_errors(text: &str, first: &toml::de::Error, found: &mut Found) {
    // `message`, not `Display`, which finds the error's line by reading the file from the start.
    let at = |error: &toml::de::Error| error.span().map_or(0, |span| span.start);
    if text.len() > RECOVER_UP_TO {
        found.syntax(at(first), first.message());
        found.at(
            at(first),
            format_args!(
                "a file over {} KiB reports only its first syntax error",
                RECOVER_UP_TO / 1024
            ),
        );
        return;
    }
    let (root, errors) = DeTable::parse_recoverable(text);
    for error in &errors {
        found.syntax(at(error), error.message());
    }
    tear_down(root.into_inner());
}

/// The user's keymaps, the menus and the settings from the tables of a file that parsed. The
/// menus come first, so that a key can name one whatever the order of the tables.
fn apply(
    root: &DeTable<'_>,
    builtin: Builtin<'_>,
    found: &mut Found,
) -> (keys::UserKeymaps, Menus, Settings) {
    let Builtin {
        registry,
        defaults,
        session,
        themes,
        ..
    } = builtin;
    let defaults = keys::Defaults {
        global: defaults,
        session,
    };
    let mut user = keys::UserKeymaps::default();
    let mut settings = Settings::default();
    let menus = root
        .iter()
        .find(|(name, _)| name.get_ref() == "menus")
        .map_or_else(
            || builtin.menus.clone(),
            |(_, value)| menus::menus(value, registry, builtin.menus, found),
        );
    for (name, value) in root {
        match name.get_ref().as_ref() {
            "menus" => {}
            "keys" => user = keys::keys(value, registry, &menus, defaults, found),
            "theme" => settings.theme = settings::theme(value, themes, found),
            "aids" => settings.aids = settings::aids(value, found),
            "ui" => settings.ui = ui::ui(value, found),
            "agent-channel" => settings.agent_channel_start = settings::agent_channel(value, found),
            "save" => settings.save = save::save(value, found),
            "search" => settings.search = settings::search(value, found),
            "jump" => settings.jump = jump::jump(value, found),
            "key-list" => settings.key_list = key_list::key_list(value, found),
            "editing" => settings.editing = editing::editing(value, found),
            "org" => settings.org = org::org(value, found),
            "indent" => settings.indent = indentation::indent(value, found),
            "modes" => settings.modes = indentation::modes(value, found),
            "sessions" => settings.sessions = sessions::sessions(value, found),
            "terminal" => settings.terminal = terminal::terminal(value, found),
            "spaces" => settings.spaces = spaces::spaces(value, found),
            "lsp" => settings.lsp = lsp::lsp(value, found),
            "git" => settings.git = git::git(value, found),
            "dictation" => settings.dictation = dictation::dictation(value, found),
            "jejeje" => settings.jejeje = jejeje::jejeje(value, found),
            "enghi" => settings.enghi = enghi::enghi(value, found),
            "device" => settings.device = device::device(value, found),
            "flutter" => settings.flutter = flutter::flutter(value, found),
            "sql" => settings.sql = sql::sql(value, found),
            "run" => settings.run = run::run(value, found),
            "debug" => settings.debug = debug::debug(value, found),
            "projects" => settings.projects = projects::projects(value, found),
            "browser" => settings.browser = browser::browser(value, found),
            other => found.at(
                name.span().start,
                format_args!("unknown table [{}], skipped", TableName(other)),
            ),
        }
    }
    // Once every table is read, whatever their order.
    settings.lsp.take_sdk(settings.flutter.sdk.as_deref());
    menus::unbind_removed_menus(&mut user.global, &menus, defaults.global);
    menus::unbind_removed_menus(&mut user.session, &menus, defaults.session);
    (user, menus, settings)
}

/// Drops parsed tables a level at a time, so that deep nesting needs no deep stack.
pub(crate) fn tear_down(root: DeTable<'_>) {
    let mut values = vec![DeValue::Table(root)];
    while let Some(mut value) = values.pop() {
        let inner: Box<dyn Iterator<Item = &mut Spanned<DeValue<'_>>>> = match &mut value {
            DeValue::Table(table) => Box::new(table.iter_mut().map(|(_, inner)| inner)),
            DeValue::Array(array) => Box::new(array.iter_mut()),
            _ => continue,
        };
        values
            .extend(inner.map(|inner| std::mem::replace(inner.get_mut(), DeValue::Boolean(false))));
    }
}

/// The table `value`, called `name` in a message if it is something else.
fn table<'v, 'i>(
    value: &'v Spanned<DeValue<'i>>,
    name: &str,
    found: &mut Found,
) -> Option<&'v DeTable<'i>> {
    if let DeValue::Table(table) = value.get_ref() {
        return Some(table);
    }
    found.at(value.span().start, format_args!("{name} must be a table"));
    None
}

/// A name unknown in `table`, which is skipped.
fn unknown(found: &mut Found, at: usize, name: &str, table: &str) {
    found.at(
        at,
        format_args!("unknown name {} in {table}, skipped", quoted(name)),
    );
}

/// What a TOML value is, for a message.
fn type_name(value: &DeValue<'_>) -> &'static str {
    match value {
        DeValue::String(_) => "a string",
        DeValue::Integer(_) | DeValue::Float(_) => "a number",
        DeValue::Boolean(_) => "true or false",
        DeValue::Datetime(_) => "a date",
        DeValue::Array(_) => "a list",
        DeValue::Table(_) => "a table",
    }
}

/// A table's name as TOML would write it: bare if it can be, quoted otherwise.
struct TableName<'n>(&'n str);

impl fmt::Display for TableName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.0;
        let bare = !name.is_empty()
            && name.len() <= MAX_QUOTED
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if bare {
            f.write_str(name)
        } else {
            quoted(name).fmt(f)
        }
    }
}

/// A whole number within `range`; any other value is refused with `takes` and what it was.
fn whole_in<T>(
    value: &Spanned<DeValue<'_>>,
    found: &mut Found,
    range: std::ops::RangeInclusive<T>,
    takes: &str,
) -> Option<T>
where
    T: TryFrom<i64> + PartialOrd,
{
    let refuse = |found: &mut Found, what: &dyn std::fmt::Display| {
        found.at(value.span().start, format_args!("{takes}, not {what}"));
        None
    };
    let DeValue::Integer(n) = value.get_ref() else {
        return refuse(found, &type_name(value.get_ref()));
    };
    let number = i64::from_str_radix(n.as_str(), n.radix())
        .ok()
        .and_then(|n| T::try_from(n).ok())
        .filter(|number| range.contains(number));
    match number {
        Some(number) => Some(number),
        None => refuse(found, &problems::cut(n)),
    }
}

#[cfg(test)]
mod debug_tests;
#[cfg(test)]
mod device_tests;
#[cfg(test)]
mod dictation_tests;
#[cfg(test)]
mod editing_tests;
#[cfg(test)]
mod enghi_tests;
#[cfg(test)]
mod jejeje_tests;
#[cfg(test)]
mod jump_tests;
#[cfg(test)]
mod keys_tests;
#[cfg(test)]
mod lsp_tests;
#[cfg(test)]
mod menus_tests;
#[cfg(test)]
mod org_tests;
#[cfg(test)]
mod projects_tests;
#[cfg(test)]
mod run_tests;
#[cfg(test)]
mod save_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod session_keys_tests;
#[cfg(test)]
mod sessions_tests;
#[cfg(test)]
mod spaces_tests;
#[cfg(test)]
mod sql_tests;
#[cfg(test)]
mod terminal_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;
