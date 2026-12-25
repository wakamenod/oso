//! `[sessions.notify]`'s `sound`, `volume`, `repeat` and `most`: the sound for what waits (ADR 0358).
//!
//! Must not depend on: `app` or `dispatch`; applying a setting is the caller's.
//!
//! A sound is one of oso's own, by its name: no setting names a file.

use std::time::Duration;

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::{type_name, whole_in};
use crate::sessions::ringing::{BEAT, Rules};
use crate::sessions::tone::{Chosen, PHRASES};

/// The longest `repeat`, in seconds, and the largest `most`.
const MOST_SECONDS: u64 = 3600;
const MOST_TIMES: u32 = 1000;

/// Reads `key` of `[sessions.notify]` into `rules`, if it is one of the sound's; one wrong is said and
/// keeps its default.
pub(super) fn read(
    key: &str,
    value: &Spanned<DeValue<'_>>,
    rules: &mut Rules,
    found: &mut Found,
) -> bool {
    match key {
        "sound" => rules.tones = tones(value, found).unwrap_or(rules.tones),
        "volume" => rules.volume = volume(value, found).unwrap_or(rules.volume),
        "repeat" => rules.repeat = repeat(value, found).unwrap_or(rules.repeat),
        "most" => {
            let takes = format!(
                "[sessions.notify] most takes a number from 1 to {MOST_TIMES}, or 0 for no limit"
            );
            if let Some(most) = whole_in(value, found, 0..=MOST_TIMES, &takes) {
                rules.most = (most > 0).then_some(most);
            }
        }
        _ => return false,
    }
    true
}

/// `sound`: the sounds chosen. A name in a list that is none is said, and the others stand.
fn tones(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Chosen> {
    let mut one = |value: &Spanned<DeValue<'_>>, listed: bool| {
        let what = match value.get_ref() {
            DeValue::String(name) => match name.as_ref() {
                "none" if !listed => return Some(Chosen::default()),
                "all" if !listed => return Some(Chosen::all()),
                name => match Chosen::named(name) {
                    Some(tone) => return Some(tone),
                    None => quoted(&cut(name)).to_string(),
                },
            },
            other => type_name(other).to_owned(),
        };
        let names: Vec<_> = PHRASES.iter().map(|phrase| phrase.name).collect();
        let names = names.join(", ");
        let takes = match listed {
            true => format!("a list of {names}"),
            false => format!("\"none\", \"all\", a list or one of {names}"),
        };
        found.at(
            value.span().start,
            format_args!("[sessions.notify] sound takes {takes}, not {what}"),
        );
        None
    };
    let DeValue::Array(listed) = value.get_ref() else {
        return one(value, false);
    };
    let known = listed.iter().filter_map(|value| one(value, true));
    Some(known.fold(Chosen::default(), Chosen::and))
}

/// `volume`, in thousandths.
fn volume(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<u16> {
    let (number, what) = match value.get_ref() {
        DeValue::Float(n) => (n.as_str().parse::<f64>().ok(), cut(n.as_str()).to_string()),
        DeValue::Integer(n) => (n.as_str().parse::<f64>().ok(), cut(n.as_str()).to_string()),
        other => (None, type_name(other).to_owned()),
    };
    let Some(number) = number.filter(|number| (0.0..=1.0).contains(number)) else {
        found.at(
            value.span().start,
            format_args!("[sessions.notify] volume takes a number from 0 to 1, not {what}"),
        );
        return None;
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "from 0 to 1000"
    )]
    Some((number * 1000.0).round() as u16)
}

/// `repeat`, in seconds; `Some(None)` for 0, one sound for each new wait.
#[expect(clippy::option_option, reason = "wrong, never again, or how long")]
fn repeat(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Option<Duration>> {
    let least = BEAT.as_secs();
    let takes = format!(
        "[sessions.notify] repeat takes seconds from {least} to {MOST_SECONDS}, or 0 for one sound only"
    );
    if matches!(value.get_ref(), DeValue::Integer(n) if n.as_str() == "0") {
        return Some(None);
    }
    whole_in(value, found, least..=MOST_SECONDS, &takes).map(|s| Some(Duration::from_secs(s)))
}
