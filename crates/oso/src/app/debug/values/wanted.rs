//! What the person asked for by a key, below the variables of `*debug: NAME*` (ADR 0371): the values looked
//! at, which are asked for anew at each stop, and the expressions worked out, which are not.
//!
//! Must not depend on: the editor's state, a debugger or the disk; it says what to ask for.
//!
//! - **Only a key has an expression worked out**, as that can run the program's code. At another stop or
//!   call its value stays, dim, until the key asks again.
//! - A look that Rust writes with `.` and LLDB takes with `->` shows as the person has it.
//! - A row's value is one of [`Values`], which knows what is open and what changed.

use oso_core::syntax::Highlight;
use oso_dap::answer::{Scope, Variable, Variables};
use oso_dap::ask::{Expression, How};
use oso_dap::session::Order;

use super::super::stack::{Row, Shown};
use super::route::{Next, Route};
use super::{Ask, Drawing, NAME_CELLS, Of, Parts, Tree, Values, Way};

/// The most rows, so that their questions at a stop go beside those for the variables.
const MAX_ITEMS: usize = 10;
/// The most cells of a text that show before its value.
const MAX_TEXT: usize = 48;
/// What a value is asked for with among the parts of values: the debugger's numbers are above 0.
const ITSELF: i64 = i64::MIN;

/// Said while another expression is worked out.
const ONE: &str = "An expression is still worked out";

/// The call that is looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app::debug) struct Place {
    pub of: Of,
    pub frame: i64,
    /// Whether its code is Rust, which LLDB reads as C++.
    pub rust: bool,
}

/// A text that the person asked for, and its value.
#[derive(Debug)]
struct Item {
    id: u64,
    text: Expression,
    how: How,
    values: Values,
    /// What is asked for now, in which call, and whether that is Rust's.
    asked: Option<(i64, Expression, bool)>,
    /// The way that is tried part by part.
    route: Option<Route>,
    /// The way that was found so.
    found: Option<Expression>,
    /// The call that its value is of.
    frame: i64,
}

/// All of them, in the order they were asked for.
#[derive(Debug, Default)]
pub(in crate::app::debug) struct Wanted {
    items: Vec<Item>,
    last: u64,
    /// Whether the expression that is worked out takes long.
    slow: bool,
}

/// What a value that was told leads to.
#[derive(Debug, Default)]
pub(in crate::app::debug) struct Heard {
    pub orders: Vec<Order>,
    /// The item that is known now, or why it is not.
    pub done: Option<usize>,
}

impl Item {
    fn ask(&mut self, text: Expression, rust: bool) -> Order {
        self.asked = Some((self.frame, text.clone(), rust));
        Order::Evaluate {
            frame: self.frame,
            text,
            how: self.how,
        }
    }

    fn begin(&mut self, place: &Place) -> Order {
        self.frame = place.frame;
        self.route = None;
        self.values.look_at(place.of.clone(), place.frame);
        let itself = Scope {
            name: String::new(),
            holds: Some(ITSELF),
            slow: false,
        };
        self.values.scopes(place.frame, Ok(vec![itself]));
        let found = self.found.clone().filter(|_| place.rust);
        self.ask(found.unwrap_or_else(|| self.text.clone()), place.rust)
    }

    fn works(&self) -> bool {
        self.how == How::WorkOut && self.asked.is_some()
    }

    /// Whether the value shown is not of the call `frame` as it stands now.
    fn old(&self, frame: Option<i64>) -> bool {
        self.how == How::WorkOut && (!self.values.fresh || Some(self.frame) != frame)
    }

    /// The text as its row has it, cut so that its value shows beside it.
    fn name(&self) -> String {
        let text = self.text.as_str();
        match text.char_indices().nth(MAX_TEXT) {
            Some((at, _)) => format!("{}\u{2026}", &text[..at]),
            None => text.to_owned(),
        }
    }
}

impl Wanted {
    /// The person asks for `text` in the call `place`. The number of its row, and what to ask for.
    pub(in crate::app::debug) fn want(
        &mut self,
        text: Expression,
        how: How,
        place: &Place,
    ) -> Result<(usize, Order), &'static str> {
        if how == How::WorkOut && self.works() {
            return Err(ONE);
        }
        let there = (self.items.iter()).position(|item| item.text == text && item.how == how);
        let at = match there {
            Some(at) => at,
            None if self.items.len() == MAX_ITEMS => {
                return Err("Ten values are asked for already: d takes one away");
            }
            None => {
                self.last += 1;
                self.items.push(Item {
                    id: self.last,
                    text,
                    how,
                    values: Values::of_one(),
                    asked: None,
                    route: None,
                    found: None,
                    frame: place.frame,
                });
                self.items.len() - 1
            }
        };
        self.slow = false;
        Ok((at, self.items[at].begin(place)))
    }

    /// Asks for the item `at` again, in the call `place`.
    pub(in crate::app::debug) fn again(
        &mut self,
        at: usize,
        place: &Place,
    ) -> Result<Option<Order>, &'static str> {
        let works = self.works();
        let Some(item) = self.items.get_mut(at) else {
            return Ok(None);
        };
        if item.how == How::WorkOut {
            if works {
                return Err(ONE);
            }
            self.slow = false;
        }
        Ok(Some(item.begin(place)))
    }

    /// Takes the item `at` away. One that is still worked out stays, as nothing takes that back.
    pub(in crate::app::debug) fn remove(&mut self, at: usize) -> Result<(), &'static str> {
        if self.items.get(at).is_some_and(Item::works) {
            return Err(ONE);
        }
        if at < self.items.len() {
            self.items.remove(at);
        }
        Ok(())
    }

    /// How the item `at` is asked for.
    pub(in crate::app::debug) fn how(&self, at: usize) -> Option<How> {
        Some(self.items.get(at)?.how)
    }

    /// What tells the item `at` from the others for as long as it is there.
    pub(in crate::app::debug) fn id(&self, at: usize) -> Option<u64> {
        Some(self.items.get(at)?.id)
    }

    /// Whether an expression is worked out now.
    pub(in crate::app::debug) fn works(&self) -> bool {
        self.items.iter().any(Item::works)
    }

    /// It is worked out since a while.
    pub(in crate::app::debug) fn slow(&mut self) {
        self.slow = true;
    }

    /// Whether a look is still asked for.
    pub(in crate::app::debug) fn wait(&self) -> bool {
        (self.items.iter()).any(|item| item.how == How::Look && item.values.wait())
    }

    fn looks(&mut self) -> impl Iterator<Item = &mut Item> {
        (self.items.iter_mut()).filter(|item| item.how == How::Look)
    }

    /// The program stands anew. No answer of the stop before comes any more.
    pub(in crate::app::debug) fn stopped(&mut self) {
        for item in &mut self.items {
            item.values.stopped();
            item.asked = None;
        }
    }

    pub(in crate::app::debug) fn fade(&mut self) {
        for item in &mut self.items {
            item.values.fade();
        }
    }

    pub(in crate::app::debug) fn late(&mut self) {
        self.looks().for_each(|item| item.values.late());
    }

    /// The program stands where it did, as a step was refused. Whether all looks are there.
    pub(in crate::app::debug) fn stay(&mut self) -> bool {
        let mut whole = true;
        for item in &mut self.items {
            whole &= item.values.stay() || item.how == How::WorkOut;
        }
        whole
    }

    /// The person looks at the call `place`: its looks are asked for there.
    pub(in crate::app::debug) fn look_at(&mut self, place: &Place) -> Vec<Order> {
        self.looks().map(|item| item.begin(place)).collect()
    }

    /// What `text` is in the call `frame`, or why that is not known.
    pub(in crate::app::debug) fn valued(
        &mut self,
        (frame, text, how): (i64, &Expression, How),
        told: Result<Variable, String>,
    ) -> Heard {
        let asked = |item: &Item| {
            let of = item.asked.as_ref();
            item.how == how && of.is_some_and(|(at, of, _)| *at == frame && of == text)
        };
        let Some(at) = self.items.iter().position(asked) else {
            return Heard::default();
        };
        let item = &mut self.items[at];
        let rust = item.asked.take().is_some_and(|(.., rust)| rust);
        let next = match (&told, &mut item.route) {
            (told, Some(route)) => route.next(told.is_ok()),
            (Err(_), None) if item.found.take_if(|found| found == text).is_some() => {
                // The way that was found is none here, so it is looked for anew.
                Some(Next::Ask(item.text.as_str().to_owned()))
            }
            (Err(why), None) if rust && how == How::Look && !why.starts_with(NO_ANSWER) => {
                Route::new(text.as_str(), why.clone()).map(|(route, ask)| {
                    item.route = Some(route);
                    Next::Ask(ask)
                })
            }
            _ => None,
        };
        let told = match next {
            Some(Next::Ask(ask)) => match Expression::new(&ask) {
                Some(ask) => {
                    let orders = vec![item.ask(ask, rust)];
                    return Heard { orders, done: None };
                }
                None => told,
            },
            Some(Next::Lost(why)) => Err(why),
            None => told,
        };
        if item.route.take().is_some() && told.is_ok() {
            item.found = Some(text.clone());
        }
        let name = item.text.as_str().to_owned();
        let told = match told {
            Ok(value) => Ok(Variables {
                variables: vec![Variable { name, ..value }],
                cut: false,
            }),
            Err(why) => Err(said(&why, rust && how == How::WorkOut)),
        };
        let itself = Ask {
            of: ITSELF,
            from: 0,
        };
        let asks = item.values.parts(itself, told);
        Heard {
            orders: asks.into_iter().map(Ask::order).collect(),
            done: Some(at),
        }
    }

    /// The parts asked for with `ask`, if one of these waits for them. What to ask for next.
    pub(in crate::app::debug) fn parts(
        &mut self,
        ask: Ask,
        told: Result<Variables, String>,
    ) -> Vec<Ask> {
        (self.items.iter_mut())
            .find(|item| item.values.waits_for(ask))
            .map_or_else(Vec::new, |item| item.values.parts(ask, told))
    }

    /// `RET` on the value `node` of the item `at`: opens or closes it.
    pub(in crate::app::debug) fn turn(
        &mut self,
        at: usize,
        node: usize,
        place: Option<&Place>,
    ) -> Result<Option<Ask>, &'static str> {
        let Some(item) = self.items.get_mut(at) else {
            return Ok(None);
        };
        if item.old(place.map(|place| place.frame)) {
            return Err("This value is from before: g works it out again");
        }
        if node == 0 {
            return Err("This value has no parts");
        }
        item.values.turn(node)
    }

    /// `RET` on the row for more parts of the value `node` of the item `at`.
    pub(in crate::app::debug) fn more(&mut self, at: usize, node: usize) -> Option<Ask> {
        self.items.get_mut(at)?.values.more(node)
    }

    /// By which the row of the value `node` of the item `at` is found again: a value's own row whatever it
    /// says.
    pub(in crate::app::debug) fn key(&self, at: usize, node: usize) -> Option<(u64, Way)> {
        let item = self.items.get(at)?;
        let way = item.values.way(node).filter(|way| way.len() > 2);
        Some((item.id, way.cloned().unwrap_or_default()))
    }

    /// The item `at` in one line, for a person who does not see its row.
    pub(in crate::app::debug) fn said(&self, at: usize) -> Option<String> {
        let item = self.items.get(at)?;
        let tree = item.values.shown.as_ref()?;
        let name = item.name();
        if let Parts::Failed(why) = &tree.nodes[0].parts {
            return Some(format!("{name}: not known: {why}"));
        }
        let node = tree.nodes.get(1)?;
        let value = if node.value.is_empty() {
            node.kind.as_deref().unwrap_or_default()
        } else {
            &node.value
        };
        Some(format!("{name} = {}", super::super::hand_over::cut(value)))
    }

    /// The trees of the looks as they are now, or `None` while one is asked for.
    pub(super) fn looked_at(&self) -> Option<Vec<&Tree>> {
        (self.items.iter())
            .filter(|item| item.how == How::Look)
            .map(|item| {
                let there = item.values.fresh && !item.values.wait();
                (item.values.shown.as_ref()).filter(|tree| there && !tree.waits())
            })
            .collect()
    }

    /// Adds the rows to `shown`, as one looks at the call `frame`.
    pub(in crate::app::debug) fn rows(&self, shown: &mut Shown, frame: Option<i64>) {
        if self.items.is_empty() {
            return;
        }
        shown.word("Asked", Some(Highlight::Heading));
        shown.end(Row::Words);
        let names = (self.items.iter())
            .map(|item| item.name().chars().count())
            .filter(|cells| *cells <= NAME_CELLS)
            .max()
            .unwrap_or(0);
        for (at, item) in self.items.iter().enumerate() {
            let note = match (item.works(), self.slow) {
                (true, false) => "working it out\u{2026}",
                (true, true) => "no answer yet: C-c b k ends the program",
                _ if item.old(frame) => "before; g: again",
                _ => "",
            };
            let tree = item.values.shown.as_ref();
            let failed = tree.map(|tree| match &tree.nodes[0].parts {
                Parts::Failed(why) => Some(why),
                _ => None,
            });
            let name = item.name();
            match (tree, failed) {
                (Some(tree), Some(None)) => {
                    let drawing = Drawing {
                        tree,
                        dim: item.values.dim || !note.is_empty(),
                        item: Some((at, &name, note)),
                    };
                    drawing.node(shown, 1, 0, names);
                }
                (_, failed) => {
                    let quiet = Some(Highlight::SessionQuiet);
                    let gap = names.saturating_sub(name.chars().count()) + 2;
                    shown.word(&format!("  {name}{}", " ".repeat(gap)), None);
                    let words = match failed.flatten() {
                        Some(why) if note.is_empty() => format!("not known: {why}"),
                        Some(why) => format!("not known: {why}  ({note})"),
                        None if !note.is_empty() => note.to_owned(),
                        None => "asking\u{2026}".to_owned(),
                    };
                    shown.word(&words, quiet);
                    shown.end(Row::Asked(at, 0));
                }
            }
        }
    }
}

/// How the client says that no answer came: another question would wait as long.
const NO_ANSWER: &str = "no answer within";

/// What LLDB says of a text, in one line: its first words on what is wrong, without the place in the text
/// and the picture of it. For an expression of `rust` it says how LLDB read it.
fn said(why: &str, rust: bool) -> String {
    // The client hands it over with each line break written out.
    let lines = || (why.split("\\n").map(str::trim)).filter(|line| !line.is_empty());
    let line = (lines().find(|line| line.starts_with("error:")))
        .or_else(|| lines().next())
        .unwrap_or("the debugger does not say why");
    let mut line = line.trim_start_matches("error:").trim_start();
    if line.starts_with("<user expression")
        && let Some((_, rest)) = line.split_once(": ")
    {
        line = rest;
    }
    let line = oso_dap::limits::shown(line, 256);
    if rust {
        format!("{line} (LLDB reads Rust as C++)")
    } else {
        line
    }
}

#[cfg(test)]
mod tests;
