//! Which values stand behind which lines while a program stands (ADR 0371): of the variables of the call
//! looked at, each behind the line that declares it, and those that the line of the call names behind that one.
//!
//! Must not depend on: the editor's state, a debugger or the disk; it says what to ask for.
//!
//! - The debugger is asked for the declaring line of each variable, at each stop anew: two blocks of one
//!   function can have a variable of one name, so a line known by the name could be the other one's.
//! - **A name is the variable declared last above the line.** The debugger lists one that an inner one hides
//!   too, and none of a block that has ended.
//! - One declared at the line of the call or further down is not shown: it is not set yet.
//! - What is shown stays until the next is known, or until the program runs for longer than a step takes, so
//!   that nothing flickers as one steps.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use oso_core::editor::LineValue;
use oso_dap::answer::Place;
use oso_dap::session::Order;

/// The most declaring lines asked for at once, so that the session has room for other questions.
const MAX_ASKED: usize = 48;
/// What stands between a name and the place that the debugger adds to it, if several have the name.
const TWIN: &str = " @ ";

/// A variable of the call looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Local<'a> {
    pub name: &'a str,
    pub value: &'a str,
    pub changed: bool,
    /// What the debugger is asked with for the line that declares it.
    pub declared: Option<i64>,
}

impl<'a> Local<'a> {
    /// Its name in the code, if it has one there.
    fn plain_name(&self) -> Option<&'a str> {
        let name = self
            .name
            .split_once(TWIN)
            .map_or(self.name, |(name, _)| name);
        let starts = name.starts_with(|c: char| is_word(c) && !c.is_numeric());
        (starts && name.chars().all(is_word)).then_some(name)
    }

    /// Its text behind a line, if its value has one of its own: not an address alone, nor a type at one.
    fn shown(&self) -> Option<LineValue> {
        let value = self.value.trim();
        let address = |text: &str| {
            let digits = text.strip_prefix("0x");
            digits.is_some_and(|digits| digits.chars().all(|c| c.is_ascii_hexdigit()))
        };
        // A pointer to what has a text shows it after the address.
        let value = match value.split_once(' ') {
            Some((first, rest)) if address(first) => rest.trim_start(),
            _ => value,
        };
        let bare = (value.rsplit_once(TWIN)).is_some_and(|(_, last)| address(last));
        if value.is_empty() || address(value) || bare {
            return None;
        }
        Some(LineValue {
            name: self.plain_name()?.to_owned(),
            value: value.to_owned(),
            changed: self.changed,
        })
    }
}

/// Where the call looked at is: its file as the debugger names it, and its row there.
#[derive(Clone, Copy, Debug)]
pub(super) struct At<'a> {
    pub source: &'a Path,
    pub row: usize,
}

/// The values behind the lines of a file, by their rows in the text built from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rows {
    /// The file, links followed.
    pub path: PathBuf,
    pub rows: Vec<(usize, Vec<LineValue>)>,
}

/// What is known of the declaring lines at this stop, and what is shown.
#[derive(Debug, Default)]
pub(super) struct Behind {
    /// By the debugger's number. None for one that is still asked for.
    places: HashMap<i64, Option<Result<Place, Unknown>>>,
    shown: Option<Rows>,
    /// The file of the call, if all is known but the file is not open yet.
    opens: Option<PathBuf>,
    /// How often `shown` changed.
    changed: u64,
}

/// The debugger does not say where a variable is declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Unknown;

impl Behind {
    /// The program stands anew: the debugger's numbers are others.
    pub(super) fn stopped(&mut self) {
        self.places.clear();
        self.opens = None;
    }

    /// Asks for the lines that declare `locals`, of those not asked for yet at this stop.
    pub(super) fn ask(&mut self, locals: &[Local<'_>]) -> Vec<Order> {
        let mut orders = Vec::new();
        for of in locals.iter().filter_map(|local| local.declared) {
            if orders.len() < MAX_ASKED && !self.places.contains_key(&of) {
                self.places.insert(of, None);
                orders.push(Order::Place { of });
            }
        }
        orders
    }

    /// The debugger answered for the number `of`.
    pub(super) fn told(&mut self, of: i64, place: Option<Place>) {
        // One of a stop before is not waited for.
        if let Some(known) = self.places.get_mut(&of) {
            *known = Some(place.ok_or(Unknown));
        }
    }

    pub(super) fn waits(&self) -> bool {
        self.places.values().any(Option::is_none)
    }

    /// What is shown, and how often it changed.
    pub(super) fn shown(&self) -> (Option<&Rows>, u64) {
        (self.shown.as_ref(), self.changed)
    }

    /// The file that is waited for.
    pub(super) fn opens(&self) -> Option<&Path> {
        self.opens.as_deref()
    }

    /// All is known, and nothing shows until the file at `path` is open.
    pub(super) fn wait_for_file(&mut self, path: PathBuf) {
        self.show(None);
        self.opens = Some(path);
    }

    pub(super) fn show(&mut self, rows: Option<Rows>) {
        self.opens = None;
        if self.shown != rows {
            self.shown = rows;
            self.changed += 1;
        }
    }

    /// The values behind lines, by row, for the call at `at`, whose line names `names`.
    pub(super) fn rows(
        &self,
        locals: &[Local<'_>],
        at: At<'_>,
        names: &[&str],
    ) -> Vec<(usize, Vec<LineValue>)> {
        let row_of = |local: &Local<'_>| match self.places.get(&local.declared?)? {
            Some(Ok(place)) if place.path == at.source => Some(place.row as usize),
            _ => None,
        };
        let set: Vec<(usize, &Local<'_>)> = (locals.iter())
            .filter_map(|local| Some((row_of(local)?, local)))
            .filter(|(row, _)| *row < at.row)
            .collect();
        let mut rows: BTreeMap<usize, Vec<LineValue>> = BTreeMap::new();
        for (row, local) in &set {
            if let Some(shown) = local.shown() {
                rows.entry(*row).or_default().push(shown);
            }
        }
        // Of two on one line the debugger tells the inner one last.
        let named = |name: &&str| {
            let of_name = set
                .iter()
                .filter(|(_, local)| local.plain_name() == Some(name));
            of_name.max_by_key(|(row, _)| *row)?.1.shown()
        };
        let here: Vec<LineValue> = names.iter().filter_map(named).collect();
        if !here.is_empty() {
            rows.insert(at.row, here);
        }
        rows.into_iter().collect()
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The names in `line` that can be a variable's, each once, in order. `is_code` says of a byte whether it is
/// in no comment and no string. Parts, `cart.price`, calls, macros and paths are left out.
pub(super) fn names(line: &str, is_code: impl Fn(usize) -> bool) -> Vec<&str> {
    let mut found: Vec<&str> = Vec::new();
    let mut rest = 0;
    while let Some(start) = line[rest..].find(is_word).map(|at| rest + at) {
        let len = line[start..].find(|c| !is_word(c));
        let end = len.map_or(line.len(), |len| start + len);
        rest = end;
        let (before, after) = (line[..start].trim_end(), line[end..].trim_start());
        // `..` is a range's.
        let part = (before.ends_with('.') && !before.ends_with(".."))
            || ["->", "::"].iter().any(|sign| before.ends_with(sign));
        let called = after.starts_with('(')
            || after.starts_with("::")
            || after.starts_with('!') && !after.starts_with("!=");
        let name = &line[start..end];
        let number = name.starts_with(char::is_numeric);
        if !part && !called && !number && is_code(start) && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

#[cfg(test)]
mod tests;
