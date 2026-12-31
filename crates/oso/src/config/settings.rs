//! The file's settings: the theme, the visual aids, the agent channel at launch (ADR 0108),
//! migemo in isearch and jumps (ADR 0116). Jumps' keys and timeout are in `jump` (ADR 0116), how
//! hosted sessions start is in `sessions` (ADR 0121), indentation's in `indentation` (ADR 0115),
//! a save's in `save` (ADR 0113, ADR 0216), and terminals' in `terminal` (ADR 0120).
//! Each is `None` where the file leaves it out or gives a bad value, so the caller keeps its own.
//!
//! Must not depend on: `app` or `dispatch`; applying a setting, and when, is the caller's
//! (ADR 0108's "Settings and run-time choices").

use toml::Spanned;
use toml::de::DeValue;

use super::indentation::{Indent, Modes};
use super::paths::user_path;
use super::problems::{Found, quoted};
use super::save::Save;
use super::{table, type_name, unknown};

#[cfg(test)]
pub(super) use super::sessions::MAX_ENV_NAMES;
pub use super::sessions::Sessions;

/// Every setting the file holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// `[theme]`.
    pub theme: ThemeSetting,
    /// `[aids]`.
    pub aids: Aids,
    /// `[ui]` (ADR 0231).
    pub ui: super::Ui,
    /// `[agent-channel] start`: whether the channel starts at launch (ADR 0085).
    pub agent_channel_start: Option<bool>,
    /// `[save]`.
    pub save: Save,
    /// `[search]` (ADR 0116).
    pub search: Search,
    /// `[jump]`.
    pub jump: super::jump::Jump,
    /// `[key-list]` (ADR 0117, step 6).
    pub key_list: super::KeyList,
    /// `[editing]` (ADR 0218).
    pub editing: super::editing::Editing,
    /// `[org]` (ADR 0237).
    pub org: super::org::Org,
    /// `[indent]` (ADR 0115).
    pub indent: Indent,
    /// `[modes.<mode>]`'s indentation (ADR 0115).
    pub modes: Modes,
    /// `[sessions]` (ADR 0121).
    pub sessions: Sessions,
    /// `[terminal]` (ADR 0120).
    pub terminal: super::Terminal,
    /// `[spaces]` (ADR 0136).
    pub spaces: super::spaces::Spaces,
    /// `[lsp]`, and the table of language servers it leads to (ADR 0138).
    pub lsp: super::lsp::Lsp,
    /// `[git]` (ADR 0127, step 1b).
    pub git: super::git::GitSettings,
    /// `[dictation]` (ADR 0175).
    pub dictation: super::dictation::Dictation,
    /// `[jejeje]` (ADR 0191).
    pub jejeje: super::jejeje::Jejeje,
    /// `[enghi]` (ADR 0191).
    pub enghi: super::enghi::Enghi,
    /// `[device]` (ADR 0380).
    pub device: super::device::Device,
    /// `[flutter]` (ADR 0343).
    pub flutter: super::flutter::Flutter,
    /// `[sql]` (ADR 0348).
    pub sql: super::sql::Sql,
    /// `[run]` (ADR 0361).
    pub run: super::run::RunSettings,
    /// `[debug]` (ADR 0371).
    pub debug: super::debug::DebugSettings,
    /// `[projects]` (ADR 0197).
    pub projects: super::projects::Projects,
    /// `[browser]`: the CEF updater's daily look, and how many hidden pages stay open (ADR 0206).
    pub browser: super::Browser,
}

/// `[search]`: how isearch and jumps search (ADR 0116).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    /// `migemo`: whether a search starts with migemo on.
    pub migemo: Option<bool>,
    /// `migemo-dictionary`: the file migemo takes words from, as written: an absolute path,
    /// or one starting with `~/`.
    pub migemo_dictionary: Option<String>,
}

/// The longest `[search] migemo-dictionary` path, in bytes.
pub(super) const MAX_DICTIONARY_PATH: usize = 4096;

/// `[theme]`: built-in themes, by name (ADR 0089).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeSetting {
    /// `default`: the theme to start in, until a choice made at run time.
    pub default: Option<String>,
    /// `pair`: the two themes `toggle-theme` switches between.
    pub pair: Option<[String; 2]>,
    /// `font`: whether the text is drawn in the font a theme names (ADR 0376).
    pub font: Option<bool>,
}

/// `[aids]`: the visual aids at start (ADR 0097).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Aids {
    pub whitespace: Option<bool>,
    pub current_line: Option<bool>,
    pub flash: Option<bool>,
    pub line_numbers: Option<bool>,
}

/// `[theme]`, with each name one of `themes`.
pub(super) fn theme(
    value: &Spanned<DeValue<'_>>,
    themes: &[&str],
    found: &mut Found,
) -> ThemeSetting {
    let mut theme = ThemeSetting::default();
    let Some(entries) = table(value, "[theme]", found) else {
        return theme;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "default" => theme.default = theme_name(value, "default", themes, found),
            "pair" => theme.pair = pair(value, themes, found),
            "font" => theme.font = switch(value, "[theme]", "font", found),
            other => unknown(found, name.span().start, other, "[theme]"),
        }
    }
    theme
}

/// The two themes of `[theme] pair`, different and known.
fn pair(value: &Spanned<DeValue<'_>>, themes: &[&str], found: &mut Found) -> Option<[String; 2]> {
    let refuse = |found: &mut Found| {
        found.at(
            value.span().start,
            format_args!(
                "[theme] pair takes a list of two themes' names, such as [\"dusk\", \"light\"]"
            ),
        );
        None
    };
    let DeValue::Array(names) = value.get_ref() else {
        return refuse(found);
    };
    let [first, second] = &names[..] else {
        return refuse(found);
    };
    let first = theme_name(first, "pair", themes, found);
    let second = theme_name(second, "pair", themes, found);
    let (first, second) = (first?, second?);
    if first == second {
        found.at(
            value.span().start,
            format_args!("[theme] pair names {} twice", quoted(&first)),
        );
        return None;
    }
    Some([first, second])
}

/// A built-in theme's name, given for `[theme] key`.
fn theme_name(
    value: &Spanned<DeValue<'_>>,
    key: &str,
    themes: &[&str],
    found: &mut Found,
) -> Option<String> {
    let at = value.span().start;
    let DeValue::String(name) = value.get_ref() else {
        found.at(
            at,
            format_args!(
                "[theme] {key} takes a theme's name, not {}",
                type_name(value.get_ref())
            ),
        );
        return None;
    };
    if !themes.contains(&name.as_ref()) {
        found.at(
            at,
            format_args!("[theme] {key}: no built-in theme is named {}", quoted(name)),
        );
        return None;
    }
    Some(name.as_ref().to_owned())
}

/// `[aids]`.
pub(super) fn aids(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Aids {
    let mut aids = Aids::default();
    let Some(entries) = table(value, "[aids]", found) else {
        return aids;
    };
    for (name, value) in entries {
        let key = name.get_ref().as_ref();
        let slot = match key {
            "whitespace" => &mut aids.whitespace,
            "current-line" => &mut aids.current_line,
            "flash" => &mut aids.flash,
            "line-numbers" => &mut aids.line_numbers,
            other => {
                unknown(found, name.span().start, other, "[aids]");
                continue;
            }
        };
        *slot = switch(value, "[aids]", key, found);
    }
    aids
}

/// `[agent-channel] start`.
pub(super) fn agent_channel(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<bool> {
    let entries = table(value, "[agent-channel]", found)?;
    let mut start = None;
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "start" => start = switch(value, "[agent-channel]", "start", found),
            other => unknown(found, name.span().start, other, "[agent-channel]"),
        }
    }
    start
}

/// `[search]`.
pub(super) fn search(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Search {
    let mut search = Search::default();
    let Some(entries) = table(value, "[search]", found) else {
        return search;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "migemo" => search.migemo = switch(value, "[search]", "migemo", found),
            "migemo-dictionary" => {
                let label = "[search] migemo-dictionary";
                search.migemo_dictionary =
                    user_path(value, label, "a file's", MAX_DICTIONARY_PATH, found);
            }
            other => unknown(found, name.span().start, other, "[search]"),
        }
    }
    search
}

/// A setting that is `true` or `false`.
pub(super) fn switch(
    value: &Spanned<DeValue<'_>>,
    table: &str,
    key: &str,
    found: &mut Found,
) -> Option<bool> {
    if let DeValue::Boolean(on) = value.get_ref() {
        return Some(*on);
    }
    found.at(
        value.span().start,
        format_args!(
            "{table} {key} takes true or false, not {}",
            type_name(value.get_ref())
        ),
    );
    None
}
