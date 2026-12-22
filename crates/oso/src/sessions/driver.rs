//! The backends a native session can run on, a driver each (ADR 0341): `acp` reads and writes
//! the lines of the Agent Client Protocol alone, and `opencode` what is opencode's on top.
//!
//! Must not depend on: `app`, `dispatch`, threads or the UI; plain functions over lines.

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "opencode's sessions start in ADR 0341's step 6")
)]
pub mod acp;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "opencode's sessions start in ADR 0341's step 6")
)]
pub mod opencode;
