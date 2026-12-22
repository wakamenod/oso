//! Flutter and Dart in the app (ADR 0343): which SDK a project's language server comes from
//! (step 4). Runs, tests and devices come in later steps.
//!
//! Must not depend on: the window system or the drawing.

pub(super) mod find;
