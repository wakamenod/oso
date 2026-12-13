//! `[sessions] wake`: the rule a worker's turn ends wake its space's orchestrator by, when it
//! was given none (ADR 0302, section 3).
//!
//! Must not depend on: `app` or the file system; a plain reading of one value.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::type_name;
use crate::sessions::wake::Rule;

/// `[sessions] wake`: one of the rules' names. Anything else is said, and the default holds.
pub(super) fn rule(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Rule> {
    if let DeValue::String(text) = value.get_ref()
        && let Some(rule) = Rule::parse(text)
    {
        return Some(rule);
    }
    let what = match value.get_ref() {
        DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
        other => type_name(other).to_owned(),
    };
    found.at(
        value.span().start,
        format_args!(
            "[sessions] wake takes \"end\", \"failure\", \"all\", \"quiet\" or \"none\", not {what}"
        ),
    );
    None
}
