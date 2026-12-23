//! A command refused because its session's driver lacks what it needs (ADR 0341, section 3). What
//! a driver can do, and the words, are `sessions::driver::features`'.
//!
//! Must not depend on: a driver's own types.

use super::Native;
use crate::app::App;
use crate::sessions::driver::features::{Feature, refusal};
use crate::sessions::worker::SessionKey;

impl Native {
    /// Whether its driver has `feature`.
    pub(super) fn has(&self, feature: Feature) -> bool {
        refusal(self.driver.features(), feature).is_none()
    }
}

impl App {
    /// Whether session `key`'s driver lacks `feature`, which the echo area then says. A session that
    /// is not native runs Claude Code's own interface, and lacks nothing.
    pub(in crate::app::sessions::hosting) fn lacks(
        &mut self,
        key: SessionKey,
        feature: Feature,
    ) -> bool {
        let why = (self.hosting.natives.map.get(&key))
            .and_then(|native| refusal(native.driver.features(), feature));
        let lacks = why.is_some();
        if let Some(why) = why {
            self.editor.message(why);
        }
        lacks
    }
}
