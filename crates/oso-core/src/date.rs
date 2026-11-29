//! Dates in the proleptic Gregorian calendar (ADR 0193): days to and from civil dates,
//! weekdays, months' lengths, what a date prompt takes as typed, and a month's grid.
//!
//! Must not depend on: `editor`, `minibuffer` or the clock; every date here is given, today
//! too, so that the host decides what day it is.
//!
//! Days count from 1970-01-01 (Howard Hinnant's `days_from_civil` and `civil_from_days`).
//! Any count of days is a date, worked out in `i128` so that none overflows; a date prompt
//! reads and gives only years 0001 to 9999, so that its answer is always `YYYY-MM-DD`.

use std::fmt;

/// The first and last days a date prompt reads and gives, so that its answer has a year of four
/// digits.
pub(crate) const FIRST: Date = Date {
    year: 1,
    month: 1,
    day: 1,
};
pub(crate) const LAST: Date = Date {
    year: 9999,
    month: 12,
    day: 31,
};

/// The weekdays' names, from Sunday, as a date prompt takes them whole or by their first three
/// letters.
const WEEKDAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// The days and the years within which the conversions cannot overflow `i64`, with room to
/// spare: some 3e9 years either way.
const NARROW_DAYS: u64 = 1 << 40;
const NARROW_YEARS: u64 = 1 << 31;

/// The year, month and day of `days` after 1970-01-01, in the integer type `$t` (Howard
/// Hinnant's `civil_from_days`).
macro_rules! civil {
    ($days:expr, $t:ty) => {{
        let z: $t = $days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        (yoe + era * 400 + <$t>::from(month <= 2), month, day)
    }};
}

/// The days from 1970-01-01 to the date `$date`, in the integer type `$t` (Howard Hinnant's
/// `days_from_civil`).
macro_rules! days {
    ($date:expr, $t:ty) => {{
        let month = <$t>::from($date.month);
        let year = <$t>::from($date.year) - <$t>::from(month <= 2);
        let era = year.div_euclid(400);
        let yoe = year - era * 400;
        let doy =
            (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + <$t>::from($date.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }};
}

/// A day of the proleptic Gregorian calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i64,
    /// 1 to 12.
    month: u8,
    /// 1 to the month's last.
    day: u8,
}

impl Date {
    /// The day `day` of the month `month` (1 to 12) of `year`, if there is one.
    #[must_use]
    pub fn new(year: i64, month: u8, day: u8) -> Option<Self> {
        ((1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day))
            .then_some(Self { year, month, day })
    }

    /// Its year.
    #[must_use]
    pub fn year(self) -> i64 {
        self.year
    }

    /// Its month, 1 to 12.
    #[must_use]
    pub fn month(self) -> u8 {
        self.month
    }

    /// Its day of the month, from 1.
    #[must_use]
    pub fn day(self) -> u8 {
        self.day
    }

    /// The day `days` after 1970-01-01, or before it for fewer than none.
    #[must_use]
    pub fn from_days(days: i64) -> Self {
        // In `i64` where no step can overflow, which is every day a listing or a prompt meets,
        // and in `i128` past it.
        // The month and day are in their ranges by the arithmetic.
        let small = |n| u8::try_from(n).unwrap_or(1);
        let (year, month, day) = if days.unsigned_abs() < NARROW_DAYS {
            let (year, month, day) = civil!(days, i64);
            (year, small(month), small(day))
        } else {
            // A count of `i64` days is some 2.5e16 years at most either way.
            let (year, month, day) = civil!(i128::from(days), i128);
            let small = |n| u8::try_from(n).unwrap_or(1);
            (clamp_i64(year), small(month), small(day))
        };
        Self { year, month, day }
    }

    /// The days from 1970-01-01 to it, fewer than none before. A date [`Date::from_days`] gave
    /// gives back its count; one of a year too far for `i64` days gives the nearest.
    #[must_use]
    pub fn days(self) -> i64 {
        if self.year.unsigned_abs() < NARROW_YEARS {
            days!(self, i64)
        } else {
            clamp_i64(days!(self, i128))
        }
    }

    /// Its day of the week: 0 for Sunday to 6 for Saturday, as Emacs's calendar counts them.
    #[must_use]
    pub fn weekday(self) -> u8 {
        // 1970-01-01 was a Thursday. Past `i64` days, the year's own count decides.
        let days = if self.year.unsigned_abs() < NARROW_YEARS {
            i128::from(days!(self, i64))
        } else {
            days!(self, i128)
        };
        u8::try_from((days + 4).rem_euclid(7)).unwrap_or(0)
    }

    /// The same day `months` months on, or back for fewer than none; past the end of a shorter
    /// month, its last day, as Emacs's `calendar-forward-month` moves.
    #[must_use]
    pub fn add_months(self, months: i64) -> Self {
        let index = i128::from(self.year) * 12 + i128::from(self.month) - 1 + i128::from(months);
        let year = clamp_i64(index.div_euclid(12));
        let month = u8::try_from(index.rem_euclid(12) + 1).unwrap_or(1);
        Self {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
        }
    }

    /// Whether a date prompt gives it: a year of four digits.
    fn in_range(self) -> bool {
        (FIRST..=LAST).contains(&self)
    }
}

impl fmt::Display for Date {
    /// `YYYY-MM-DD`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

fn clamp_i64(n: i128) -> i64 {
    i64::try_from(n).unwrap_or(if n < 0 { i64::MIN } else { i64::MAX })
}

fn is_leap(year: i64) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

/// The days of the month `month` (1 to 12) of `year`; none for another month.
fn days_in_month(year: i64, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// The date `input` names, as Org's `org-read-date` takes it, with spaces around it (ADR 0193):
///
/// - nothing: `default`, if it is in those years;
/// - `.`: `today`;
/// - `2026-12-03`, also `2026-12-3`: that day;
/// - `12-3`: that day this year, or next year once it has passed;
/// - `3`: that day this month, or next month once it has passed;
/// - `+3d`, `-1d`, `+2w`, `+1m`, `+1y`, and `+3` for days: that many on from today, or back;
/// - `fri` or `friday`, of any case: the first such day on or after `default`.
///
/// Anything else, a day no month has such as `2026-02-30`, or a year past 0001 to 9999, names
/// none.
#[must_use]
pub fn parse(input: &str, today: Date, default: Date) -> Option<Date> {
    let text = input.trim();
    let found = match text.as_bytes().first() {
        None => default,
        Some(b'.') if text.len() == 1 => today,
        Some(b'+') => relative(&text[1..], 1, today)?,
        Some(b'-') => relative(&text[1..], -1, today)?,
        Some(first) if first.is_ascii_alphabetic() => weekday(text, default)?,
        Some(_) => numeric(text, today)?,
    };
    found.in_range().then_some(found)
}

/// The digits of `text`, if it is only ASCII digits, at least one and at most `most`.
fn digits(text: &str, most: usize) -> Option<i64> {
    let plain = (1..=most).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    plain.then(|| text.parse().ok()).flatten()
}

/// A count of days, weeks, months or years after a sign, `sign` of them from `today`.
fn relative(text: &str, sign: i64, today: Date) -> Option<Date> {
    let split = text
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(text.len());
    let (count, unit) = text.split_at(split);
    let count = digits(count, count.len().max(1))?.checked_mul(sign)?;
    let months = |months: i64| Some(today.add_months(months));
    match unit.to_ascii_lowercase().as_str() {
        "" | "d" => Some(Date::from_days(today.days().checked_add(count)?)),
        "w" => Some(Date::from_days(
            today.days().checked_add(count.checked_mul(7)?)?,
        )),
        "m" => months(count),
        "y" => months(count.checked_mul(12)?),
        _ => None,
    }
}

/// A weekday's name, whole or by its first three letters: the first such day on or after
/// `default`.
fn weekday(text: &str, default: Date) -> Option<Date> {
    let text = text.to_ascii_lowercase();
    let wanted = WEEKDAYS
        .iter()
        .position(|name| text == *name || text == name[..3])?;
    let ahead = (i64::try_from(wanted).ok()? - i64::from(default.weekday())).rem_euclid(7);
    Some(Date::from_days(default.days().checked_add(ahead)?))
}

/// `YYYY-MM-DD`, `MM-DD` or `DD`, a month and a day of one or two digits each.
fn numeric(text: &str, today: Date) -> Option<Date> {
    let mut parts = text.split('-');
    let parts: [Option<&str>; 4] = std::array::from_fn(|_| parts.next());
    let short = |part: Option<&str>| {
        part.and_then(|part| digits(part, 2))
            .and_then(|n| u8::try_from(n).ok())
    };
    match parts {
        [Some(year), month, day, None] if day.is_some() => {
            let year = (year.len() == 4).then(|| digits(year, 4)).flatten()?;
            Date::new(year, short(month)?, short(day)?)
        }
        [month, day @ Some(_), None, None] => {
            let (month, day) = (short(month)?, short(day)?);
            let passed = (month, day) < (today.month, today.day);
            Date::new(today.year + i64::from(passed), month, day)
        }
        [day @ Some(_), None, None, None] => {
            let day = short(day)?;
            let month = if day < today.day {
                today.add_months(1)
            } else {
                today
            };
            Date::new(month.year, month.month, day)
        }
        _ => None,
    }
}

/// The days of the month `month` (1 to 12) of `year`, a week a row from Sunday, in six rows so
/// that a calendar keeps one height whatever the month: `None` before its first and after its
/// last, and in every cell for a month that is none.
#[must_use]
pub fn month_grid(year: i64, month: u8) -> [[Option<u8>; 7]; 6] {
    let mut grid = [[None; 7]; 6];
    let Some(first) = Date::new(year, month, 1) else {
        return grid;
    };
    let start = usize::from(first.weekday());
    for day in 1..=days_in_month(year, month) {
        let at = start + usize::from(day) - 1;
        grid[at / 7][at % 7] = Some(day);
    }
    grid
}

#[cfg(test)]
mod tests;
