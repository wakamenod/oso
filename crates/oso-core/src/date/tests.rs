//! Tests of date arithmetic, a date prompt's input and a month's grid.
//!
//! Must not depend on: the clock; every date here is given.

use proptest::prelude::*;

use super::*;

fn date(year: i64, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

/// 2026-11-29 is a Sunday.
fn today() -> Date {
    date(2026, 11, 29)
}

fn read(input: &str) -> Option<Date> {
    parse(input, today(), today())
}

#[test]
fn days_become_dates_and_back() {
    for (days, (year, month, day)) in [
        (0, (1970, 1, 1)),
        (-1, (1969, 12, 31)),
        (19_782, (2024, 2, 29)),
        (20_772, (2026, 11, 15)),
        (-719_162, (1, 1, 1)),
        (2_932_896, (9999, 12, 31)),
    ] {
        let date = Date::from_days(days);
        assert_eq!((date.year(), date.month(), date.day()), (year, month, day));
        assert_eq!(date.days(), days);
    }
}

#[test]
fn any_count_of_days_is_a_date_with_no_panic() {
    for days in [i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX] {
        let date = Date::from_days(days);
        assert_eq!(date.days(), days);
        assert!((1..=12).contains(&date.month()));
        let _ = date.weekday();
        let _ = date.add_months(i64::MAX);
        let _ = date.add_months(i64::MIN);
    }
}

#[test]
fn the_narrow_and_the_wide_arithmetic_meet_where_one_hands_over() {
    for edge in [NARROW_DAYS as i64, -(NARROW_DAYS as i64)] {
        for days in edge - 400..edge + 400 {
            let (date, next) = (Date::from_days(days), Date::from_days(days + 1));
            assert_eq!((date.days(), next.days()), (days, days + 1));
            assert_eq!(next.weekday(), (date.weekday() + 1) % 7, "{days}");
            assert!(date < next);
        }
    }
    let year = |year: i64| Date::new(year, 1, 1).unwrap();
    for edge in [NARROW_YEARS as i64, -(NARROW_YEARS as i64)] {
        let (before, after) = (year(edge - 1), year(edge));
        // The year before each edge is odd, so no leap year.
        assert_eq!(after.days() - before.days(), 365);
        assert_eq!(Date::from_days(after.days()), after);
        assert_eq!(Date::from_days(before.days()), before);
    }
}

#[test]
fn only_real_days_are_dates() {
    assert!(Date::new(2024, 2, 29).is_some());
    assert!(Date::new(2026, 2, 29).is_none());
    assert!(
        Date::new(1900, 2, 29).is_none(),
        "a century is no leap year"
    );
    assert!(Date::new(2000, 2, 29).is_some(), "but every fourth is");
    assert!(Date::new(2026, 4, 31).is_none());
    assert!(Date::new(2026, 0, 1).is_none());
    assert!(Date::new(2026, 13, 1).is_none());
    assert!(Date::new(2026, 1, 0).is_none());
}

#[test]
fn a_date_reads_as_year_month_day() {
    assert_eq!(date(2026, 12, 3).to_string(), "2026-12-03");
    assert_eq!(date(1, 1, 1).to_string(), "0001-01-01");
    assert!(date(2026, 12, 3) < date(2027, 1, 1));
}

#[test]
fn a_weekday_counts_from_sunday() {
    assert_eq!(today().weekday(), 0);
    assert_eq!(date(1970, 1, 1).weekday(), 4, "a Thursday");
    assert_eq!(date(2026, 12, 4).weekday(), 5, "a Friday");
    assert_eq!(date(1969, 12, 31).weekday(), 3);
}

#[test]
fn a_month_on_keeps_the_day_or_the_months_last() {
    assert_eq!(date(2026, 1, 31).add_months(1), date(2026, 2, 28));
    assert_eq!(date(2024, 1, 31).add_months(1), date(2024, 2, 29));
    assert_eq!(date(2026, 11, 29).add_months(2), date(2027, 1, 29));
    assert_eq!(date(2026, 3, 31).add_months(-1), date(2026, 2, 28));
    assert_eq!(date(2026, 1, 15).add_months(-1), date(2025, 12, 15));
    assert_eq!(date(2026, 1, 15).add_months(-24), date(2024, 1, 15));
}

#[test]
fn nothing_typed_is_the_default() {
    let default = date(2027, 3, 10);
    assert_eq!(parse("", today(), default), Some(default));
    assert_eq!(parse("  ", today(), default), Some(default));
}

#[test]
fn a_dot_is_today() {
    assert_eq!(parse(".", today(), date(2027, 3, 10)), Some(today()));
}

#[test]
fn a_whole_date_is_that_day() {
    assert_eq!(read("2026-12-03"), Some(date(2026, 12, 3)));
    assert_eq!(read("2026-12-3"), Some(date(2026, 12, 3)));
    assert_eq!(read(" 2027-1-1 "), Some(date(2027, 1, 1)));
    assert_eq!(read("2024-02-29"), Some(date(2024, 2, 29)));
}

#[test]
fn a_month_and_day_is_that_day_this_year_or_the_next_once_passed() {
    assert_eq!(read("12-3"), Some(date(2026, 12, 3)));
    assert_eq!(read("11-29"), Some(today()), "today is not passed");
    assert_eq!(read("11-28"), Some(date(2027, 11, 28)));
    assert_eq!(read("1-15"), Some(date(2027, 1, 15)));
    assert_eq!(read("02-28"), Some(date(2027, 2, 28)));
    // Next year has no 29 February.
    assert_eq!(read("2-29"), None);
    let leap = date(2027, 3, 1);
    assert_eq!(parse("2-29", leap, leap), Some(date(2028, 2, 29)));
}

#[test]
fn a_day_alone_is_this_month_or_the_next_once_passed() {
    assert_eq!(read("29"), Some(date(2026, 11, 29)), "today is not passed");
    assert_eq!(read("30"), Some(date(2026, 11, 30)));
    assert_eq!(read("3"), Some(date(2026, 12, 3)));
    assert_eq!(read("03"), Some(date(2026, 12, 3)));
    let late = date(2026, 12, 31);
    assert_eq!(parse("1", late, late), Some(date(2027, 1, 1)));
    // No 31st in November.
    assert_eq!(read("31"), None);
}

#[test]
fn a_count_on_is_from_today() {
    let default = date(2027, 3, 10);
    let on = |input| parse(input, today(), default);
    assert_eq!(on("+3d"), Some(date(2026, 12, 2)));
    assert_eq!(on("+2w"), Some(date(2026, 12, 13)));
    assert_eq!(on("+1m"), Some(date(2026, 12, 29)));
    assert_eq!(on("+1y"), Some(date(2027, 11, 29)));
    assert_eq!(on("-1d"), Some(date(2026, 11, 28)));
    assert_eq!(on("-3m"), Some(date(2026, 8, 29)));
    assert_eq!(on("+3"), Some(date(2026, 12, 2)), "days, with no unit");
    assert_eq!(on("+0"), Some(today()));
    assert_eq!(on("+3D"), Some(date(2026, 12, 2)));
}

#[test]
fn a_weekday_is_the_first_on_or_after_the_default() {
    let default = date(2026, 12, 2); // a Wednesday
    let on = |input| parse(input, today(), default);
    assert_eq!(on("fri"), Some(date(2026, 12, 4)));
    assert_eq!(on("Fri"), Some(date(2026, 12, 4)));
    assert_eq!(on("friday"), Some(date(2026, 12, 4)));
    assert_eq!(on("wed"), Some(default), "the default's own day");
    assert_eq!(on("tue"), Some(date(2026, 12, 8)));
    assert_eq!(on("sun"), Some(date(2026, 12, 6)));
}

#[test]
fn what_names_no_date_is_none() {
    for input in [
        "x",
        "2026-02-30",
        "2026-13-01",
        "2026-00-10",
        "2026-12",
        "13-1",
        "0",
        "32",
        "+",
        "+d",
        "+3x",
        "++3d",
        "3d",
        "fr",
        "fridays",
        "2026-12-03 ",
        "12026-01-01",
        "2026--1-1",
        "-",
        "+99999999999999999999999d",
        "+9223372036854775807d",
        "-9223372036854775808d",
        "+999999999m",
        "+9999y",
        "12-3-",
        "１２",
    ] {
        let trimmed = input.trim_end();
        if trimmed != input {
            // Spaces around are taken: only check the rest.
            continue;
        }
        assert_eq!(read(input), None, "{input:?}");
    }
}

#[test]
fn a_date_past_the_four_digit_years_names_none() {
    let last = date(9999, 12, 31);
    assert_eq!(parse("+1d", last, last), None);
    let first = date(1, 1, 1);
    assert_eq!(parse("-1d", first, first), None);
    assert_eq!(read("0000-01-01"), None);
    // Nor does nothing typed on a default past them, as an owner's default may be.
    let today = date(2026, 11, 29);
    for default in [date(0, 1, 1), date(10_000, 1, 1)] {
        assert_eq!(parse("", today, default), None, "{default}");
        assert_eq!(parse("  ", today, default), None, "{default}");
    }
    assert_eq!(parse("", today, first), Some(first));
}

#[test]
fn a_months_grid_starts_its_weeks_on_sunday() {
    // November 2026 starts on a Sunday and has 30 days: five weeks.
    let grid = month_grid(2026, 11);
    assert_eq!(grid[0], [1, 2, 3, 4, 5, 6, 7].map(Some));
    assert_eq!(grid[4], [Some(29), Some(30), None, None, None, None, None]);
    assert_eq!(grid[5], [None; 7]);
    // December 2026 starts on a Tuesday.
    let grid = month_grid(2026, 12);
    assert_eq!(
        grid[0],
        [None, None, Some(1), Some(2), Some(3), Some(4), Some(5)]
    );
    assert_eq!(grid[4][4], Some(31));
    // August 2026 starts on a Saturday and takes six weeks.
    let grid = month_grid(2026, 8);
    assert_eq!(grid[0][6], Some(1));
    assert_eq!(grid[5][1], Some(31));
    assert_eq!(month_grid(2026, 13), [[None; 7]; 6]);
}

proptest! {
    #[test]
    fn prop_days_and_dates_round_trip(days in any::<i64>()) {
        let date = Date::from_days(days);
        prop_assert_eq!(date.days(), days);
        prop_assert_eq!(Date::new(date.year(), date.month(), date.day()), Some(date));
    }

    #[test]
    fn prop_the_next_day_is_one_on(days in -1_000_000i64..4_000_000) {
        let date = Date::from_days(days);
        let next = Date::from_days(days + 1);
        prop_assert!(date < next);
        prop_assert_eq!(next.weekday(), (date.weekday() + 1) % 7);
        if next.day() != 1 {
            prop_assert_eq!((next.year(), next.month(), next.day()), (date.year(), date.month(), date.day() + 1));
        }
    }

    #[test]
    fn prop_a_month_on_lands_in_that_month(days in -1_000_000i64..4_000_000, months in -2400i64..2400) {
        let date = Date::from_days(days);
        let on = date.add_months(months);
        let index = |d: Date| d.year() * 12 + i64::from(d.month()) - 1;
        prop_assert_eq!(index(on) - index(date), months);
        prop_assert!(on.day() <= date.day());
        if on.day() < date.day() {
            // Cut to the month's last.
            prop_assert_eq!(Date::from_days(on.days() + 1).day(), 1);
        }
    }

    #[test]
    fn prop_a_written_date_reads_back(days in -719_162i64..=2_932_896) {
        let date = Date::from_days(days);
        prop_assert_eq!(read(&date.to_string()), Some(date));
    }

    #[test]
    fn prop_a_count_of_days_on_is_that_many(n in -100_000i64..100_000) {
        let input = if n < 0 { format!("{n}d") } else { format!("+{n}d") };
        prop_assert_eq!(read(&input), Some(Date::from_days(today().days() + n)));
    }

    #[test]
    fn prop_a_weekday_is_within_a_week_on(default in -719_162i64..2_932_000, day in 0usize..7) {
        let default = Date::from_days(default);
        let names = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
        let found = parse(names[day], today(), default).unwrap();
        prop_assert_eq!(usize::from(found.weekday()), day);
        prop_assert!((0..7).contains(&(found.days() - default.days())));
    }

    #[test]
    fn prop_any_input_reads_with_no_panic_and_in_range(input in "\\PC{0,24}", today in any::<i64>()) {
        let today = Date::from_days(today);
        if let Some(found) = parse(&input, today, today) {
            let typed = !input.trim().is_empty() && input.trim() != ".";
            if typed {
                prop_assert!((1..=9999).contains(&found.year()), "{input:?} {found}");
            }
        }
    }

    #[test]
    fn prop_a_grid_holds_each_day_once_in_its_weekday(year in 1i64..=9999, month in 1u8..=12) {
        let grid = month_grid(year, month);
        let mut next = 1u8;
        for (week, row) in grid.iter().enumerate() {
            for (column, cell) in row.iter().enumerate() {
                if let Some(day) = cell {
                    prop_assert_eq!(*day, next);
                    prop_assert_eq!(usize::from(date(year, month, *day).weekday()), column);
                    prop_assert!(week < 6);
                    next += 1;
                }
            }
        }
        prop_assert_eq!(Date::new(year, month, next), None);
        prop_assert!(Date::new(year, month, next - 1).is_some());
    }
}
