//! `[[browser.own_extensions]]` on a look (ADR 0311): it names the person's own extensions,
//! none from a file other users in a group can change; a look after CEF started applies from
//! the next start.
//!
//! Must not depend on: winit or the GPU; this only carries out what a look found.

use super::super::App;
use crate::config::{Look, OwnExtension};

impl App {
    /// `[[browser.own_extensions]]` as `own` names them on this `look`, in a build with the
    /// browser: what to say.
    pub(super) fn apply_own_extensions(
        &mut self,
        own: Option<&[OwnExtension]>,
        look: Look,
    ) -> Vec<String> {
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        {
            let own = own.unwrap_or_default();
            if look.group_writes && !own.is_empty() {
                let said = format!(
                    "{}: [[browser.own_extensions]] not applied: other users in a group can \
                     change it",
                    self.configuration.name
                );
                self.own_extensions_withheld(own, look.launch);
                return vec![said];
            }
            self.own_extensions_configured(own, look.launch)
        }
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = (own, look);
            Vec::new()
        }
    }
}
