//! enghi's task list (ADR 0191, step 4, E3): the seven lists the float shows, which of them
//! shows, and which row of each is chosen.
//!
//! Must not depend on: the editor, processes or the thread; this is what the list holds and how
//! its keys move through it. `draw` writes it out.
//!
//! - The lists are as enghi.el's task list shows them: the Inbox oldest first, Next the Next
//!   Actions list, then Waiting, Scheduled, Later, Someday and the active projects. Each holds at
//!   most [`api::MAX_ITEMS`], as the calls take.
//! - Each list keeps its own chosen row while another shows, and a reload keeps it on the same
//!   task or project wherever it went, or, if it went, on the row that took its place.

use std::collections::HashSet;

use oso_core::date::Date;

use super::api::{Id, List, Project, Task};

/// The lists in the order Tab goes through them.
pub const TABS: [Tab; 7] = [
    Tab::Tasks(List::Inbox),
    Tab::Tasks(List::Next),
    Tab::Tasks(List::Waiting),
    Tab::Tasks(List::Scheduled),
    Tab::Tasks(List::Later),
    Tab::Tasks(List::Someday),
    Tab::Projects,
];

/// One of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Tasks(List),
    /// The active projects.
    Projects,
}

impl Tab {
    /// What the tab line calls it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Tasks(List::Inbox) => "Inbox",
            Self::Tasks(List::Next) => "Next",
            Self::Tasks(List::Waiting) => "Waiting",
            Self::Tasks(List::Scheduled) => "Scheduled",
            Self::Tasks(List::Later) => "Later",
            Self::Tasks(List::Someday) => "Someday",
            Self::Projects => "Projects",
        }
    }
}

/// Every list, as enghi gave them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lists {
    /// The task lists, in [`TABS`]'s order.
    pub tasks: [Vec<Task>; 6],
    pub projects: Vec<Project>,
    /// The active projects with no next action.
    pub stalled: HashSet<Id>,
}

impl Lists {
    /// How many rows the list at `tab`, an index of [`TABS`], holds.
    pub fn len(&self, tab: usize) -> usize {
        match self.tasks.get(tab) {
            Some(tasks) => tasks.len(),
            None => self.projects.len(),
        }
    }

    /// The id of the row `at` of the list at `tab`.
    fn id(&self, tab: usize, at: usize) -> Option<Id> {
        match self.tasks.get(tab) {
            Some(tasks) => tasks.get(at).map(|task| task.id),
            None => self.projects.get(at).map(|project| project.id),
        }
    }

    /// Puts the Inbox oldest first, as its page does: by the time each was captured.
    pub fn sort_inbox(&mut self) {
        self.tasks[0].sort_by(|a, b| a.created_at.cmp(&b.created_at));
    }
}

/// A list's chosen row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chosen<'a> {
    Task(&'a Task),
    Project(&'a Project),
}

/// Which list shows, the chosen row of each, and what the last action came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// The list shown, an index of [`TABS`].
    pub tab: usize,
    /// Each list's chosen row, as it was last left.
    rows: [usize; TABS.len()],
    /// What the last action came to, for the line above the tabs.
    pub last: Option<String>,
}

impl View {
    /// The view a list opens with: on the Inbox, or on Next when the Inbox is empty, each list
    /// on its first row.
    pub fn new(lists: &Lists) -> Self {
        Self {
            tab: usize::from(lists.len(0) == 0),
            ..Self::default()
        }
    }

    /// The chosen row of the list shown, within it as `lists` holds it now.
    pub fn index(&self, lists: &Lists) -> usize {
        self.rows[self.tab].min(lists.len(self.tab).saturating_sub(1))
    }

    /// The row below the chosen one, if there is one.
    pub fn down(&mut self, lists: &Lists) {
        let last = lists.len(self.tab).saturating_sub(1);
        self.rows[self.tab] = (self.index(lists) + 1).min(last);
    }

    /// The row above the chosen one, if there is one.
    pub fn up(&mut self, lists: &Lists) {
        self.rows[self.tab] = self.index(lists).saturating_sub(1);
    }

    /// The next list, or the first after the last; `back` the one before, or the last. The
    /// list left keeps its row as it shows it.
    pub fn turn(&mut self, lists: &Lists, back: bool) {
        self.rows[self.tab] = self.index(lists);
        let step = if back { TABS.len() - 1 } else { 1 };
        self.tab = (self.tab + step) % TABS.len();
    }

    /// Keeps each list's chosen row on the task or project it was on in `old`, wherever it is
    /// in `new`.
    /// One that went leaves its row to the one that took its place, as enghi.el's list does.
    pub fn carry(&mut self, old: &Lists, new: &Lists) {
        for tab in 0..TABS.len() {
            let at = self.rows[tab].min(old.len(tab).saturating_sub(1));
            let Some(id) = old.id(tab, at) else {
                continue;
            };
            if let Some(found) = (0..new.len(tab)).find(|&i| new.id(tab, i) == Some(id)) {
                self.rows[tab] = found;
            }
        }
    }

    /// The chosen row's task or project, unless the list shown is empty.
    pub fn chosen<'a>(&self, lists: &'a Lists) -> Option<Chosen<'a>> {
        let index = self.index(lists);
        match lists.tasks.get(self.tab) {
            Some(tasks) => tasks.get(index).map(Chosen::Task),
            None => lists.projects.get(index).map(Chosen::Project),
        }
    }
}

/// The day `text` names as `YYYY-MM-DD` exactly, in the years 0001 to 9999 the date prompt
/// reads (ADR 0193), as enghi keeps a day and the date prompt gives one.
pub fn day_of(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = |part: &str, len: usize| {
        (part.len() == len && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u16>().ok())
            .flatten()
    };
    let (year, month, day) = (digits(year, 4)?, digits(month, 2)?, digits(day, 2)?);
    if parts.next().is_some() || year == 0 {
        return None;
    }
    Date::new(
        i64::from(year),
        u8::try_from(month).ok()?,
        u8::try_from(day).ok()?,
    )
}

#[cfg(test)]
#[path = "list_tests.rs"]
pub(super) mod tests;
