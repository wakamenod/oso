//! After an install is staged (ADR 0206, step B7b): swapping `oso.app.new` in at `oso-restart`,
//! and back if the new instance does not start; marking the first `CefInitialize` after the
//! swap `trying` and, once it returns, `ok`; at start, rolling back a build whose first
//! `CefInitialize` never returned, and never installing it again; and the person's own rollback.
//! Every step reads and writes the disk, so each runs off the UI thread. See [`super::note`]
//! for the note these move along. The same steps install a whole dist (ADR 0212, step 3),
//! named `dist-N` in the note: its copies are checked for this process's team and Apple's
//! notarization rather than as signed like this app, a dist rolled back from goes to
//! `dist/bad`, and the build before, opened by hand from `oso.app.new` while the dist it
//! replaced waits to be tried, rolls back too.
//!
//! Must not depend on: `list`, `fetch`, `unpack` or `sign`.

use std::path::{Path, PathBuf};

use oso_platform::file_meta;
use oso_platform::signature;

use super::aside::{self, Done, InUse};
use super::note::{self, Note, State, new_of};
use super::store::Store;
use super::whole;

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
        let _ = before.let_go(browser, app);
        return Err(format!(
            "{} is not the copy the install made; nothing was swapped",
            new_of(app).display()
        ));
    }
    check_copy(&before, &new_of(app))
        .map_err(|e| format!("{}: {e}; nothing was swapped", new_of(app).display()))?;
    end_cef()?;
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
/// or keeps it aside while a process runs from it (ADR 0320), removes the bundles kept aside
/// that none runs from any more, and says what waits. Both the loader's thread and the
/// updater's may call it; the note's lock orders them, and the second finds the work done but
/// says the same. `own` is this process's executable as [`super::own_identity`] read it at
/// start, before any swap.
#[must_use]
pub fn startup(browser: &Path, app: &Path, own: Option<note::Identity>) -> Startup {
    startup_with(browser, app, own, &oso_platform::process::running_from)
}

/// [`startup`], asking `in_use` whether a process runs from a bundle.
fn startup_with(
    browser: &Path,
    app: &Path,
    own: Option<note::Identity>,
    in_use: InUse<'_>,
) -> Startup {
    let mut found = Startup::default();
    let Ok(_lock) = note::lock(browser) else {
        return found;
    };
    look(browser, app, own, in_use, &mut found);
    let swept = aside::sweep(browser, in_use);
    for name in &swept.removed {
        found.said.push(format!(
            "oso: removed {}, kept aside in {} while a process ran from it",
            aside::label(name),
            browser.join("kept").join(name).display()
        ));
    }
    for name in &swept.kept {
        found.said.push(format!(
            "oso: {} stays in {} while a process runs from it, a session's host of that build",
            aside::label(name),
            browser.join("kept").join(name).display()
        ));
    }
    found
}

/// [`startup_with`]'s work on the note, with its lock held.
fn look(
    browser: &Path,
    app: &Path,
    own: Option<note::Identity>,
    in_use: InUse<'_>,
    found: &mut Startup,
) {
    let Ok(Some(note)) = note::read(browser) else {
        return;
    };
    if !note.holds(app) {
        // Another bundle's, or one was replaced since, as by `just install`.
        if note.app == app {
            let _ = note.let_go(browser, app);
        }
        return;
    }
    let named = named(&note.version);
    match note.state {
        // This process marked it, at its start or before loading CEF: a second look.
        State::Trying if note.trying_here() => {}
        State::Trying => {
            let why = format!("{named} did not finish starting, and will not be installed again");
            found.browser_off = Some(roll_back_now(browser, &note, &why, &mut found.said));
        }
        // The build before a dist, opened by hand from `oso.app.new` while the dist waits to
        // be tried: the dist did not start, as the person says by opening this one.
        State::Swapped if dist(&note.version).is_some() && own == Some(note.at_new) => {
            let why = format!(
                "{named} was not kept, as the oso before it was opened, and will not be installed again"
            );
            found.browser_off = Some(roll_back_now(browser, &note, &why, &mut found.said));
        }
        // A dist is on trial from its own start (ADR 0212): marked `trying` by this process, it
        // is rolled back by the next start if this one ends before its browser has started.
        State::Swapped if dist(&note.version).is_some() && own == Some(note.at_app) => {
            if note::write(browser, &note.tried_here()).is_ok() {
                found.said.push(format!(
                    "oso: this is {named}, on trial until its browser has started; browser-rollback goes back"
                ));
            }
        }
        // This process came from the build rolled back from: it keeps the browser off, and
        // the copy it runs from stays until the next start.
        State::Discard if own.is_some() && own == Some(note.at_new) => {
            found.browser_off = Some(format!(
                "{named} was rolled back from; oso-restart runs the build before"
            ));
        }
        // Kept aside while a session's host of it runs, as one could not be proven again
        // once its file is gone; the note stays when neither works, to try at the next start.
        // Gone already, as removed by hand, or another is there now, which oso did not make
        // and never removes: nothing is left to do.
        State::Discard if !note.names_new(app) => {
            let _ = note::remove(browser);
        }
        State::Discard => {
            let new = new_of(app);
            let built = aside::built(&new);
            match aside::remove_or_keep(browser, &new, &built, in_use) {
                Ok(Done::Removed | Done::Kept(_)) => {
                    let _ = note::remove(browser);
                }
                Err(e) => found.said.push(format!(
                    "{}: {} could be neither removed nor kept aside: {e}",
                    prefix(&note.version),
                    new.display()
                )),
            }
        }
        State::Staged => found.said.push(format!(
            "{}: {named} is ready in {}; oso-restart installs it",
            prefix(&note.version),
            new_of(app).display()
        )),
        State::Back => found.said.push(format!(
            "{}: oso-restart rolls back from {named}",
            prefix(&note.version)
        )),
        State::Swapped => found.said.push(format!(
            "Browser: oso.app holds {named} now; the first page starts it, and browser-rollback goes back"
        )),
        State::Kept => {}
    }
}

/// Rolls back from the build `note` names, which failed: marks it bad, swaps `oso.app.new`
/// back in if it is signed as this app is, and gives why the browser stays off, `why` first.
fn roll_back_now(browser: &Path, note: &Note, why: &str, said: &mut Vec<String>) -> String {
    let prefix = prefix(&note.version);
    if let Err(e) = mark_bad(browser, &note.version) {
        said.push(format!(
            "{prefix}: {} could not be marked bad: {e}",
            named(&note.version)
        ));
    }
    let new = new_of(&note.app);
    let back = check_copy(note, &new)
        .and_then(|()| file_meta::swap(&note.app, &new).map_err(|e| e.to_string()));
    let off = match back {
        Ok(()) => {
            let _ = note::write(browser, &note.swapped(State::Discard));
            format!("{why}; oso.app holds the build before again, which oso-restart runs")
        }
        Err(e) => {
            let _ = note::remove(browser);
            let again = if dist(&note.version).is_some() {
                "unzip the dist before into ~/Applications"
            } else {
                "run `just install`"
            };
            format!("{why}; the build before could not be put back ({e}): {again}")
        }
    };
    said.push(format!("{prefix}: {off}"));
    off
}

/// A dist's number, if `version` names one as the note does, `dist-N`.
fn dist(version: &str) -> Option<u32> {
    version
        .strip_prefix("dist-")
        .and_then(|n| n.parse().ok())
        .filter(|n| *n > 0)
}

/// What the note's `version` is, for the person: `CEF <version>`, or `oso dist-N`.
fn named(version: &str) -> String {
    if dist(version).is_some() {
        format!("oso {version}")
    } else {
        format!("CEF {version}")
    }
}

/// How a line about the note's `version` starts in `*Messages*`.
fn prefix(version: &str) -> &'static str {
    if dist(version).is_some() {
        "oso"
    } else {
        "Browser"
    }
}

/// Checks the copy at `path` of what `note` installs: a dist's for this process's team and
/// Apple's notarization, a CEF build's as signed like this app.
fn check_copy(note: &Note, path: &Path) -> Result<(), String> {
    if dist(&note.version).is_some() {
        whole::check_copy(path)
    } else {
        signature::check_signed_like_this_app(path).map_err(|e| e.to_string())
    }
}

/// Marks what `note` names never to be installed again: a dist in `dist/bad`, a CEF build in
/// `cef/bad`.
fn mark_bad(browser: &Path, version: &str) -> Result<(), String> {
    match dist(version) {
        Some(number) => whole::mark_bad(browser, number),
        None => Store::open(browser)
            .and_then(|s| s.mark_bad(version))
            .map_err(|e| e.to_string()),
    }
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
        if !note.holds(app) {
            return None;
        }
        let trying = match note.state {
            State::Swapped => {
                let trying = note.tried_here();
                note::write(browser, &trying).ok()?;
                trying
            }
            // A dist this process marked at its start (ADR 0212).
            State::Trying if note.trying_here() => note,
            _ => return None,
        };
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
        if dist(&self.note.version).is_none()
            && let Ok(store) = Store::open(&self.browser)
        {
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
                "{} failed to start ({why}), and will not be installed again",
                named(&self.note.version)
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
            put_back_unsettled(&self.browser);
        }
    }
}

/// Puts back `swapped` if the note in `browser` is `trying` by this process, which ends with
/// the trial unsettled; a note another process wrote, or this one settled, stays.
fn put_back_unsettled(browser: &Path) {
    if let Ok(Some(note)) = note::read(browser)
        && note.trying_here()
    {
        let _ = note::write(browser, &note.now(State::Swapped));
    }
}

/// At oso's exit: a trial this process holds and never settled, as when it ends before its
/// browser started, goes back to `swapped`, to be tried again at the next start rather than
/// taken for one that ended by failing. It tries the note's lock briefly, so as not to hold up
/// the exit; an exit it misses rolls the build back at the next start.
pub fn release_trial(browser: &Path) {
    if let Ok(Some(_lock)) = note::try_lock(browser) {
        put_back_unsettled(browser);
    }
}

/// What oso installed last into the bundle `app`, as the note in `browser` names it (a CEF
/// version, or `dist-N`), while it can be rolled back: for `browser-rollback`'s question to name.
#[must_use]
pub fn installed_by_oso(browser: &Path, app: &Path) -> Option<String> {
    let _lock = note::lock(browser).ok()?;
    note::read(browser)
        .ok()
        .flatten()
        .filter(|n| matches!(n.state, State::Kept | State::Swapped) && n.holds(app))
        .map(|n| n.version)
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
    check_copy(&note, &new_of(app)).map_err(|e| format!("{}: {e}", new_of(app).display()))?;
    mark_bad(browser, &note.version)
        .map_err(|e| format!("cannot mark {} bad: {e}", named(&note.version)))?;
    note::write(browser, &note.now(State::Back)).map_err(|e| e.to_string())?;
    Ok(note.version)
}

#[cfg(test)]
#[path = "trial_tests.rs"]
mod tests;
