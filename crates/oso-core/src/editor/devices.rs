//! What commands ask of the host for a device pane (ADR 0357, step 1), and what the host notes of
//! the devices for the commands and the headers: each one's buffer and label, those oso turned
//! on, and whether one is waited for.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host runs `simctl` and draws the picture.
//!
//! - A device's buffer is internal, read-only and of [`Mode::Device`]. Agents never read it: what
//!   a device shows is the person's.
//! - It is killed as a person's buffer is. The host asks about a device it turned on once its
//!   buffer is gone.

use super::Editor;
use crate::buffer::{Buffer, BufferId, Mode};

/// What a device's note begins with, and its header says beside the selected text, while a still is
/// its picture: one that moves no more would look as one that does (ADR 0314, as amended).
pub const DEVICE_STILL: &str = "still";

/// What a command asks of the host for a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceRequest {
    /// List the simulators in a prompt.
    Open,
    /// Show the one whose row that prompt gave, turning it on if it is off.
    Choose(String),
    /// Take a new still of the device `buffer` shows.
    Refresh(BufferId),
    /// Press the home button of the device `buffer` shows.
    Home(BufferId),
    /// Press the lock button of the device `buffer` shows.
    Lock(BufferId),
    /// Turn the device `buffer` shows on its side, or upright again.
    Rotate(BufferId),
    /// Take a still of the device `buffer` shows, and write it to the new file at `path`.
    SavePicture { buffer: BufferId, path: String },
    /// Ask whether to shut the device `buffer` shows down.
    ShutDown(BufferId),
    /// The `y` of the host's question: shut down the device it named.
    ConfirmShutDown,
    /// The `y` of the question at an exit: shut down every device oso turned on, as oso goes.
    ShutDownAtExit,
    /// `C-g`: wait for no boot any more, which goes on.
    StopWaiting,
}

/// What the editor knows of the devices.
#[derive(Debug, Default)]
pub(super) struct Devices {
    requests: Vec<DeviceRequest>,
    /// Each device's buffer, and its name and system as its header says them.
    labels: Vec<(BufferId, String)>,
    /// The names of those oso turned on and may shut down.
    turned_on: Vec<String>,
    waits: bool,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_device(&mut self, request: DeviceRequest) {
        self.devices.requests.push(request);
    }

    /// What commands asked of the host for devices, oldest first.
    pub fn take_device_requests(&mut self) -> Vec<DeviceRequest> {
        std::mem::take(&mut self.devices.requests)
    }

    /// Adds the buffer `name` of a device, whose header calls it `label`: internal, read-only and
    /// withheld from agents. Shown in no window yet.
    pub fn add_device(&mut self, name: impl Into<String>, label: impl Into<String>) -> BufferId {
        let id = self.add_internal_buffer(name, Mode::Device);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        let there: Vec<BufferId> = self.buffers.iter().map(|(id, _)| *id).collect();
        self.devices.labels.retain(|(of, _)| there.contains(of));
        self.devices.labels.push((id, label.into()));
        id
    }

    /// What the header of `buffer` calls its device.
    pub(super) fn device_label(&self, buffer: BufferId) -> Option<&str> {
        (self.devices.labels.iter())
            .find(|(id, _)| *id == buffer)
            .map(|(_, label)| label.as_str())
    }

    /// Notes the names of the devices oso turned on, which an exit asks about.
    pub fn set_devices_turned_on(&mut self, names: Vec<String>) {
        self.devices.turned_on = names;
    }

    /// The names of the devices oso turned on and may shut down.
    pub fn devices_turned_on(&self) -> &[String] {
        &self.devices.turned_on
    }

    /// Notes whether a device's boot is waited for, which `C-g` ends.
    pub fn set_device_waits(&mut self, waits: bool) {
        self.devices.waits = waits;
    }

    /// Whether a device's boot is waited for.
    pub fn device_waits(&self) -> bool {
        self.devices.waits
    }
}

/// Whether `buffer` shows a device.
pub(super) fn is_device(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.mode() == Mode::Device
}

/// [`DEVICE_STILL`] for a device `buffer` shows by a still, or nothing.
pub(super) fn still_of(buffer: &Buffer) -> &'static str {
    if is_device(buffer) && buffer.mode_note().starts_with(DEVICE_STILL) {
        DEVICE_STILL
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::{DEVICE_STILL, DeviceRequest};
    use crate::buffer::Mode;
    use crate::editor::{Editor, Status};

    #[test]
    fn requests_are_taken_once_in_order() {
        let mut editor = Editor::default();
        let buffer = editor.window().buffer();
        let asked = [DeviceRequest::Open, DeviceRequest::Refresh(buffer)];
        for request in asked.clone() {
            editor.request_device(request);
        }
        assert_eq!(editor.take_device_requests(), asked);
        assert!(editor.take_device_requests().is_empty());
    }

    #[test]
    fn a_devices_buffer_is_kept_from_agents_and_goes_as_a_persons_does() {
        let mut editor = Editor::default();
        let id = editor.add_device("*device: iPhone 17*", "iPhone 17 · iOS 26.5");
        let buffer = editor.buffer(id).unwrap();
        assert_eq!(buffer.mode(), Mode::Device);
        assert!(buffer.withheld_from_agents() && buffer.read_only().is_some());
        editor.kill_by_person(id, false).unwrap();
        assert!(editor.buffer(id).is_none());
    }

    #[test]
    fn its_header_says_the_device_and_its_state() {
        let mut editor = Editor::default();
        let id = editor.add_device("*device: iPhone 17*", "iPhone 17 · iOS 26.5");
        editor.set_mode_note(id, "still 14:26:05".to_owned());
        editor.show(id);
        let mut status = Status::default();
        editor.status_into(editor.window().id(), &mut status);
        assert_eq!(status.name_parts(), ("--", "device  iPhone 17 · iOS 26.5"));
        assert_eq!(status.state, "still 14:26:05");
        assert_eq!(status.still, DEVICE_STILL);
        for note in ["live", "booting", "off", "failed", "gone"] {
            editor.set_mode_note(id, note.to_owned());
            editor.status_into(editor.window().id(), &mut status);
            assert_eq!((status.still, status.state.as_str()), ("", note));
        }
    }

    #[test]
    fn a_buffer_of_no_device_is_never_a_still() {
        let mut editor = Editor::default();
        let id = editor.window().buffer();
        editor.set_mode_note(id, "still 14:26:05".to_owned());
        let mut status = Status::default();
        editor.status_into(editor.window().id(), &mut status);
        assert_eq!(status.still, "");
    }
}
