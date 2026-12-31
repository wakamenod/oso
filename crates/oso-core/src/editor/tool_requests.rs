//! What commands asked of the outside tools the host drives, each kept until the host takes it:
//! jejeje and enghi (ADR 0191), and Flutter (ADR 0343), with the logs its apps run in.
//!
//! Must not depend on: what a request means, or the host's threads; `jejeje`, `enghi` and
//! `flutter` add the requests and give them.

use std::path::PathBuf;

use crate::buffer::BufferId;

use super::debugging::Debugging;
use super::{EnghiRequest, FlutterRequest, FlutterState, JejejeRequest};

/// The requests of each tool, oldest first.
#[derive(Debug, Default)]
pub(super) struct ToolRequests {
    pub(super) jejeje: Vec<JejejeRequest>,
    pub(super) enghi: Vec<EnghiRequest>,
    pub(super) debugging: Debugging,
    pub(super) flutter: Vec<FlutterRequest>,
    /// The logs of the Flutter apps that run, in the order they began.
    pub(super) flutter_runs: Vec<BufferId>,
    /// How the Flutter app of each project's root does.
    pub(super) flutter_states: Vec<(PathBuf, FlutterState)>,
    /// The person's saves reload no Flutter app: `[flutter] reload-on-save` or the command says so.
    pub(super) no_reload_on_save: bool,
}
