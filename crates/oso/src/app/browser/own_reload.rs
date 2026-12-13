//! `browser-extensions-reload` (ADR 0311, step O3): the packages of the person's own extensions
//! that `config.toml` names now are verified on a thread of its own, as each start of CEF does,
//! and only if every one does, oso restarts through `oso-restart`, whose pages carry over: CEF
//! loads extensions only when it starts, once a process (B5a). One that does not verify is said,
//! and nothing restarts. No file is watched.
//!
//! Must not depend on: CEF's own types; this reads the packages, never a key, and unpacks
//! nothing.

use oso_browser::extensions::{Own, verify_own};

use super::entry_of;
use crate::app::browser::Told;
use crate::app::{App, UserEvent};

/// The configuration file, as the person knows it.
const FILE_NAME: &str = "config.toml";

impl App {
    /// Verifies the packages of the person's own extensions the latest look named, on a thread
    /// of its own, unless one is under way already.
    pub(in crate::app::browser) fn reload_own_extensions(&mut self) {
        if self.browser.own.verifying {
            return self
                .editor
                .echo("Your own extensions are being verified already");
        }
        let latest = self.browser.own.latest.clone();
        if latest.is_empty() {
            return self
                .editor
                .echo(format!("{FILE_NAME} names none of your own extensions"));
        }
        let home = oso_platform::privacy::home();
        let entries: Vec<(String, Result<Own, String>)> = (latest.iter())
            .map(|one| (one.name.clone(), entry_of(one, home.as_deref())))
            .collect();
        let waker = self.waker.clone();
        let started = std::thread::Builder::new()
            .name("oso-own-verify".into())
            .spawn(move || {
                let verified = (entries.into_iter())
                    .map(|(name, own)| (name, own.and_then(|own| verify_own(&own))))
                    .collect();
                waker.send(UserEvent::Browser(Told::OwnVerified(verified)));
            });
        match started {
            Ok(_) => {
                self.browser.own.verifying = true;
                self.editor.echo("Verifying your own extensions…");
            }
            Err(e) => {
                log::warn!("the own extensions' verifying thread did not start: {e}");
                self.editor
                    .error("Your own extensions could not be verified: oso's log says why");
            }
        }
        self.request_redraw();
    }

    /// The thread verified each package, by its extension's name: every one did, and oso
    /// restarts, asking first as `oso-restart` does; or each failure is said, and nothing
    /// restarts.
    pub(in crate::app::browser) fn own_extensions_verified(
        &mut self,
        verified: &[(String, Result<(), String>)],
    ) {
        self.browser.own.verifying = false;
        let failed = failures(verified);
        if failed.is_empty() {
            self.editor.echo("Your own extensions verify: restarting");
            // As its key would: it asks first, or says why it cannot, as it does then.
            let _ = self.dispatcher.run_as_key(&mut self.editor, "oso-restart");
        } else {
            for why in &failed {
                self.editor.message(format!("Browser: {why}"));
            }
            self.editor.error(not_restarted(&failed));
        }
        self.request_redraw();
    }
}

/// Each package of `verified` that did not verify, as `NAME does not verify: why`.
fn failures(verified: &[(String, Result<(), String>)]) -> Vec<String> {
    (verified.iter())
        .filter_map(|(name, done)| {
            let why = done.as_ref().err()?;
            Some(format!("{name} does not verify: {why}"))
        })
        .collect()
}

/// The echo when `failed` is not empty.
fn not_restarted(failed: &[String]) -> String {
    match failed {
        [one] => format!("Not restarted: {one}"),
        _ => format!(
            "Not restarted: {} of your own extensions do not verify, as *Messages* says",
            failed.len()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::{failures, not_restarted};

    #[test]
    fn only_the_packages_that_do_not_verify_are_said_and_one_is_named_in_the_echo() {
        let verified = [
            ("a".to_owned(), Ok(())),
            ("b".to_owned(), Err("no such file".to_owned())),
        ];
        let failed = failures(&verified);
        assert_eq!(failed, ["b does not verify: no such file"]);
        assert_eq!(
            not_restarted(&failed),
            "Not restarted: b does not verify: no such file"
        );
        let two = ["x".to_owned(), "y".to_owned()];
        assert_eq!(
            not_restarted(&two),
            "Not restarted: 2 of your own extensions do not verify, as *Messages* says"
        );
        assert!(failures(&verified[..1]).is_empty());
    }
}
