//! How a session call is logged: a brief's, a reason's or a draft's length only, as they are
//! the agent's text, and are never logged.
//!
//! Must not depend on: sockets, threads, editor state or the sessions module.

use super::Call;

/// Its `Debug` gives a brief's or a draft's length only: they are the agent's text, and are
/// never logged.
impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let brief = |brief: Option<&String>| brief.map(|text| format!("{} bytes", text.len()));
        match self {
            Self::StartWorktree { brief: text, .. } => f
                .debug_struct("StartWorktree")
                .field("brief", &brief(Some(text)))
                .finish_non_exhaustive(),
            Self::Start { brief: text, .. } => f
                .debug_struct("Start")
                .field("brief", &brief(text.as_ref()))
                .finish_non_exhaustive(),
            Self::Answer { reason, .. } => f
                .debug_struct("Answer")
                .field("reason", &brief(reason.as_ref()))
                .finish_non_exhaustive(),
            Self::DraftSet { text, .. } => f
                .debug_struct("DraftSet")
                .field("text", &brief(Some(text)))
                .finish_non_exhaustive(),
            other => f.write_str(other.name()),
        }
    }
}
