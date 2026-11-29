//! The task list's questions that read a date (ADR 0191, E5), as enghi.el asks them: `s` on a
//! task asks its day, how it repeats and, if it does, whether it stops and on what day; a
//! project's `m` asks whether to set a review date, then the date.
//!
//! Must not depend on: the editor or prompts; the host opens the calendar on the default given,
//! or on today when there is none.
//!
//! - Each date prompt opens on the row's own date, else today, as enghi.el's `enghi--read-date`.
//! - The repeat is a pick that takes any rule, enghi checking it: the row's own first, so it is
//!   the default as in enghi.el, then no repeat, then the presets that fit the day.
//! - `n` to a question is an answer here, as `y-or-n-p`'s: no end, or no review date; what it
//!   gives is set here (`no_end`, `no_review`), and `Asking::declined` routes it.

use oso_core::date::Date;

use super::super::changes::Change;
use super::super::list::{Chosen, day_of};
use super::{Ask, Asking, Field, Next, Of, cancelled, say};

/// The candidate that stands for no repeat, as enghi.el's.
pub const NO_REPEAT: &str = "Does not repeat";

/// The note of the row's own rule when it is none of the presets.
const CURRENT_RULE: &str = "current rule";

/// What a schedule or a review asks, as the row had it and as it was answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Dates {
    /// The row's day: a task's schedule, or a project's review date, as enghi gave it.
    had_on: String,
    /// A task's rule and its last day, as enghi gave them.
    had_rule: String,
    had_ends: String,
    /// The day answered, `YYYY-MM-DD`.
    on: Option<String>,
    /// The rule answered, empty for none.
    rule: Option<String>,
    /// The last day answered, empty for none.
    ends: Option<String>,
    /// Whether a project's review date was answered `n`.
    no_review: bool,
}

impl Dates {
    /// What `s` or a project's `m` on `chosen` starts from: the row's own day, rule and last
    /// day.
    pub(super) fn of(chosen: Chosen<'_>) -> Self {
        match chosen {
            Chosen::Task(task) => Self {
                had_on: task.scheduled_on.clone(),
                had_rule: task.recurrence.clone(),
                had_ends: task.recurrence_ends_on.clone(),
                ..Self::default()
            },
            Chosen::Project(project) => Self {
                had_on: project.review_on.clone(),
                ..Self::default()
            },
        }
    }
}

/// The rules that fit `day`, each with what it says, as enghi.el's `enghi--repeat-presets`, in
/// the syntax of enghi's `ParseRecurrence`.
pub(super) fn presets(day: Date) -> [(String, String); 7] {
    const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
    let weekday = DAYS[usize::from(day.weekday() % 7)];
    let capital = format!("{}{}", weekday[..1].to_ascii_uppercase(), &weekday[1..]);
    let pair = |rule: String, note: String| (rule, note);
    [
        pair("+1d".into(), "every day".into()),
        pair("+1w".into(), "every week".into()),
        pair(format!("weekly:{weekday}"), format!("every {capital}")),
        pair("+1m".into(), "every month".into()),
        pair(
            format!("monthly:{}", day.day()),
            format!("on day {} of every month", day.day()),
        ),
        pair("+1y".into(), "every year".into()),
        pair(
            format!("yearly:{:02}-{:02}", day.month(), day.day()),
            "on this date every year".into(),
        ),
    ]
}

impl Asking {
    /// No end to the repeat: `n` to whether it stops.
    pub(super) fn no_end(&mut self) -> Next {
        self.advance_with(|this| this.dates.ends = Some(String::new()))
    }

    /// No review date: `n` to setting one.
    pub(super) fn no_review(&mut self) -> Next {
        self.advance_with(|this| this.dates.no_review = true)
    }

    /// Takes `answer` to the date prompt open for `field`.
    pub(super) fn date_answered(&mut self, field: &Field, answer: &str) -> Next {
        let Some(day) = day_of(answer) else {
            return say("Not a date");
        };
        let day = day.to_string();
        self.advance_with(|this| match field {
            Field::Ends => this.dates.ends = Some(day),
            _ => this.dates.on = Some(day),
        })
    }

    /// Takes `answer` to the repeat's pick: a rule, or none.
    pub(super) fn repeat_answered(&mut self, answer: &str) -> Next {
        let rule = if answer == NO_REPEAT { "" } else { answer };
        self.advance_with(|this| {
            this.dates.rule = Some(rule.to_owned());
            if rule.is_empty() {
                this.dates.ends = Some(String::new());
            }
        })
    }

    /// What `s` asks next: the day, the repeat, whether it stops and its last day, then the
    /// change.
    pub(super) fn schedule_next(&mut self) -> Next {
        let dates = &self.dates;
        match (&dates.on, &dates.rule, &dates.ends) {
            (None, _, _) => {
                let default = day_of(&dates.had_on);
                self.ask(Field::Date, date("Date: ", default))
            }
            (Some(on), None, _) => {
                let ask = self.repeat_prompt(on);
                self.ask(Field::Repeat, ask)
            }
            (Some(_), Some(_), None) => {
                let ask = Ask::YesNo("Stop repeating on a date?".into());
                self.ask(Field::StopRepeating, ask)
            }
            (Some(on), Some(rule), Some(ends)) => Next::Run(Change::Schedule {
                task: self.of.read().clone(),
                on: on.clone(),
                rule: rule.clone(),
                ends: ends.clone(),
            }),
        }
    }

    /// What `y` to stopping the repeat asks: its last day.
    pub(super) fn ends_prompt(&mut self) -> Next {
        let default = day_of(&self.dates.had_ends);
        self.ask(Field::Ends, date("Last date: ", default))
    }

    /// What a project's `m` asks next: whether to set a review date, the date, then the change.
    pub(super) fn someday_next(&mut self) -> Next {
        let Of::Project(project) = &self.of else {
            return cancelled();
        };
        let project = project.clone();
        match (&self.dates.on, self.dates.no_review) {
            (None, false) => {
                let ask = Ask::YesNo("Set a review date?".into());
                self.ask(Field::SetReview, ask)
            }
            (review, _) => Next::Run(Change::ProjectSomeday {
                project,
                review: review.clone(),
            }),
        }
    }

    /// What `y` to setting a review date asks: the date.
    pub(super) fn review_prompt(&mut self) -> Next {
        let default = day_of(&self.dates.had_on);
        self.ask(Field::Review, date("Review on: ", default))
    }

    /// The repeat's pick for a task scheduled `on`: its own rule first, then none, then the
    /// presets; any rule may be typed.
    fn repeat_prompt(&self, on: &str) -> Ask {
        let presets = day_of(on).map_or_else(Vec::new, |day| presets(day).to_vec());
        // A rule enghi gave that was cut or written out is not offered, so `RET` never sends
        // back what enghi did not hold: enghi's rules are plain ASCII.
        let had = self.dates.had_rule.trim();
        let plain = had.bytes().all(|b| b.is_ascii_graphic() && b != b'\\');
        let current = if plain { had } else { "" };
        let mut items: Vec<(String, String)> = Vec::with_capacity(presets.len() + 2);
        if !current.is_empty() {
            let note = (presets.iter())
                .find(|(rule, _)| rule == current)
                .map_or(CURRENT_RULE, |(_, note)| note.as_str());
            items.push((current.to_owned(), note.to_owned()));
        }
        items.push((NO_REPEAT.to_owned(), String::new()));
        items.extend(presets.into_iter().filter(|(rule, _)| rule != current));
        let (items, notes) = items.into_iter().unzip();
        Ask::Pick {
            label: "Repeat: ",
            items,
            notes,
            takes_input: true,
            history: "enghi-repeat",
        }
    }
}

fn date(label: &'static str, default: Option<Date>) -> Ask {
    Ask::Date { label, default }
}

#[cfg(test)]
#[path = "dates_tests.rs"]
mod tests;
