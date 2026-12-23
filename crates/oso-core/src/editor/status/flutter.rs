//! A Flutter app's segment of the headers of its project's Dart buffers (ADR 0343).
//!
//! Must not depend on: the host's window, threads or I/O; it reads the state the host gave.

use super::cut::push_cut;
use super::{GAP, Status};
use crate::editor::FlutterState;

/// The most cells a device's name takes.
const DEVICE_CELLS: usize = 24;

/// `flutter: building`, `flutter: iPhone 16`, `flutter: reload failed` or `flutter: stopping` and
/// the gap after it into `status.flutter`, or nothing, and whether something failed.
pub(super) fn push_flutter(status: &mut Status, state: Option<&FlutterState>) {
    let out = &mut status.flutter;
    out.clear();
    status.flutter_failed = matches!(state, Some(FlutterState::ReloadFailed));
    let Some(state) = state else {
        return;
    };
    out.push_str("flutter: ");
    match state {
        FlutterState::Building => out.push_str("building"),
        FlutterState::Runs(device) => push_cut(out, device, DEVICE_CELLS),
        FlutterState::ReloadFailed => out.push_str("reload failed"),
        FlutterState::Stopping => out.push_str("stopping"),
    }
    out.push_str(GAP);
}
