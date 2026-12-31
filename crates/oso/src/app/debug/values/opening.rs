//! How a value opens to its parts, and a list to its items (ADR 0371): a list is looked at by its name first, and
//! the parts of what that gives are asked for.
//!
//! Must not depend on: the editor's state, a debugger or the disk; it says what to ask for.
//!
//! - With oso's setting for declared types, LLDB lists a call's variables without the parts that formatters give,
//!   so a list opens to its raw fields. By its source a look at the same value has them.
//! - **A list is known by its own text, which counts its items.** Nothing else is looked at so: what opens well
//!   as it is stays, and a list whose length oso's formatter does not trust counts none.
//! - Where one name is declared twice, a look finds the inner variable alone. So neither of the two is looked at,
//!   nor what is in them.
//! - If the look gives nothing, the list opens as before.

use oso_dap::ask::{Expression, How};
use oso_dap::session::Order;

use super::{Ask, Node, Parts, Tree, Values};

/// What stands between a name and the place that the debugger adds to it, if several have the name.
const TWIN: &str = " @ ";

/// What became of opening a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Opened {
    /// Its parts are to be asked for.
    Ask(Ask),
    /// It is looked at first: [`Values::take_looks`].
    Look,
    TooDeep,
}

/// Whether `value` is the text of a list that has items, as the formatters of C++, Objective-C, Swift and Rust give
/// it: how many there are.
fn counts_items(value: &str) -> bool {
    // Objective-C's come after an address, some of them quoted.
    let text = match value.split_once(' ') {
        Some((address, rest)) if address.starts_with("0x") => rest.trim_start(),
        _ => value,
    };
    let quoted = text
        .strip_prefix("@\"")
        .and_then(|text| text.strip_suffix('"'));
    let text = quoted.unwrap_or(text);
    let is_count = |number: &str| {
        !number.is_empty() && number != "0" && number.bytes().all(|byte| byte.is_ascii_digit())
    };
    if let Some(size) = text.strip_prefix("size=") {
        return is_count(size.split(' ').next().unwrap_or_default());
    }
    const ITEMS: [&str; 3] = ["value", "element", "key/value pair"];
    text.split_once(' ').is_some_and(|(number, what)| {
        is_count(number) && ITEMS.contains(&what.strip_suffix('s').unwrap_or(what))
    })
}

impl Node {
    /// Whether its parts can be looked at by their own names.
    pub(super) fn leads_on(&self) -> bool {
        self.leads_on && !self.looked && !self.name.contains(TWIN)
    }
}

impl Tree {
    /// Opens the node `at`: notes what is asked for, and says the question.
    pub(super) fn open(&mut self, at: usize) -> Opened {
        let node = &mut self.nodes[at];
        let first = !node.looked && node.children.is_empty() && node.leads_on();
        let path = node
            .path
            .clone()
            .filter(|_| first && counts_items(&node.value));
        if let Some(path) = path {
            node.parts = Parts::Looked;
            self.looks.push(path);
            return Opened::Look;
        }
        self.ask(at).map_or(Opened::TooDeep, Opened::Ask)
    }

    /// The node that waits for a look at `text`.
    fn looks_at(&self, frame: i64, text: &Expression) -> Option<usize> {
        let waits = |node: &Node| node.parts == Parts::Looked && node.path.as_ref() == Some(text);
        (self.frame == frame).then(|| self.nodes.iter().position(waits))?
    }
}

impl Values {
    /// `RET` on the value `at`: opens or closes it. What to ask for, or why nothing is done.
    pub(in crate::app::debug) fn turn(&mut self, at: usize) -> Result<Option<Ask>, &'static str> {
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
            Parts::Asked | Parts::Looked => Ok(None),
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
                match tree.open(at) {
                    Opened::Ask(ask) => Ok(Some(ask)),
                    Opened::Look => Ok(None),
                    Opened::TooDeep => Err("Values are opened no deeper"),
                }
            }
        }
    }

    /// `RET` on the row for more parts of the value `at`.
    pub(in crate::app::debug) fn more(&mut self, at: usize) -> Option<Ask> {
        let here = self.coming.is_none() && self.fresh;
        let tree = self.shown.as_mut().filter(|_| here)?;
        let open = tree
            .nodes
            .get(at)
            .is_some_and(|node| node.parts == Parts::Open && node.more);
        if open { tree.ask(at) } else { None }
    }

    /// The looks that opening values led to, to ask for.
    pub(in crate::app::debug) fn take_looks(&mut self) -> Vec<Order> {
        let trees = self.coming.iter_mut().chain(self.shown.iter_mut());
        let looks = trees.flat_map(|tree| {
            let frame = tree.frame;
            (tree.looks.drain(..)).map(move |text| Order::Evaluate {
                frame,
                text,
                how: How::Look,
            })
        });
        looks.collect()
    }

    /// Whether a value waits for a look at `text` in the call `frame`.
    pub(in crate::app::debug) fn waits_for_look(&self, frame: i64, text: &Expression) -> bool {
        let shown = self.shown.as_ref().filter(|_| self.fresh);
        (self.coming.iter().chain(shown)).any(|tree| tree.looks_at(frame, text).is_some())
    }

    /// A look at `text` gave a value with the parts `holds`, or nothing to open. What to ask for next.
    pub(in crate::app::debug) fn looked(
        &mut self,
        frame: i64,
        text: &Expression,
        holds: Option<i64>,
    ) -> Option<Ask> {
        let shown = self.shown.as_mut().filter(|_| self.fresh);
        let trees = [self.coming.as_mut(), shown];
        let (at, tree) = (trees.into_iter().flatten())
            .find_map(|tree| Some((tree.looks_at(frame, text)?, tree)))?;
        let node = &mut tree.nodes[at];
        node.looked = true;
        node.holds = holds.or(node.holds);
        tree.ask(at)
    }
}

#[cfg(test)]
mod tests;
