//! The variables of the call looked at, as `*debug: NAME*` shows them (ADR 0371): which are known, which
//! are open, and which changed since the program stood before.
//!
//! Must not depend on: the editor's state, a debugger or the disk; it says what to ask for.
//!
//! - The parts of a value are asked for only once it is opened. What was open stays so over a step, known by
//!   the names on the way to it, as the debugger's numbers hold for one stop alone.
//! - After a step the values before it stay, dim, until those now are there, so that nothing flickers. Those of
//!   another call stay only for a moment, and never stand under the calls of one whose values are late.
//! - A changed value is marked only if it had one at the stop before, in the same call.
//! - They are kept in memory alone, and go with the stop after.

use std::collections::{HashMap, HashSet};

use oso_core::syntax::Highlight;
use oso_dap::answer::{Scope, Variable, Variables};
use oso_dap::session::Order;

use super::names::readable;
use super::stack::{Row, Shown};

mod listed;
mod locals;
mod route;
mod wanted;

pub(super) use wanted::{Place, Wanted};

/// The most values kept of one call.
const MAX_VALUES: usize = 2000;
/// How deep values are opened.
const MAX_DEPTH: usize = 32;
/// The most values opened again by themselves at a stop; more questions than the session holds are lost.
const MAX_AGAIN: usize = 24;
/// The same for a value that a key asked for.
const MAX_AGAIN_OF_ONE: usize = 3;
/// The widest names after which the values still stand in one column.
const NAME_CELLS: usize = 16;

/// A name, which of the ones of that name beside it this is, and how many there are: with one more or less
/// of them it is another, as nothing says which one is new.
pub(super) type Key = (String, usize, usize);
/// The way to a value from its scope.
pub(super) type Way = Vec<Key>;

/// Which call values are of, over the stops: its function, its thread, and how many calls led to it if all
/// are known, so that a function that calls itself is not taken for its caller.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Of {
    pub name: String,
    pub thread: Option<i64>,
    pub depth: Option<usize>,
}

/// A question for the debugger: the parts of `of`, from the one numbered `from`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ask {
    pub of: i64,
    pub from: u32,
}

impl Ask {
    pub(super) fn order(self) -> Order {
        let Self { of, from } = self;
        Order::Variables { of, from }
    }
}

/// What is known of the parts of a value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Parts {
    #[default]
    Closed,
    Asked,
    Open,
    /// They could not be had, and why.
    Failed(String),
}

/// A scope, or a value in one.
#[derive(Debug)]
struct Node {
    way: Way,
    name: String,
    value: String,
    kind: Option<String>,
    /// Whether it had another value at the stop before.
    changed: bool,
    holds: Option<i64>,
    /// What the debugger is asked with for the line that declares it.
    declared: Option<i64>,
    parts: Parts,
    /// The numbers of its parts among the nodes.
    children: Vec<usize>,
    /// Whether the debugger has more of them.
    more: bool,
    /// Whether some are let go, as too many are kept.
    full: bool,
}

/// The values of one call at one stop.
#[derive(Debug, Default)]
struct Tree {
    of: Of,
    /// The debugger's number of the call. Those of the scopes may be the same in each call.
    frame: i64,
    nodes: Vec<Node>,
    scopes: Vec<usize>,
    /// Whether the scopes were told.
    told: bool,
    /// How many were opened again by themselves.
    again: usize,
    /// Why there are none.
    failed: Option<String>,
}

/// The variables, and what is remembered of them from stop to stop.
#[derive(Debug, Default)]
pub(super) struct Values {
    shown: Option<Tree>,
    /// Whether `shown` are of this stop.
    fresh: bool,
    /// Whether they are drawn dim, as they are of a stop before and no others came for a while.
    dim: bool,
    /// Those of a stop or a call that are still asked for, while `shown` are of the one before.
    coming: Option<Tree>,
    /// Whether what came of `coming` is shown though some is missing.
    late: bool,
    open: HashSet<(String, Way)>,
    /// Whether they are one value that a key asked for, with its parts.
    one: bool,
    /// The values known of each call at this stop, and at the one before.
    now: HashMap<Of, HashMap<Way, String>>,
    before: HashMap<Of, HashMap<Way, String>>,
}

impl Tree {
    fn waits(&self) -> bool {
        !self.told || self.nodes.iter().any(|node| node.parts == Parts::Asked)
    }

    /// The node that waits for the parts asked for with `ask`.
    fn node_for(&self, ask: Ask) -> Option<usize> {
        self.nodes.iter().position(|node| {
            node.parts == Parts::Asked
                && node.holds == Some(ask.of)
                && node.children.len() == ask.from as usize
        })
    }

    /// Whether there is something to show: the first scope that was asked for.
    fn has_some(&self) -> bool {
        let first = (self.scopes.iter().map(|at| &self.nodes[*at].parts))
            .find(|parts| **parts != Parts::Closed);
        self.told && first != Some(&Parts::Asked)
    }

    fn values(&self) -> HashMap<Way, String> {
        (self.nodes.iter())
            .filter(|node| node.way.len() > 1)
            .map(|node| (node.way.clone(), node.value.clone()))
            .collect()
    }

    /// Notes that the parts of `node` are asked for from the first one not known, and says the question.
    fn ask(&mut self, node: usize) -> Option<Ask> {
        let node = &mut self.nodes[node];
        let of = node.holds.filter(|_| node.way.len() <= MAX_DEPTH)?;
        node.parts = Parts::Asked;
        let from = u32::try_from(node.children.len()).ok()?;
        Some(Ask { of, from })
    }

    /// Adds `variables` as parts of the node `at`.
    fn add(&mut self, at: usize, told: Variables, before: Option<&HashMap<Way, String>>) {
        let room = MAX_VALUES.saturating_sub(self.nodes.len());
        let had = self.nodes[at].children.len();
        let come = told.variables.len();
        let more = told.cut || come >= oso_dap::limits::VARIABLES_MAX;
        self.nodes[at].full = come > room || (more && come == room);
        self.nodes[at].more = more && !self.nodes[at].full;
        self.nodes[at].parts = Parts::Open;
        for variable in told.variables.into_iter().take(room) {
            let Variable {
                name,
                value,
                kind,
                holds,
                declared,
            } = variable;
            let next = self.nodes.len();
            self.nodes[at].children.push(next);
            self.nodes.push(Node {
                way: Way::new(),
                name,
                value,
                kind,
                changed: false,
                holds,
                declared,
                parts: Parts::Closed,
                children: Vec::new(),
                more: false,
                full: false,
            });
        }
        if had < self.nodes[at].children.len() {
            self.name_ways(at, before);
        }
    }

    /// Gives each part of the node `at` its way, those of one name told apart by their order, and marks those
    /// that had another value `before`.
    fn name_ways(&mut self, at: usize, before: Option<&HashMap<Way, String>>) {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for child in &self.nodes[at].children {
            *counts.entry(self.nodes[*child].name.clone()).or_default() += 1;
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        for child in self.nodes[at].children.clone() {
            let name = self.nodes[child].name.clone();
            let nth = seen.entry(name.clone()).or_default();
            let mut way = self.nodes[at].way.clone();
            way.push((name.clone(), *nth, counts[&name]));
            *nth += 1;
            let node = &mut self.nodes[child];
            let had = before.and_then(|before| before.get(&way));
            node.changed = had.is_some_and(|had| *had != node.value);
            node.way = way;
        }
    }
}

impl Values {
    /// For one value that a key asks for.
    pub(super) fn of_one() -> Self {
        Self {
            one: true,
            ..Self::default()
        }
    }

    /// The program stands anew: what was known is of the stop before.
    pub(super) fn stopped(&mut self) {
        self.keep_known();
        self.before = std::mem::take(&mut self.now);
        self.coming = None;
        self.fresh = false;
    }

    /// Those shown are of a stop before, and are for now all there is.
    pub(super) fn fade(&mut self) {
        self.dim = true;
        // No answer comes any more while the program runs.
        if self.shown.is_none() {
            self.coming = None;
        }
    }

    /// The program stands where it did, as a step was refused. Whether all that was asked for is there, as
    /// what came meanwhile was let go.
    pub(super) fn stay(&mut self) -> bool {
        let shown = self.shown.as_ref().filter(|_| self.fresh);
        let whole = self.coming.is_none() && shown.is_some_and(|tree| !tree.waits());
        self.dim &= !whole;
        whole
    }

    /// The program stands where no call is known.
    pub(super) fn none(&mut self) {
        (self.shown, self.coming) = (None, None);
    }

    fn keep_known(&mut self) {
        // Without its place among the calls, it could be another one of its function.
        let known = self
            .shown
            .as_ref()
            .filter(|tree| self.fresh && tree.of.depth.is_some());
        if let Some(tree) = known {
            self.now.insert(tree.of.clone(), tree.values());
        }
    }

    /// The person looks at the call `of`, the debugger's `frame`, whose scopes are asked for.
    pub(super) fn look_at(&mut self, of: Of, frame: i64) {
        self.keep_known();
        self.late = false;
        self.coming = Some(Tree {
            of,
            frame,
            ..Tree::default()
        });
    }

    /// Whether the values of the call looked at are still asked for.
    pub(super) fn wait(&self) -> bool {
        self.coming.is_some()
    }

    /// They are asked for since a while: what is there is shown, and else the old ones are dim, or gone if
    /// they are another call's.
    pub(super) fn late(&mut self) {
        self.late = true;
        self.settle();
        if let Some(coming) = &self.coming {
            self.dim = true;
            self.shown.take_if(|shown| shown.of != coming.of);
        }
    }

    /// The scopes of the call `frame`: the first that is not slow is opened. What to ask for.
    pub(super) fn scopes(&mut self, frame: i64, told: Result<Vec<Scope>, String>) -> Vec<Ask> {
        let asked = |tree: &&mut Tree| !tree.told && tree.frame == frame;
        let Some(tree) = self.coming.as_mut().filter(asked) else {
            return Vec::new();
        };
        tree.told = true;
        let mut asks = Vec::new();
        match told {
            Err(why) => tree.failed = Some(why),
            Ok(scopes) => {
                let first = (scopes.iter()).position(|scope| !scope.slow && scope.holds.is_some());
                for (at, scope) in scopes.into_iter().enumerate() {
                    let way = vec![(scope.name.clone(), 0, 1)];
                    let open = (tree.of.name.clone(), way.clone());
                    let again = !scope.slow && self.open.contains(&open);
                    tree.scopes.push(tree.nodes.len());
                    tree.nodes.push(Node {
                        way,
                        name: scope.name,
                        value: String::new(),
                        kind: None,
                        changed: false,
                        holds: scope.holds,
                        declared: None,
                        parts: Parts::Closed,
                        children: Vec::new(),
                        more: false,
                        full: false,
                    });
                    if Some(at) == first || again {
                        asks.extend(tree.ask(tree.nodes.len() - 1));
                    }
                }
            }
        }
        self.settle();
        asks
    }

    /// Whether the parts asked for with `ask` are still to come.
    pub(super) fn waits_for(&self, ask: Ask) -> bool {
        let shown = self.shown.as_ref().filter(|_| self.fresh);
        (self.coming.iter().chain(shown)).any(|tree| tree.node_for(ask).is_some())
    }

    /// The parts asked for with `ask`, or why there are none. What to ask for next.
    pub(super) fn parts(&mut self, ask: Ask, told: Result<Variables, String>) -> Vec<Ask> {
        // The numbers of an earlier stop may be used again.
        let shown = self.shown.as_mut().filter(|_| self.fresh);
        let trees = [self.coming.as_mut(), shown];
        let found =
            (trees.into_iter().flatten()).find_map(|tree| Some((tree.node_for(ask)?, tree)));
        let Some((at, tree)) = found else {
            return Vec::new();
        };
        let mut asks = Vec::new();
        let most = if self.one {
            MAX_AGAIN_OF_ONE
        } else {
            MAX_AGAIN
        };
        match told {
            Err(why) => tree.nodes[at].parts = Parts::Failed(why),
            Ok(told) => {
                let before = self.before.get(&tree.of);
                tree.add(at, told, before);
                for nth in ask.from as usize..tree.nodes[at].children.len() {
                    let child = tree.nodes[at].children[nth];
                    let open = (tree.of.name.clone(), tree.nodes[child].way.clone());
                    if tree.again < most && self.open.contains(&open) {
                        tree.again += 1;
                        asks.extend(tree.ask(child));
                    }
                }
            }
        }
        self.settle();
        asks
    }

    /// Shows what comes once all of it is there, or what is there if it is late.
    fn settle(&mut self) {
        let late = self.late;
        let there = |tree: &mut Tree| !tree.waits() || (late && tree.has_some());
        if let Some(tree) = self.coming.take_if(there) {
            self.shown = Some(tree);
            (self.fresh, self.dim) = (true, false);
        }
    }

    /// The way to the value `at`, by which it is found again at another stop.
    pub(super) fn way(&self, at: usize) -> Option<&Way> {
        Some(&self.shown.as_ref()?.nodes.get(at)?.way)
    }

    /// `RET` on the value `at`: opens or closes it. What to ask for, or why nothing is done.
    pub(super) fn turn(&mut self, at: usize) -> Result<Option<Ask>, &'static str> {
        if self.coming.is_some() || !self.fresh {
            return Err("The values are still asked for");
        }
        let Some(tree) = &mut self.shown else {
            return Ok(None);
        };
        let Some(node) = tree.nodes.get_mut(at) else {
            return Ok(None);
        };
        if node.holds.is_none() {
            return Err("This value has no parts");
        }
        let open = (tree.of.name.clone(), node.way.clone());
        match node.parts {
            Parts::Asked => Ok(None),
            Parts::Open => {
                node.parts = Parts::Closed;
                self.open.remove(&open);
                Ok(None)
            }
            // Its parts are known since it was open before.
            Parts::Closed if !node.children.is_empty() => {
                node.parts = Parts::Open;
                self.open.insert(open);
                Ok(None)
            }
            Parts::Closed | Parts::Failed(_) => {
                self.open.insert(open);
                match tree.ask(at) {
                    Some(ask) => Ok(Some(ask)),
                    None => Err("Values are opened no deeper"),
                }
            }
        }
    }

    /// `RET` on the row for more parts of the value `at`.
    pub(super) fn more(&mut self, at: usize) -> Option<Ask> {
        let here = self.coming.is_none() && self.fresh;
        let tree = self.shown.as_mut().filter(|_| here)?;
        let open = tree
            .nodes
            .get(at)
            .is_some_and(|node| node.parts == Parts::Open && node.more);
        if open { tree.ask(at) } else { None }
    }

    /// Adds the rows to `shown`.
    pub(super) fn rows(&self, shown: &mut Shown) {
        let Some(tree) = self.shown.as_ref().or(self.coming.as_ref()) else {
            return;
        };
        let quiet = Some(Highlight::SessionQuiet);
        shown.word("Variables", Some(Highlight::Heading));
        shown.word(&format!("  {}", readable(&tree.of.name)), quiet);
        shown.end(Row::Words);
        if !tree.told {
            shown.word("  asking\u{2026}", quiet);
            return shown.end(Row::Words);
        }
        if let Some(why) = &tree.failed {
            shown.word(&format!("  not known: {why}"), quiet);
            return shown.end(Row::Words);
        }
        let drawing = Drawing {
            tree,
            dim: self.dim,
            item: None,
        };
        for (nth, scope) in tree.scopes.iter().enumerate() {
            // The first scope's values stand without its name, as they are what one looks for.
            if nth == 0 && tree.nodes[*scope].parts != Parts::Closed {
                drawing.under(shown, *scope, 0);
            } else {
                drawing.node(shown, *scope, 0, 0);
            }
        }
    }
}

/// A tree as it is drawn.
struct Drawing<'a> {
    tree: &'a Tree,
    dim: bool,
    /// The number, the name and the note of the row that a key asked for, if it is one's.
    item: Option<(usize, &'a str, &'a str)>,
}

impl Drawing<'_> {
    /// The rows under the node `at`, `depth` levels in.
    fn under(&self, shown: &mut Shown, at: usize, depth: usize) {
        let node = &self.tree.nodes[at];
        let names = (node.children.iter())
            .map(|child| self.tree.nodes[*child].name.chars().count())
            .filter(|cells| *cells <= NAME_CELLS)
            .max()
            .unwrap_or(0);
        for child in &node.children {
            self.node(shown, *child, depth, names);
        }
        let mut quiet = |words: &str, row| {
            let words = format!("{}{words}", "  ".repeat(depth + 1));
            shown.word(&words, Some(Highlight::SessionQuiet));
            shown.end(row);
        };
        match &node.parts {
            Parts::Asked => quiet("asking\u{2026}", Row::Words),
            Parts::Failed(why) => quiet(&format!("not known: {why}"), Row::Words),
            Parts::Open if node.more => {
                let more =
                    (self.item).map_or(Row::MoreValues(at), |(of, ..)| Row::MoreAsked(of, at));
                quiet("more\u{2026}", more);
            }
            Parts::Open if node.full => quiet("no more are kept", Row::Words),
            Parts::Open if node.children.is_empty() => quiet("nothing here", Row::Words),
            Parts::Open | Parts::Closed => {}
        }
    }

    /// The row of the node `at`, its value after `names` cells, and those under it.
    fn node(&self, shown: &mut Shown, at: usize, depth: usize, names: usize) {
        let node = &self.tree.nodes[at];
        let quiet = Some(Highlight::SessionQuiet);
        let face = |face| if self.dim { quiet } else { face };
        shown.word(&"  ".repeat(depth), None);
        // The sign of parts, then the mark of a change right before the name.
        match (&node.holds, &node.parts) {
            (None, _) => shown.word(" ", None),
            (Some(_), Parts::Closed) => shown.word("\u{25b8}", quiet),
            (Some(_), _) => shown.word("\u{25be}", quiet),
        }
        if node.changed && !self.dim {
            shown.word("*", Some(Highlight::SessionAlert));
        } else {
            shown.word(" ", None);
        }
        let asked = self.item.filter(|_| depth == 0);
        let name = if let Some((_, name, _)) = asked {
            name
        } else if node.name.is_empty() {
            "(no name)"
        } else {
            &node.name
        };
        shown.word(name, face(None));
        let words = if node.value.is_empty() {
            (node.kind.as_deref()).map(|kind| (kind, Highlight::Type))
        } else {
            Some((node.value.as_str(), Highlight::Constant))
        };
        if let Some((words, of)) = words {
            let gap = names.saturating_sub(name.chars().count()) + 2;
            shown.word(&" ".repeat(gap), None);
            shown.word(words, face(Some(of)));
        }
        if let Some((.., note)) = asked.filter(|(.., note)| !note.is_empty()) {
            shown.word(&format!("  ({note})"), quiet);
        }
        shown.end((self.item).map_or(Row::Value(at), |(of, ..)| Row::Asked(of, at)));
        if node.parts != Parts::Closed {
            self.under(shown, at, depth + 1);
        }
    }
}

#[cfg(test)]
mod tests;
