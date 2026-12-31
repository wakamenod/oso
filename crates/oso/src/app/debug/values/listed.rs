//! The values that show in the debugger's window, as text for a session (ADR 0371, ADR 0373).
//!
//! Must not depend on: the editor's state, a debugger or the disk.
//!
//! - A value that is closed gives its own words and says that it is not opened, also where its parts are known.
//! - What is said before a send has the outer names and how many go, never a value.

use oso_core::editor::Handed;

use super::super::hand_over::{MAX_ROWS, cut};
use super::{Parts, Tree, Values, Wanted};

impl Values {
    /// The values that the rows show, as text for a session, or why none can go: not while any is asked for. Those
    /// `wanted` by a look go too, and no expression that was typed, as it can hold what is secret.
    pub(in crate::app::debug) fn handed(&self, wanted: &Wanted) -> Result<Handed, &'static str> {
        let tree = self.shown.as_ref().filter(|_| self.coming.is_none());
        let Some(tree) = tree.filter(|tree| self.fresh && !tree.waits()) else {
            return Err("The variables are still asked for");
        };
        let Some(looked_at) = wanted.looked_at() else {
            return Err("The values are still asked for");
        };
        let mut listed = Listed::default();
        for (nth, scope) in tree.scopes.iter().enumerate() {
            let open = tree.nodes[*scope].parts != Parts::Closed;
            if open && nth > 0 && listed.count < MAX_ROWS {
                listed.text += &format!("{}:\n", cut(&tree.nodes[*scope].name));
            }
            if open {
                listed.under(tree, *scope, 0);
            }
        }
        let looked_at: Vec<&Tree> = (looked_at.into_iter())
            .filter(|tree| tree.nodes.len() > 1)
            .collect();
        if !looked_at.is_empty() && listed.count < MAX_ROWS {
            listed.text += "Looked at:\n";
        }
        for tree in looked_at {
            listed.under(tree, 0, 0);
        }
        if listed.count == 0 {
            return Err("No variables are known in this call");
        }
        let names = listed.names.join(", ");
        let said = match listed.count {
            1 => format!("1 value ({names})"),
            count if count > MAX_ROWS => format!("{MAX_ROWS} of {count} values ({names})"),
            count => format!("{count} values ({names})"),
        };
        if listed.count > MAX_ROWS {
            listed.text += &format!("and {} more\n", listed.count - MAX_ROWS);
        }
        let text = listed.text;
        Ok(Handed { said, text })
    }
}

/// The values shown, as text: at most [`MAX_ROWS`], and all of them counted.
#[derive(Default)]
struct Listed {
    text: String,
    count: usize,
    /// The names of the outer ones in the text.
    names: Vec<String>,
}

impl Listed {
    /// Adds the values under the node `at`, `depth` levels in.
    fn under(&mut self, tree: &Tree, at: usize, depth: usize) {
        let node = &tree.nodes[at];
        for child in &node.children {
            self.node(tree, *child, depth);
        }
        let more = match &node.parts {
            Parts::Failed(_) => "(not known)",
            Parts::Open if node.more => "(more, not opened)",
            Parts::Open if node.full => "(more, not kept)",
            _ => return,
        };
        if self.count <= MAX_ROWS {
            self.text += &format!("{}{more}\n", "  ".repeat(depth));
        }
    }

    fn node(&mut self, tree: &Tree, at: usize, depth: usize) {
        let node = &tree.nodes[at];
        self.count += 1;
        if self.count <= MAX_ROWS {
            let name = if node.name.is_empty() {
                "(no name)".to_owned()
            } else {
                cut(&node.name)
            };
            self.text += &format!("{}{name}", "  ".repeat(depth));
            match &node.kind {
                _ if !node.value.is_empty() => self.text += &format!(" = {}", cut(&node.value)),
                Some(kind) => self.text += &format!(": {}", cut(kind)),
                None => {}
            }
            if node.holds.is_some() && node.parts == Parts::Closed {
                self.text += "  (not opened)";
            }
            self.text.push('\n');
            if depth == 0 {
                self.names.push(name);
            }
        }
        if node.parts != Parts::Closed {
            self.under(tree, at, depth + 1);
        }
    }
}
