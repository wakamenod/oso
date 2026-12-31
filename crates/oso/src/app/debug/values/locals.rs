//! The variables of the call looked at, for the ends of the lines (ADR 0371).
//!
//! Must not depend on: the editor's state, a debugger or the disk.

use super::Values;
use crate::app::debug::behind::Local;

impl Values {
    /// Those of the first scope, which is asked for by itself, or `None` while they are not known. None at all in
    /// a call that has no variables, or whose variables the debugger does not tell.
    pub(in crate::app::debug) fn locals(&self) -> Option<Vec<Local<'_>>> {
        let here = self.fresh && !self.dim && self.coming.is_none();
        let tree = self.shown.as_ref().filter(|_| here)?;
        let of_scope = tree.scopes.first().map(|at| &tree.nodes[*at].children);
        let local = |at: &usize| {
            let node = &tree.nodes[*at];
            Local {
                name: &node.name,
                value: &node.value,
                changed: node.changed,
                declared: node.declared,
            }
        };
        Some(of_scope.into_iter().flatten().map(local).collect())
    }
}
