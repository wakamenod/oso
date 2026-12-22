//! The backends a native session can run on, a driver each (ADR 0341): `claude` reads and
//! writes the lines of Claude Code's `claude -p`, `acp` those of the Agent Client Protocol
//! alone, and `opencode` what is opencode's on top.
//!
//! Must not depend on: `app`, `dispatch`, threads or the UI; plain functions over lines.

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "opencode's sessions start in ADR 0341's step 6")
)]
pub mod acp;
pub mod claude;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "opencode's sessions start in ADR 0341's step 6")
)]
pub mod opencode;
