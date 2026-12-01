//! After an install is staged (ADR 0206, step B7b): swapping `oso.app.new` in at `oso-restart`,
//! and back if the new instance does not start; marking the first `CefInitialize` after the
//! swap `trying` and, once it returns, `ok`; at start, rolling back a build whose first
//! `CefInitialize` never returned, and never installing it again; and the person's own rollback.
//! Every step reads and writes the disk, so each runs off the UI thread. See [`super::note`]
//! for the note these move along.
//!
//! Must not depend on: `list`, `fetch`, `unpack` or `sign`.

use std::path::{Path, PathBuf};

use oso_platform::file_meta;
use oso_platform::signature;

use super::note::{self, Note, State, new_of};
use super::store::Store;
use crate::fetching::remove_tree;

/// A swap made for a restart, to undo if the new instance does not take over.
#[derive(Debug)]
pub struct Swapped {
    browser: PathBuf,
    before: Note,
}

impl Swapped {
    /// The version `oso.app` now holds, or held before, for a rollback.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.before.version
    }

    /// Whether this swap installs a build, rather than rolling one back.
    #[must_use]
    pub fn installs(&self) -> bool {
        self.before.state == State::Staged
    }

    /// Swaps back, as the new instance did not take over, and puts the note back.
    ///
    /// # Errors
    ///
    /// What failed, in words for the person.
    pub fn undo(self) -> Result<(), String> {
        let _lock = note::lock(&self.browser).map_err(|e| e.to_string())?;
        let app = &self.before.app;
        file_meta::swap(app, &new_of(app)).map_err(|e| format!("cannot swap back: {e}"))?;
        note::write(&self.browser, &self.before).map_err(|e| e.to_string())
    }
}

/// At `oso-restart`, before the new instance starts: swaps in what the note in `browser` says
/// waits for the bundle `app`, a staged build or the build before for a rollback the person
/// asked for. `None` when nothing waits. Only once the swap is due and its copy is signed as
/// this app is, `end_cef` is called, to end this instance's CEF, so that no helper of it
/// starts from the swapped bundle; a restart that swaps nothing leaves CEF running.
///
/// # Errors
///
/// Why it was not swapped, in words for the person, `end_cef`'s refusal included; `oso.app`
/// is then as it was.
pub fn swap_in(
    browser: &Path,
    app: &Path,
    end_cef: impl FnOnce() -> Result<(), String>,
) -> Result<Option<Swapped>, String> {
    let _lock = note::lock(browser).map_err(|e| e.to_string())?;
    let Some(before) = note::read(browser).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let next = match before.state {
        State::Staged => State::Swapped,
        State::Back => State::Discard,
        _ => return Ok(None),
    };
    if !before.holds(app) {
        let _ = note::remove(browser);
        return Err(format!(
            "{} is not the copy the install made; nothing was swapped",
            new_of(app).display()
        ));
    }
    signature::check_signed_like_this_app(&new_of(app))
        .map_err(|e| format!("{}: {e}; nothing was swapped", new_of(app).display()))?;
    end_cef().map_err(|why| format!("{why}; nothing was swapped"))?;
    file_meta::swap(app, &new_of(app)).map_err(|e| format!("cannot swap: {e}"))?;
    let after = before.swapped(next);
    if let Err(e) = note::write(browser, &after) {
        let _ = file_meta::swap(app, &new_of(app));
        return Err(format!(
            "cannot write the install's note: {e}; swapped back"
        ));
    }
    Ok(Some(Swapped {
        browser: browser.to_path_buf(),
        before,
    }))
}

/// What [`startup`] found.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Startup {
    /// Why the browser stays off in this instance, if it does: a build was rolled back.
    pub browser_off: Option<String>,
    /// What to tell the person.
    pub said: Vec<String>,
}

/// At start, before anything of CEF's, for the bundle `app` this instance came from: rolls
/// back a build whose first `CefInitialize` never returned, removes a build rolled back from,
/// and says what waits. Both the loader's thread and the updater's may call it; the note's lock
/// orders them, and the second finds the work done but says the same. `own` is this process's
/// executable as [`super::own_identity`] read it at start, before any swap.
#[must_use]
pub fn startup(browser: &Path, app: &Path, own: Option<note::Identity>) -> Startup {
    let mut found = Startup::default();
    let Ok(_lock) = note::lock(browser) else {
        return found;
    };
    let Ok(Some(note)) = note::read(browser) else {
        return found;
    };
    if !note.holds(app) {
        // Another bundle's, or `just install` replaced one since.
        if note.app == app {
            let _ = note::remove(browser);
        }
        return found;
    }
    match note.state {
        State::Trying => {
            let why = format!(
                "CEF {} did not finish starting, and will not be installed again",
                note.version
            );
            found.browser_off = Some(roll_back_now(browser, &note, &why, &mut found.said));
        }
        // This process came from the build rolled back from: it keeps the browser off, and
        // the copy it runs from stays until the next start.
        State::Discard if own.is_some() && own == Some(note.at_new) => {
            found.browser_off = Some(format!(
                "CEF {} was rolled back from; oso-restart runs the build before",
                note.version
            ));
        }
        State::Discard => {
            if remove_tree(&new_of(app)).is_ok() {
                let _ = note::remove(browser);
            }
        }
        State::Staged => found.said.push(format!(
            "Browser: CEF {} is ready in {}; oso-restart installs it",
            note.version,
            new_of(app).display()
        )),
        State::Back => found.said.push(format!(
            "Browser: oso-restart rolls back from CEF {}",
            note.version
        )),
        State::Swapped => found.said.push(format!(
            "Browser: oso.app holds CEF {} now; the first page starts it, and browser-rollback goes back",
            note.version
        )),
        State::Kept => {}
    }
    found
}

/// Rolls back from the build `note` names, which failed: marks it bad, swaps `oso.app.new`
/// back in if it is signed as this app is, and gives why the browser stays off, `why` first.
fn roll_back_now(browser: &Path, note: &Note, why: &str, said: &mut Vec<String>) -> String {
    let store = Store::open(browser);
    if let Err(e) = store.as_ref().map(|s| s.mark_bad(&note.version)) {
        said.push(format!(
            "Browser: CEF {} could not be marked bad: {e}",
            note.version
        ));
    }
    let new = new_of(&note.app);
    let back = signature::check_signed_like_this_app(&new)
        .map_err(|e| e.to_string())
        .and_then(|()| file_meta::swap(&note.app, &new).map_err(|e| e.to_string()));
    let off = match back {
        Ok(()) => {
            let _ = note::write(browser, &note.swapped(State::Discard));
            format!("{why}; oso.app holds the build before again, which oso-restart runs")
        }
        Err(e) => {
            let _ = note::remove(browser);
            format!("{why}; the build before could not be put back ({e}): run `just install`")
        }
    };
    said.push(format!("Browser: {off}"));
    off
}

/// The first `CefInitialize` after a build was swapped in, marked `trying` until it is
/// settled: [`Trial::done`] marks it `ok`, [`Trial::failed`] rolls it back, and dropping it
/// unsettled, as when the instance ends before reaching `CefInitialize`, puts back `swapped`, so
/// that the next start tries again.
#[derive(Debug)]
pub struct Trial {
    browser: PathBuf,
    note: Note,
    settled: bool,
}

impl Trial {
    /// Marks the build in the bundle `app` `trying`, if it was swapped in and not yet tried:
    /// on the loader's thread, just before it loads the framework. `None` otherwise.
    #[must_use]
    pub fn begin(browser: &Path, app: &Path) -> Option<Self> {
        let _lock = note::lock(browser).ok()?;
        let note = note::read(browser).ok()??;
        if note.state != State::Swapped || !note.holds(app) {
            return None;
        }
        let trying = note.now(State::Trying);
        note::write(browser, &trying).ok()?;
        Some(Self {
            browser: browser.to_path_buf(),
            note: trying,
            settled: false,
        })
    }

    /// The version tried.
    #[must_use]
    pub fn version(&self) -> &str {
        &self.note.version
    }

    /// `CefInitialize` returned success: the build is kept, and no longer pending.
    pub fn done(mut self) {
        self.settled = true;
        let Ok(_lock) = note::lock(&self.browser) else {
            return;
        };
        let _ = note::write(&self.browser, &self.note.now(State::Kept));
        if let Ok(store) = Store::open(&self.browser) {
            let _ = store.installed(&self.note.version);
        }
    }

    /// Loading or `CefInitialize` failed, `why`: rolls the build back now and marks it bad.
    /// Gives what to tell the person; the browser stays off in this instance.
    #[must_use]
    pub fn failed(mut self, why: &str) -> Vec<String> {
        self.settled = true;
        let mut said = Vec::new();
        if let Ok(_lock) = note::lock(&self.browser) {
            let why = format!(
                "CEF {} failed to start ({why}), and will not be installed again",
                self.note.version
            );
            roll_back_now(&self.browser, &self.note, &why, &mut said);
        }
        said
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        if self.settled {
            return;
        }
        if let Ok(_lock) = note::lock(&self.browser) {
            let _ = note::write(&self.browser, &self.note.now(State::Swapped));
        }
    }
}

/// `browser-rollback`, once the person agreed: marks the build the bundle `app` holds bad, and
/// leaves the build before in `oso.app.new` to be swapped in at the next `oso-restart`. Gives
/// the version rolled back from.
///
/// # Errors
///
/// Why not, in words for the person.
pub fn roll_back(browser: &Path, app: &Path) -> Result<String, String> {
    let _lock = note::lock(browser).map_err(|e| e.to_string())?;
    let note = note::read(browser)
        .map_err(|e| e.to_string())?
        .filter(|n| matches!(n.state, State::Kept | State::Swapped) && n.holds(app))
        .ok_or("no build installed by oso can be rolled back here: oso.app.new is not its copy")?;
    signature::check_signed_like_this_app(&new_of(app))
        .map_err(|e| format!("{}: {e}", new_of(app).display()))?;
    Store::open(browser)
        .and_then(|s| s.mark_bad(&note.version))
        .map_err(|e| format!("cannot mark CEF {} bad: {e}", note.version))?;
    note::write(browser, &note.now(State::Back)).map_err(|e| e.to_string())?;
    Ok(note.version)
}

#[cfg(test)]
#[path = "trial_tests.rs"]
mod tests;
