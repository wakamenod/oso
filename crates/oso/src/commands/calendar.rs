//! The commands of a date prompt's calendar (ADR 0193): moving the day it selects a day, a week
//! or a month, which writes the date into the answer, as `org-read-date`'s keys do; and what
//! day it is, from the clock and the local offset the host read.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use std::time::{SystemTime, UNIX_EPOCH};

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::date::Date;
use oso_core::editor::Editor;

/// The calendar's commands, as Emacs's calendar names them.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "calendar-forward-day",
        doc: "Select the next day in the date prompt's calendar, and write it into the answer.\n\nWith a count, that many days on; a negative count goes back.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: forward_day,
        state: None,
    },
    Command {
        name: "calendar-backward-day",
        doc: "Select the day before in the date prompt's calendar, and write it into the answer.\n\nWith a count, that many days back.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: backward_day,
        state: None,
    },
    Command {
        name: "calendar-forward-week",
        doc: "Select the same day next week in the date prompt's calendar, and write it into the answer.\n\nWith a count, that many weeks on.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: forward_week,
        state: None,
    },
    Command {
        name: "calendar-backward-week",
        doc: "Select the same day last week in the date prompt's calendar, and write it into the answer.\n\nWith a count, that many weeks back.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: backward_week,
        state: None,
    },
    Command {
        name: "calendar-forward-month",
        doc: "Select the same day next month in the date prompt's calendar, and write it into the answer.\n\nPast the end of a shorter month, its last day. With a count, that many months on.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: forward_month,
        state: None,
    },
    Command {
        name: "calendar-backward-month",
        doc: "Select the same day last month in the date prompt's calendar, and write it into the answer.\n\nPast the end of a shorter month, its last day. With a count, that many months back.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: backward_month,
        state: None,
    },
];

/// Today, the host's local day at `now`: UTC's until the host has read the local offset, as a
/// listing's dates are (ADR 0134).
pub(crate) fn today(editor: &Editor, now: SystemTime) -> Date {
    let seconds = match now.duration_since(UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
        Err(before) => -i64::try_from(before.duration().as_secs()).unwrap_or(i64::MAX),
    };
    let local = seconds.saturating_add(i64::from(editor.utc_offset().unwrap_or(0)));
    Date::from_days(local.div_euclid(86_400))
}

/// Moves the date prompt's day `count` times `days` days, or `count` times `months` months.
fn step(ctx: &mut Ctx<'_>, args: Args, (days, months): (i64, i64)) -> Result<(), CommandError> {
    let count = i64::try_from(args.count()).unwrap_or(1);
    ctx.editor
        .move_date(days.saturating_mul(count), months.saturating_mul(count))
        .map_err(|_| CommandError::new("No date prompt"))?;
    ctx.request_redraw();
    Ok(())
}

fn forward_day(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args, (1, 0))
}

fn backward_day(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args, (-1, 0))
}

fn forward_week(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args, (7, 0))
}

fn backward_week(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args, (-7, 0))
}

fn forward_month(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args, (0, 1))
}

fn backward_month(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args, (0, -1))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use oso_core::command::{Args, Prefix};
    use oso_core::date::Date;

    use super::today;
    use crate::commands::tests::{editor, run};

    fn date(year: i64, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    fn answer(editor: &oso_core::editor::Editor) -> String {
        let id = editor.prompt().unwrap().buffer();
        editor.buffer(id).unwrap().text().to_string()
    }

    #[test]
    fn each_key_moves_a_day_a_week_or_a_month_and_writes_it() {
        let mut editor = editor("text");
        let today = date(2026, 11, 29);
        editor.open_date_prompt("Date: ", today, today).unwrap();
        for (name, written) in [
            ("calendar-forward-day", "2026-11-30"),
            ("calendar-forward-week", "2026-12-07"),
            ("calendar-forward-month", "2027-01-07"),
            ("calendar-backward-month", "2026-12-07"),
            ("calendar-backward-week", "2026-11-30"),
            ("calendar-backward-day", "2026-11-29"),
        ] {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
            assert_eq!(answer(&editor), written, "{name}");
        }
    }

    #[test]
    fn a_count_moves_that_many() {
        let mut editor = editor("text");
        let today = date(2026, 11, 29);
        editor.open_date_prompt("Date: ", today, today).unwrap();
        let three = Args::with_prefix(Some(Prefix::Number(3)));
        assert_eq!(run(&mut editor, "calendar-forward-day", three).0, Ok(()));
        assert_eq!(answer(&editor), "2026-12-02");
        let back = Args::with_prefix(Some(Prefix::Negative));
        assert_eq!(run(&mut editor, "calendar-forward-month", back).0, Ok(()));
        assert_eq!(answer(&editor), "2026-11-02");
    }

    #[test]
    fn with_no_date_prompt_they_say_so() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "calendar-forward-day", Args::NONE);
        assert_eq!(result, Err("No date prompt".to_owned()));
    }

    #[test]
    fn today_is_the_local_day_once_the_offset_is_read() {
        let mut editor = editor("text");
        // 2026-11-29 20:00 UTC.
        let now = UNIX_EPOCH + Duration::from_secs(1_795_982_400);
        assert_eq!(today(&editor, now), date(2026, 11, 29), "UTC's until read");
        editor.set_utc_offset(Some(9 * 3600));
        assert_eq!(today(&editor, now), date(2026, 11, 30));
        editor.set_utc_offset(Some(-10 * 3600));
        assert_eq!(today(&editor, now), date(2026, 11, 29));
        let before = UNIX_EPOCH - Duration::from_secs(1);
        editor.set_utc_offset(None);
        assert_eq!(today(&editor, before), date(1969, 12, 31));
    }
}
