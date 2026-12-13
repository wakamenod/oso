//! `[[browser.own_extensions]]` (ADR 0311): the person's own extensions, each a name, the ID
//! its developer key gives, and the path of the CRX3 package they packed with that key, at most
//! [`MOST_OWN`]. Read in every build; only a build with the browser loads them, from oso's
//! start, and only once the person said `y` to each.
//!
//! Must not depend on: `app` or the file system; nothing is looked at here.

use toml::Spanned;
use toml::de::DeValue;

use super::super::problems::{Found, cut, quoted};
use super::super::{table, type_name, unknown};
use super::EXTENSIONS;

/// The most own extensions taken; past them, the rest are skipped.
pub const MOST_OWN: usize = 4;
/// The longest name, in bytes.
const MOST_NAME: usize = 32;
/// The longest package path, in bytes.
const MOST_PATH: usize = 1024;
/// The table, as the person writes it.
const KEY: &str = "[[browser.own_extensions]]";

/// One of the person's own extensions, as `config.toml` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnExtension {
    /// `name`: ASCII letters, digits and `-`, at most 32 bytes, none of oso's extensions'.
    pub name: String,
    /// `id`: the ID its developer key gives, 32 letters from `a` to `p`.
    pub id: String,
    /// `package`: the package's path, absolute or from `~/`, with no control character.
    pub package: String,
    /// `agent_pages`: whether it also runs in the agents' pages (ADR 0311, Q5 (b)), which
    /// step O4 builds only if experiment E1 holds; until then it is said and does nothing.
    pub agent_pages: bool,
}

/// `own_extensions`' value: a list of tables, each [`OwnExtension`]'s keys. One that is broken
/// is said and skipped, as is one whose name or ID another took, and those past [`MOST_OWN`];
/// a value that is no list is said, and names none.
pub(super) fn own_extensions(
    value: &Spanned<DeValue<'_>>,
    found: &mut Found,
) -> Option<Vec<OwnExtension>> {
    let DeValue::Array(entries) = value.get_ref() else {
        found.at(
            value.span().start,
            format_args!(
                "{KEY} takes tables of name, id and package, not {}",
                type_name(value.get_ref())
            ),
        );
        return Some(Vec::new());
    };
    let mut kept: Vec<OwnExtension> = Vec::new();
    for entry in entries {
        let Some(own) = one(entry, found) else {
            continue;
        };
        let at = entry.span().start;
        if kept.len() == MOST_OWN {
            found.at(
                at,
                format_args!("{KEY} takes at most {MOST_OWN}; the rest are skipped"),
            );
            break;
        }
        if kept.iter().any(|k| k.name == own.name || k.id == own.id) {
            found.at(
                at,
                format_args!(
                    "{KEY} {} is skipped: another has its name or id",
                    quoted(&own.name)
                ),
            );
            continue;
        }
        kept.push(own);
    }
    Some(kept)
}

/// One table of `own_extensions`, if it is whole and right.
fn one(entry: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<OwnExtension> {
    let fields = table(entry, KEY, found)?;
    let (mut name, mut id, mut package, mut agent_pages) = (None, None, None, false);
    let mut whole = true;
    for (key, value) in fields {
        let at = value.span().start;
        let mut wrong = |what: &str| {
            found.at(at, format_args!("{KEY} {}", what));
            whole = false;
        };
        match (key.get_ref().as_ref(), value.get_ref()) {
            ("name", DeValue::String(text)) if is_name(text) => name = Some(text.to_string()),
            ("name", _) => wrong(&format!(
                "name takes ASCII letters, digits and -, at most {MOST_NAME} bytes, none of \
                 oso's extensions' names"
            )),
            ("id", DeValue::String(text)) if is_id(text) => id = Some(text.to_string()),
            ("id", _) => wrong("id takes the 32 letters from a to p its developer key gives"),
            ("package", DeValue::String(text)) if is_package(text) => {
                package = Some(text.to_string());
            }
            ("package", other) => wrong(&format!(
                "package takes an absolute path or one from ~/, at most {MOST_PATH} bytes, not {}",
                match other {
                    DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
                    other => type_name(other).to_owned(),
                }
            )),
            ("agent_pages", DeValue::Boolean(on)) => agent_pages = *on,
            ("agent_pages", _) => wrong("agent_pages takes true or false"),
            (other, _) => unknown(found, key.span().start, other, KEY),
        }
    }
    if !whole {
        return None;
    }
    if let (Some(name), Some(id), Some(package)) = (&name, &id, &package) {
        return Some(OwnExtension {
            name: name.clone(),
            id: id.clone(),
            package: package.clone(),
            agent_pages,
        });
    }
    let missing: Vec<&str> = [("name", name.is_none()), ("id", id.is_none())]
        .into_iter()
        .chain([("package", package.is_none())])
        .filter_map(|(key, missing)| missing.then_some(key))
        .collect();
    found.at(
        entry.span().start,
        format_args!("{KEY} is skipped: it has no {}", missing.join(", no ")),
    );
    None
}

/// Whether `name` is one: ASCII letters, digits and `-`, at most [`MOST_NAME`] bytes, none of
/// oso's own extensions'.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MOST_NAME
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !EXTENSIONS.contains(&name)
        && !super::is_probe(name)
}

/// Whether `id` is an extension's ID: 32 letters from `a` to `p`.
pub(crate) fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Whether `path` names a package: absolute, or from `~/`, at most [`MOST_PATH`] bytes, with
/// no control character, so that the record of the person's `y` keeps it on one line.
pub(crate) fn is_package(path: &str) -> bool {
    (path.starts_with('/') || path.starts_with("~/"))
        && path.len() <= MOST_PATH
        && !path.chars().any(char::is_control)
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
