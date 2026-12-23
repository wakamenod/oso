//! What commands ask of the host for Flutter (ADR 0343): choosing the device an app runs on, and
//! forgetting what is kept for a package.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host finds the SDK, asks Flutter's tool and keeps the file off the UI thread.

use super::Editor;
use crate::buffer::BufferId;

/// What a command asks of the host for Flutter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlutterRequest {
    /// List the devices and the emulators in a prompt, for the package that `buffer` is in.
    SelectDevice { buffer: BufferId },
    /// Take the device or the emulator whose row that prompt gave as `answer`.
    UseDevice { answer: String },
    /// Forget the device and the arguments kept for the package that `buffer` is in.
    Forget { buffer: BufferId },
    /// Forget those kept for every package.
    ForgetAll,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_flutter(&mut self, request: FlutterRequest) {
        self.tools.flutter.push(request);
    }

    /// What commands asked of the host for Flutter, oldest first.
    pub fn take_flutter_requests(&mut self) -> Vec<FlutterRequest> {
        std::mem::take(&mut self.tools.flutter)
    }
}

#[cfg(test)]
mod tests {
    use super::FlutterRequest;
    use crate::editor::Editor;

    #[test]
    fn requests_are_taken_once_in_order() {
        let mut editor = Editor::default();
        let buffer = editor.window().buffer();
        let asked = [
            FlutterRequest::SelectDevice { buffer },
            FlutterRequest::ForgetAll,
        ];
        for request in asked.clone() {
            editor.request_flutter(request);
        }
        assert_eq!(editor.take_flutter_requests(), asked);
        assert!(editor.take_flutter_requests().is_empty());
    }
}
