//! What `org-babel-tangle` and `org-tangle-forget` ask of the host (ADR 0228): to tangle an Org
//! buffer, all of it or a part, to go on once the person said yes to its question, and to read
//! which remembered Org file to forget, or to forget one.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or files; the host plans
//! the buffer's text, asks, remembers and writes off the UI thread.

use super::Editor;
use crate::buffer::BufferId;
use crate::org::tangle::Scope;

/// What a tangle command asks of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TangleRequest {
    /// Tangle the Org buffer `buffer`'s blocks that `scope` takes, as its text is now: the
    /// host asks first unless the person said yes to its file's target set.
    Tangle { buffer: BufferId, scope: Scope },
    /// The person said yes to the question the last tangle asked.
    Confirmed,
    /// Read which of the remembered Org files to forget (`org-tangle-forget`).
    ForgetPrompt,
    /// Forget the remembered Org file the prompt gave, as typed or chosen.
    Forget(String),
    /// Visit the target of the row of `*Tangle*` that holds line `line` of `buffer`.
    Visit { buffer: BufferId, line: usize },
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_tangle(&mut self, request: TangleRequest) {
        self.tangle_requests.push(request);
    }

    /// What tangle commands asked of the host, oldest first.
    pub fn take_tangle_requests(&mut self) -> Vec<TangleRequest> {
        std::mem::take(&mut self.tangle_requests)
    }
}

#[cfg(test)]
mod tests {
    use super::TangleRequest;
    use crate::editor::Editor;
    use crate::org::tangle::Scope;

    #[test]
    fn requests_are_taken_in_order_once() {
        let mut editor = Editor::default();
        let buffer = editor.current().0.buffer();
        editor.request_tangle(TangleRequest::Tangle {
            buffer,
            scope: Scope::Block(3),
        });
        editor.request_tangle(TangleRequest::Confirmed);
        assert_eq!(
            editor.take_tangle_requests(),
            [
                TangleRequest::Tangle {
                    buffer,
                    scope: Scope::Block(3)
                },
                TangleRequest::Confirmed
            ]
        );
        assert!(editor.take_tangle_requests().is_empty());
    }
}
