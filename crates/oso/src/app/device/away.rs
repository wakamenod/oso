//! A device that an agent asked for from a place that is not in front (ADR 0382, step 5): the window that
//! shows it there, and where a loan of such a device is said to be.
//!
//! Must not depend on: the devices' thread, or what a question or a loan is; it is told whose windows are
//! meant.
//!
//! - The place is put in the frame for a visit, in which only the window is chosen and the device's buffer
//!   made. The front, the person's selection and what they read stay as they are.
//! - The device goes beside the session, by the rule of `device-open`, and the session stays selected.

use oso_core::buffer::BufferId;

use super::App;
use super::which::Device;
use crate::app::other_window::{ACROSS, other_or_split};
use crate::channel::Connection;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::Own;
use crate::sessions::spaces::beside::{shows, stand_at_session};

impl App {
    /// Shows `device` in the windows of `own`, which are not in front, beside the session of `connection`:
    /// its buffer, `there` if it has one.
    ///
    /// # Errors
    ///
    /// That there is no room there, or that the place cannot be reached; then nothing was shown.
    pub(super) fn place_device_away(
        &mut self,
        (connection, own): (Connection, Own),
        device: &Device,
        there: Option<BufferId>,
    ) -> Result<BufferId, &'static str> {
        let lead = self.lead_in(connection, own);
        let session = (self.hosting.table().by_connection(connection)).and_then(|of| of.buffer);
        let placed = self.in_space_away(own, |app| {
            stand_at_session(&mut app.editor, session, lead);
            if let Some(there) = there.filter(|&buffer| shows(&app.editor, buffer)) {
                return Ok(there);
            }
            let window = other_or_split(&mut app.editor, Some(ACROSS))
                .map_err(|_| super::asking::NO_ROOM)?;
            let buffer = there.unwrap_or_else(|| app.add_device(device));
            app.editor.show_in(window, buffer);
            Ok(buffer)
        });
        placed?.0
    }

    /// Where the device `buffer` shows is, lent on an ask of `session`'s from elsewhere: `space NAME`, as
    /// long as that place is not in front and no window in front shows the device.
    pub(super) fn device_elsewhere(
        &self,
        buffer: BufferId,
        session: Option<&SessionId>,
    ) -> Option<String> {
        let session = session?;
        if self.device_seen(buffer).0 {
            return None;
        }
        let of = (self.hosting.table().iter()).find(|of| of.id == *session)?;
        let (_, own) = self.session_away(of)?;
        Some(self.windows_called(own))
    }
}
