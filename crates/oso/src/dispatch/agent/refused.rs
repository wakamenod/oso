//! Which buffers an agent may read and not change, and what it hears then: the person's own words, and
//! what they keep for themselves.
//!
//! Must not depend on: the channel, or how a command runs.

use oso_core::buffer::Mode;
use oso_core::command::Reach;
use oso_core::editor::Editor;

/// Why the agent may not change a file that a program in a terminal waits for (ADR 0394).
const WAITED_REFUSED: &str = "a program waits for the person to edit this file; ask the person";

/// Why the agent may not change a commit's message the person has in front.
const MESSAGE_REFUSED: &str = "a commit's message is the person's to write; ask the person";

/// Why the agent may not change a review's message before it is sent to it (ADR 0122, Q7).
const REVIEW_MESSAGE_REFUSED: &str = "a review's message is the person's to send; ask the person";

/// Why the agent may not change a brief before the person sends it (ADR 0165).
const BRIEF_REFUSED: &str = concat!(
    "a brief, a message being composed or a plan being edited is the person's to write; ",
    "ask the person"
);

/// Why the agent may not change a buffer of a file the person keeps for themselves: the hosts
/// they let agents open or show them (ADR 0206), or the Org files that tangle unasked (ADR 0228).
const SITES_REFUSED: &str = concat!(
    "that buffer is a file the person keeps for themselves, ",
    "such as the sites agents may open or the Org files that tangle unasked: it is theirs to change"
);

/// Why the agent may not change the current buffer, if it may not.
pub(super) fn change_refusal(editor: &Editor, reach: Reach) -> Option<&'static str> {
    if reach != Reach::Change {
        return None;
    }
    let buffer = editor.current().1;
    // The hosts the person lets agents open or show them are theirs to change, even while
    // shown: the person's next save would write what an agent put in (ADR 0206).
    if buffer.kept_from_agent_changes() {
        return Some(SITES_REFUSED);
    }
    // What a program waits for is the person's: a line of a rebase's list can run a command, and the
    // person's "done" lets the program go on (ADR 0394).
    if buffer.waited_by().is_some() {
        return Some(WAITED_REFUSED);
    }
    // A commit's message is the person's to write until `draft_set` (ADR 0127, Q6), and a
    // pull request's (step 5a); the agent may read them. So is a review's message, which goes
    // to the agent (ADR 0122, step 12, Q7), and a brief, which starts a session as the
    // person's words (ADR 0121 step 4, ADR 0165).
    match buffer.mode() {
        Mode::GitCommit | Mode::GitPrMessage => Some(MESSAGE_REFUSED),
        Mode::ReviewMessage => Some(REVIEW_MESSAGE_REFUSED),
        Mode::Brief | Mode::Composer | Mode::Plan => Some(BRIEF_REFUSED),
        _ => None,
    }
}
