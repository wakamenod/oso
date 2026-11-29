//! Default key binding of enghi (ADR 0191): `C-c n c` captures a line to its Inbox. It is
//! bound only while enghi is set up, as the dispatcher leaves out a hidden command's keys.
//! enghi has no menu.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run.
pub const BINDINGS: &[(&str, &str)] = &[("C-c n c", "enghi-capture")];
