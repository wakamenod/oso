//! When a native session's turn ended, by the local clock (ADR 0327): `18:15`, and `12-19 18:15` on
//! another day than the turn shown before.
//!
//! Must not depend on: the clock or the UI; the caller gives the instants and the time zone's
//! offset.

use oso_core::date::Date;

use super::status::Clock;

/// A minute of the local clock, and whether it is said with its day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct When {
    day: i64,
    minute: i64,
    dated: bool,
}

impl When {
    /// `18:15`, or with its day `12-19 18:15`.
    pub fn said(self) -> String {
        let time = format!("{:02}:{:02}", self.minute / 60, self.minute % 60);
        if !self.dated {
            return time;
        }
        let date = Date::from_days(self.day);
        format!("{:02}-{:02} {time}", date.month(), date.day())
    }
}

/// The days of the turns shown, in their order.
#[derive(Debug, Default)]
pub struct Days {
    /// The instant, and the time zone, where they are known.
    clock: Option<Clock>,
    /// The day of the last turn shown.
    last: Option<i64>,
}

impl Days {
    /// It is `clock` now: what is shown from now on is said by it.
    pub fn set(&mut self, clock: Option<Clock>) {
        self.clock = clock;
    }

    /// Now, in seconds since the epoch.
    pub fn now(&self) -> Option<i64> {
        self.clock.map(|clock| clock.now)
    }

    /// When the next turn shown ended, `at` seconds since the epoch: with its day unless that is
    /// the day of the turn shown before, or of the first, today. None where the time zone is not
    /// known.
    pub fn show(&mut self, at: Option<i64>) -> Option<When> {
        let clock = self.clock?;
        let local = |seconds: i64| seconds.saturating_add(i64::from(clock.offset));
        let (at, today) = (local(at?), local(clock.now).div_euclid(86_400));
        let day = at.div_euclid(86_400);
        let before = self.last.replace(day).unwrap_or(today);
        Some(When {
            day,
            minute: at.rem_euclid(86_400) / 60,
            dated: day != before,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, Days};

    /// 2026-12-19, 18:15 in a zone nine hours ahead of UTC.
    const AT: i64 = 1_797_671_700;
    const DAY: i64 = 86_400;

    fn days(now: i64) -> Days {
        let mut days = Days::default();
        days.set(Some(Clock {
            now,
            offset: 9 * 3600,
        }));
        days
    }

    #[test]
    fn a_turn_says_its_day_where_it_is_not_the_one_befores() {
        let mut days = days(AT + DAY);
        let mut show = |at| days.show(Some(at)).map(super::When::said);
        assert_eq!(show(AT).as_deref(), Some("12-19 18:15"), "not today");
        assert_eq!(show(AT + 420).as_deref(), Some("18:22"));
        // Its local day, not UTC's: 08:59 is the day before there.
        assert_eq!(show(AT + 53_040).as_deref(), Some("12-20 08:59"));
        assert_eq!(show(AT + 53_100).as_deref(), Some("09:00"));
    }

    #[test]
    fn the_first_turn_says_no_day_if_it_is_today() {
        let show = |at| days(AT).show(at).map(super::When::said);
        assert_eq!(show(Some(AT - 60)).as_deref(), Some("18:14"));
        assert_eq!(show(None), None);
        assert_eq!(Days::default().show(Some(AT)), None, "no time zone yet");
    }
}
