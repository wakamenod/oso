//! `[key-list]`: the list of a prefix key's keys that shows when the next key waits (ADR 0117,
//! step 6): whether it shows, after how long, and the words a key is labelled with.
//!
//! Must not depend on: `app` or the file system; these read strings alone.

use std::time::Duration;

use oso_core::key::{KeyPress, KeySequence};
use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::settings::switch;
use super::{table, type_name, unknown};

/// How long a prefix key waits before its list shows, unless `delay` says (ADR 0117, Q26).
pub const DELAY: Duration = Duration::from_secs(1);

/// What `delay` takes, in seconds.
const DELAY_SECONDS: std::ops::RangeInclusive<f64> = 0.0..=10.0;

/// The most labels `[key-list.labels]` keeps; the rest are skipped with a message.
const MAX_LABELS: usize = 256;

/// The longest label, in characters.
const MAX_LABEL: usize = 64;

/// `[key-list]`, with the compiled-in values where the file gives none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyList {
    /// `enabled`: whether the list shows at all; `true` unless set.
    pub enabled: bool,
    /// `delay`: how long a prefix key waits with no next key before its list shows.
    pub delay: Duration,
    /// `[key-list.labels]`: the keys of a command, a prefix or a menu, and the words that stand
    /// for what oso says of them, as the file gives them.
    pub labels: Vec<(Vec<KeyPress>, String)>,
}

impl Default for KeyList {
    fn default() -> Self {
        Self {
            enabled: true,
            delay: DELAY,
            labels: Vec::new(),
        }
    }
}

/// `[key-list]`.
pub(super) fn key_list(value: &Spanned<DeValue<'_>>, found: &mut Found) -> KeyList {
    let mut list = KeyList::default();
    let Some(entries) = table(value, "[key-list]", found) else {
        return list;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "enabled" => {
                list.enabled =
                    switch(value, "[key-list]", "enabled", found).unwrap_or(list.enabled);
            }
            "delay" => list.delay = delay(value, found).unwrap_or(list.delay),
            "labels" => list.labels = labels(value, found),
            other => unknown(found, name.span().start, other, "[key-list]"),
        }
    }
    list
}

/// `[key-list] delay`: seconds, a whole number or not, from 0 to 10.
fn delay(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Duration> {
    let seconds = match value.get_ref() {
        DeValue::Integer(n) => i64::from_str_radix(n.as_str(), n.radix())
            .ok()
            .and_then(|n| i32::try_from(n).ok())
            .map_or(f64::INFINITY, f64::from),
        DeValue::Float(n) => n.as_str().parse().unwrap_or(f64::NAN),
        other => {
            let what = type_name(other);
            found.at(
                value.span().start,
                format_args!("[key-list] delay takes a number of seconds from 0 to 10, not {what}"),
            );
            return None;
        }
    };
    if !DELAY_SECONDS.contains(&seconds) {
        let spelled = match value.get_ref() {
            DeValue::Integer(n) => cut(n.as_str()).to_string(),
            DeValue::Float(n) => cut(n.as_str()).to_string(),
            _ => String::new(),
        };
        found.at(
            value.span().start,
            format_args!("[key-list] delay takes a number of seconds from 0 to 10, not {spelled}"),
        );
        return None;
    }
    Some(Duration::from_secs_f64(seconds))
}

/// `[key-list.labels]`: `"C-x 4" = "other window"`. A key that does not parse, or a label that
/// is not a string or is too long, is reported and skipped.
fn labels(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Vec<(Vec<KeyPress>, String)> {
    let mut labels = Vec::new();
    let Some(entries) = table(value, "[key-list.labels]", found) else {
        return labels;
    };
    for (keys, label) in entries {
        let at = keys.span().start;
        if labels.len() == MAX_LABELS {
            found.at(
                at,
                format_args!("[key-list.labels] keeps {MAX_LABELS} labels; the rest are skipped"),
            );
            break;
        }
        let Ok(KeySequence(sequence)) = keys.get_ref().parse::<KeySequence>() else {
            found.at(
                at,
                format_args!(
                    "[key-list.labels] {} is not a key sequence, skipped",
                    quoted(cut(keys.get_ref()))
                ),
            );
            continue;
        };
        if sequence.is_empty() {
            found.at(
                at,
                format_args!("[key-list.labels] needs keys, not an empty name, skipped"),
            );
            continue;
        }
        let DeValue::String(text) = label.get_ref() else {
            let what = type_name(label.get_ref());
            found.at(
                label.span().start,
                format_args!("[key-list.labels] takes words for a label, not {what}"),
            );
            continue;
        };
        if text.chars().count() > MAX_LABEL {
            found.at(
                label.span().start,
                format_args!("[key-list.labels] takes a label of at most {MAX_LABEL} characters"),
            );
            continue;
        }
        labels.retain(|(keys, _)| *keys != sequence);
        labels.push((sequence, text.to_string()));
    }
    labels
}

#[cfg(test)]
mod tests;
