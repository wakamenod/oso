//! The commands and menus hidden until their feature is set up (ADR 0191), by the settings in force
//! and what oso found.
//!
//! Must not depend on: the keymaps; the dispatcher leaves out what is hidden by itself.

use std::sync::Arc;

use crate::app::App;

impl App {
    /// Hides the commands and menus of each feature not set up, in place of those hidden before
    /// (ADR 0191): jejeje's while no `je` is found, enghi's while no `[enghi] url` is in force,
    /// Flutter's until a package is visited (ADR 0343), and in a dev build the stand-ins an
    /// end-to-end flow names.
    pub(in crate::app) fn refresh_hidden(&mut self) {
        let mut names: Vec<&'static str> = Vec::new();
        if !self.jejeje.found() {
            names.extend(crate::commands::jejeje::HIDDEN);
        }
        if self.configuration.enghi().port().is_none() {
            names.extend(crate::commands::enghi::HIDDEN);
        }
        if !self.flutter_package_found() {
            names.extend(crate::commands::flutter::HIDDEN);
        }
        #[cfg(feature = "dev")]
        names.extend(self.configuration.dev_hidden.iter().copied());
        self.hide_commands(names.into());
    }

    /// Hides the commands and menus named in `names` until their feature is set up, in place of
    /// those hidden before (ADR 0191), and forgets the keys drawn hints name, which may have
    /// named theirs.
    fn hide_commands(&mut self, names: Arc<[&'static str]>) {
        if self.editor.hidden_commands()[..] == names[..] {
            return;
        }
        self.editor.set_hidden_commands(names);
        self.forget_named_keys();
        self.request_redraw();
    }

    /// Hides the commands a dev build's end-to-end flow names, comma-separated, in
    /// `OSO_DEV_HIDDEN_COMMANDS`, beside those of features not set up (ADR 0191).
    #[cfg(feature = "dev")]
    pub(super) fn dev_hide_commands(&mut self) {
        let Ok(asked) = std::env::var("OSO_DEV_HIDDEN_COMMANDS") else {
            return;
        };
        let asked: Vec<&str> = asked.split(',').collect();
        self.configuration.dev_hidden = (self.dispatcher.commands(&self.editor))
            .map(|command| command.name)
            .filter(|name| asked.contains(name))
            .collect();
        self.refresh_hidden();
    }
}
