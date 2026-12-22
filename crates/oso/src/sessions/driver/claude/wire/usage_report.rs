//! What `*usage*` reads of a `get_usage` answer (ADR 0208): the plan's rate limit windows, the
//! usage credits, the cost and tokens of the session asked, and what has been spending the
//! limits, as the CLI's `/usage` dialog draws them.
//!
//! Must not depend on: `rows`, threads or the UI; plain functions over a parsed line.
//!
//! - The windows are read from `rate_limits.limits`, the array the CLI sorted out for its own
//!   dialog; only an answer without one has its named windows read (`five_hour`, `seven_day`,
//!   `seven_day_opus`, `seven_day_sonnet`): the others go by code names of the CLI's own, which
//!   say nothing oso can show (measured, CLI 2.1.332).
//! - Every text is the CLI's, read from claude.ai or from the transcripts on this machine, so
//!   each is held to what reads as itself, as the status line's are
//!   (`status_line::readable`): a kind, a key or a plan is a word, a model's or a limit's name a
//!   label, a model's id an id. One that is not is left out, with its row where it names one.
//! - A number out of reason is none, and each list is cut: at most [`MAX_LIMITS`] windows,
//!   [`MAX_MODELS`] models and [`MAX_SHARES`] shares of a kind.
//! - What the breakdown recommends, and the message it offers to fix it with, are not read:
//!   they are instructions for a session, and name paths of the person's.

use serde_json::{Map, Value};

use super::status_line::{Kind, readable};

/// The most windows kept.
pub const MAX_LIMITS: usize = 16;
/// The most models of the session kept.
pub const MAX_MODELS: usize = 16;
/// The most shares of one kind kept, of a day's or a week's breakdown.
pub const MAX_SHARES: usize = 8;
/// The most a percentage may be and be shown.
const MAX_PERCENT: f64 = 999.0;
/// The most a cost may be and be shown, in US dollars.
const MAX_COST: f64 = 1e6;
/// The most decimal places an amount may have.
const MAX_EXPONENT: u64 = 6;

/// What a `get_usage` answer says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The plan, such as `max`, where it says.
    pub plan: Option<String>,
    /// Whether the plan's limits apply: not to an API key's session, Bedrock's or Vertex's.
    pub limits_apply: bool,
    pub limits: Vec<Limit>,
    pub credits: Option<Credits>,
    /// The session asked, where it says.
    pub session: Option<SessionUse>,
    /// What has been spending the limits, over the last day and the last week, when it was
    /// asked for.
    pub breakdown: Option<Breakdown>,
}

/// A rate limit's window.
#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    /// What the CLI calls it, such as `session` or `weekly_all`; empty when it is not a word.
    pub kind: String,
    /// The model it is for, by name, such as `Fable`.
    pub model: Option<String>,
    /// How much of it is used, in percent.
    pub percent: Option<f64>,
    /// When it resets, in seconds since the epoch.
    pub resets_at: Option<i64>,
    pub severity: Severity,
}

/// How the CLI grades a window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Severity {
    /// Normal, or not said.
    #[default]
    Normal,
    Warning,
    Critical,
}

/// An amount of money: `minor` units, `exponent` of whose digits are decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Money {
    pub minor: u64,
    pub exponent: u8,
    /// In US dollars, or with no currency said; else shown with none.
    pub dollars: bool,
}

/// The usage credits.
#[derive(Debug, Clone, PartialEq)]
pub struct Credits {
    pub used: Option<Money>,
    pub limit: Money,
    pub enabled: bool,
    /// Why they are off, where it says, a word.
    pub reason: Option<String>,
}

/// What the session asked used.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionUse {
    pub cost_usd: f64,
    pub api_ms: Option<u64>,
    pub wall_ms: Option<u64>,
    pub lines_added: u64,
    pub lines_removed: u64,
    pub models: Vec<ModelUse>,
}

/// One model's tokens in the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelUse {
    pub model: String,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: Option<u64>,
    pub cache_write: Option<u64>,
}

/// What has been spending the limits: the last day's and the last week's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Breakdown {
    pub day: Option<Spending>,
    pub week: Option<Spending>,
}

/// One span's breakdown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spending {
    pub requests: Option<u64>,
    pub sessions: Option<u64>,
    /// The behaviours the CLI attributes usage to, by key, such as `long_context`.
    pub behaviors: Vec<Share>,
    pub agents: Vec<Share>,
    pub skills: Vec<Share>,
    pub plugins: Vec<Share>,
    pub mcp_servers: Vec<Share>,
}

/// A name and its share, in percent.
#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub name: String,
    pub percent: f64,
}

/// What `get_usage`'s answer says in `response`, if it is one: it holds `rate_limits` or
/// `session`.
pub(super) fn report(response: &Map<String, Value>) -> Option<Report> {
    let limits = response.get("rate_limits").and_then(Value::as_object);
    let session = response.get("session").and_then(Value::as_object);
    if limits.is_none() && session.is_none() {
        return None;
    }
    let behaviors = response.get("behaviors").and_then(Value::as_object);
    Some(Report {
        plan: word(response, "subscription_type"),
        limits_apply: response
            .get("rate_limits_available")
            .and_then(Value::as_bool)
            == Some(true),
        limits: limits.map(windows).unwrap_or_default(),
        credits: limits.and_then(credits),
        session: session.and_then(session_use),
        breakdown: behaviors.map(|behaviors| Breakdown {
            day: object(behaviors, "day").map(spending),
            week: object(behaviors, "week").map(spending),
        }),
    })
}

/// The windows of `limits`: its array's, else the named ones'.
fn windows(limits: &Map<String, Value>) -> Vec<Limit> {
    let listed = limits.get("limits").and_then(Value::as_array);
    if let Some(listed) = listed.filter(|listed| !listed.is_empty()) {
        return (listed.iter().filter_map(Value::as_object))
            .map(|limit| {
                let scope = object(limit, "scope");
                let model = scope.and_then(|scope| object(scope, "model"));
                Limit {
                    kind: word(limit, "kind").unwrap_or_default(),
                    model: model.and_then(|model| label(model, "display_name")),
                    percent: percent(limit.get("percent")),
                    resets_at: limit
                        .get("resets_at")
                        .and_then(Value::as_str)
                        .and_then(instant),
                    severity: severity(limit.get("severity").and_then(Value::as_str)),
                }
            })
            .take(MAX_LIMITS)
            .collect();
    }
    let named = [
        ("five_hour", "session"),
        ("seven_day", "weekly_all"),
        ("seven_day_opus", "weekly_opus"),
        ("seven_day_sonnet", "weekly_sonnet"),
    ];
    (named.into_iter())
        .filter_map(|(key, kind)| {
            let window = object(limits, key)?;
            Some(Limit {
                kind: kind.to_owned(),
                model: None,
                percent: percent(window.get("utilization")),
                resets_at: window
                    .get("resets_at")
                    .and_then(Value::as_str)
                    .and_then(instant),
                severity: Severity::Normal,
            })
        })
        .collect()
}

/// The CLI's grade, `said`.
fn severity(said: Option<&str>) -> Severity {
    match said {
        Some("critical" | "rejected") => Severity::Critical,
        Some("warning" | "allowed_warning") => Severity::Warning,
        _ => Severity::Normal,
    }
}

/// The usage credits `limits` says: its `spend`, which names its own currency and scale, else
/// its `extra_usage`; none without a limit.
fn credits(limits: &Map<String, Value>) -> Option<Credits> {
    if let Some(spend) = object(limits, "spend")
        && let Some(cap) = object(spend, "limit")
    {
        let currency = cap.get("currency").and_then(Value::as_str);
        let money = |amount: &Map<String, Value>| {
            money(amount.get("amount_minor"), amount.get("exponent"), currency)
        };
        return Some(Credits {
            used: object(spend, "used").and_then(money),
            limit: money(cap)?,
            enabled: spend.get("enabled").and_then(Value::as_bool) == Some(true),
            reason: word(spend, "disabled_reason"),
        });
    }
    let extra = object(limits, "extra_usage")?;
    let currency = extra.get("currency").and_then(Value::as_str);
    let places = extra.get("decimal_places");
    Some(Credits {
        used: money(extra.get("used_credits"), places, currency),
        limit: money(extra.get("monthly_limit"), places, currency)?,
        enabled: extra.get("is_enabled").and_then(Value::as_bool) == Some(true),
        reason: word(extra, "disabled_reason"),
    })
}

/// An amount of `minor` units with `exponent` decimals, two where it says none, in `currency`.
fn money(minor: Option<&Value>, exponent: Option<&Value>, currency: Option<&str>) -> Option<Money> {
    let minor = minor?.as_u64()?;
    let exponent = exponent.and_then(Value::as_u64).unwrap_or(2);
    Some(Money {
        minor,
        exponent: u8::try_from(exponent.min(MAX_EXPONENT)).unwrap_or(2),
        dollars: matches!(currency, None | Some("USD")),
    })
}

/// What `session` says the session used, once it says its cost.
fn session_use(session: &Map<String, Value>) -> Option<SessionUse> {
    let cost = session.get("total_cost_usd").and_then(Value::as_f64);
    let cost_usd = cost.filter(|cost| reasonable(*cost, MAX_COST))?;
    let count = |key| session.get(key).and_then(Value::as_u64);
    let models = object(session, "model_usage").map(|models| {
        (models.iter())
            .filter(|(model, _)| readable(model, Kind::Id))
            .filter_map(|(model, used)| {
                let used = used.as_object()?;
                let tokens = |key| used.get(key).and_then(Value::as_u64);
                Some(ModelUse {
                    model: model.clone(),
                    input: tokens("inputTokens"),
                    output: tokens("outputTokens"),
                    cache_read: tokens("cacheReadInputTokens"),
                    cache_write: tokens("cacheCreationInputTokens"),
                })
            })
            .take(MAX_MODELS)
            .collect()
    });
    Some(SessionUse {
        cost_usd,
        api_ms: count("total_api_duration_ms"),
        wall_ms: count("total_duration_ms"),
        lines_added: count("total_lines_added").unwrap_or(0),
        lines_removed: count("total_lines_removed").unwrap_or(0),
        models: models.unwrap_or_default(),
    })
}

/// One span's breakdown, `span`.
fn spending(span: &Map<String, Value>) -> Spending {
    let shares = |key, name, kind| {
        let listed = span.get(key).and_then(Value::as_array);
        (listed.into_iter().flatten())
            .filter_map(Value::as_object)
            .filter_map(|share| {
                let name = share.get(name).and_then(Value::as_str)?;
                Some(Share {
                    name: Some(name).filter(|name| readable(name, kind))?.to_owned(),
                    percent: percent(share.get("pct"))?,
                })
            })
            .take(MAX_SHARES)
            .collect()
    };
    Spending {
        requests: span.get("request_count").and_then(Value::as_u64),
        sessions: span.get("session_count").and_then(Value::as_u64),
        behaviors: shares("behaviors", "key", Kind::Word),
        agents: shares("agents", "name", Kind::Label),
        skills: shares("skills", "name", Kind::Label),
        plugins: shares("plugins", "name", Kind::Label),
        mcp_servers: shares("mcp_servers", "name", Kind::Label),
    }
}

/// `object`'s `key`, an object.
fn object<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Map<String, Value>> {
    object.get(key).and_then(Value::as_object)
}

/// `object`'s `key`, a word that reads as itself.
fn word(object: &Map<String, Value>, key: &str) -> Option<String> {
    let text = object.get(key).and_then(Value::as_str)?;
    readable(text, Kind::Word).then(|| text.to_owned())
}

/// `object`'s `key`, a label that reads as itself.
fn label(object: &Map<String, Value>, key: &str) -> Option<String> {
    let text = object.get(key).and_then(Value::as_str)?;
    readable(text, Kind::Label).then(|| text.to_owned())
}

/// `value`, a percentage within reason.
fn percent(value: Option<&Value>) -> Option<f64> {
    value?
        .as_f64()
        .filter(|used| reasonable(*used, MAX_PERCENT))
}

/// Whether `value` is a number from 0 to `max`, and not -0.
fn reasonable(value: f64, max: f64) -> bool {
    value.is_finite() && value.is_sign_positive() && value <= max
}

/// The instant `text` names, an RFC 3339 time such as `2026-12-05T11:59:59.568255+00:00`, in
/// seconds since the epoch; `None` when it is none.
pub fn instant(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let part = text.get(range)?;
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    let [year, month, day] = [digits(0..4)?, digits(5..7)?, digits(8..10)?];
    let (hour, minute, second) = (digits(11..13)?, digits(14..16)?, digits(17..19)?);
    let shaped = bytes.get(4) == Some(&b'-')
        && bytes.get(7) == Some(&b'-')
        && matches!(bytes.get(10), Some(b'T' | b't' | b' '))
        && bytes.get(13) == Some(&b':')
        && bytes.get(16) == Some(&b':');
    if !shaped || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let date = oso_core::date::Date::new(year, u8::try_from(month).ok()?, u8::try_from(day).ok()?)?;
    // A fraction of a second, then the zone.
    let mut rest = &text[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest = &fraction[digits..];
    }
    let offset = match rest {
        "Z" | "z" => 0,
        zone => {
            let sign = match zone.as_bytes().first() {
                Some(b'+') => 1,
                Some(b'-') => -1,
                _ => return None,
            };
            let zone = &zone[1..];
            let (hours, minutes) = zone.split_once(':')?;
            let field = |part: &str| {
                (part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| part.parse::<i64>().ok())
                    .flatten()
            };
            let (hours, minutes) = (field(hours)?, field(minutes)?);
            if hours > 23 || minutes > 59 {
                return None;
            }
            sign * (hours * 3600 + minutes * 60)
        }
    };
    Some(date.days() * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

#[cfg(test)]
mod tests;
