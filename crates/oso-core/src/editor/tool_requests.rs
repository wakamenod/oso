//! What commands asked of the outside tools the host drives, each kept until the host takes it:
//! jejeje and enghi (ADR 0191), and Flutter (ADR 0343).
//!
//! Must not depend on: what a request means, or the host's threads; `jejeje`, `enghi` and
//! `flutter` add the requests and give them.

use super::{EnghiRequest, FlutterRequest, JejejeRequest};

/// The requests of each tool, oldest first.
#[derive(Debug, Default)]
pub(super) struct ToolRequests {
    pub(super) jejeje: Vec<JejejeRequest>,
    pub(super) enghi: Vec<EnghiRequest>,
    pub(super) flutter: Vec<FlutterRequest>,
}
