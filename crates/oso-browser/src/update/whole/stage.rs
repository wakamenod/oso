//! Staging a waiting dist (ADR 0212, step 3), once the person said yes: the dist in
//! `browser/dist/<N>/` is checked again as a check checks it, then moved, by a rename, to
//! `oso.app.new` beside the running bundle, checked once more there, and the install's note
//! says it is staged, as `dist-N`; the next `oso-restart` swaps it in (`trial::swap_in`). From
//! before the move until then the note says `discard`, so that the next start removes a copy
//! whose staging was cut short. It is
//! not signed again: a dist is the author's, notarized, and no Mac it runs on holds the key. A
//! bundle on another volume than the state directory, or in a folder the person cannot write,
//! stops it, saying why.
//!
//! Must not depend on: `trial`, the fetching or the keychain.

use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use super::super::aside;
use super::super::install::{self, Step};
use super::super::list::Version;
use super::super::note::{self, Note, State, identity, new_of};
use super::super::store::Store;
use super::kept::{read_bad, waiting_in};
use super::{DIR, Expected, Own, Signed, Verify, check_app_bundle, own};
use crate::fetching::remove_tree;

/// Stages the dist numbered `number`, waiting in `browser`, into `oso.app.new` beside the
/// bundle `app`, this process's. Gives what the note names it, `dist-N`. It reads and hashes the
/// app twice, hundreds of megabytes: never on the UI thread. `progress` hears each step as it
/// starts.
///
/// # Errors
///
/// Why not, in words for the person; `oso.app` is untouched, and `oso.app.new` holds no part of
/// the dist.
pub fn stage_app(
    browser: &Path,
    app: &Path,
    number: u32,
    progress: &mut dyn FnMut(Step),
) -> Result<String, String> {
    let own = own(app).map_err(|e| e.to_string())?;
    stage_with(&Signed, browser, app, &own, number, progress)
}

/// [`stage_app`], with `verify` checking signatures and `own` this install.
pub(super) fn stage_with(
    verify: &dyn Verify,
    browser: &Path,
    app: &Path,
    own: &Own,
    number: u32,
    progress: &mut dyn FnMut(Step),
) -> Result<String, String> {
    let named = format!("dist-{number}");
    let store = Store::open(browser).map_err(|e| format!("the state directory: {e}"))?;
    let _lock = store
        .lock()
        .map_err(|e| e.to_string())?
        .ok_or("another oso is checking or installing; try again in a minute")?;
    let dir = browser.join(DIR);
    if read_bad(&dir).contains(&number) {
        return Err(format!(
            "{named} was rolled back from, and is not installed again"
        ));
    }
    let waiting = waiting_in(&dir)
        .filter(|w| w.number == number && number > own.number)
        .ok_or_else(|| format!("{named} no longer waits; dist-update-check looks again"))?;
    let cef = Version::parse(&waiting.cef).ok_or("its CEF is not a CEF version")?;
    let expected = Expected {
        number,
        version: &waiting.version,
        cef: &cef,
    };
    let kept = dir.join(number.to_string()).join("oso.app");
    let work = store
        .work(SystemTime::now())
        .map_err(|e| format!("the state directory: {e}"))?;
    let checked = |app: &Path, name: &str| -> Result<(), String> {
        let place = work.path().join(name);
        fs::create_dir(&place).map_err(|e| format!("the state directory: {e}"))?;
        check_app_bundle(verify, app, own, &expected, &place, &|| {})
    };
    progress(Step::Again);
    checked(&kept, "before")?;
    progress(Step::Move);
    let lock = note::lock(browser).map_err(|e| e.to_string())?;
    let new = new_of(app);
    install::clear_new(browser, app, &new)?;
    let at_app = identity(app).ok_or("this oso is not an app bundle with a main executable")?;
    // A rename keeps the executable's identity, so the note can name the copy before it moves.
    let moving = Note {
        state: State::Discard,
        version: named.clone(),
        app: app.to_path_buf(),
        at_app,
        at_new: identity(&kept).ok_or("the dist has no main executable")?,
        by: None,
    };
    let write =
        |note: &Note| note::write(browser, note).map_err(|e| format!("the install's note: {e}"));
    write(&moving)?;
    if let Err(e) = fs::rename(&kept, &new) {
        let _ = note::remove(browser);
        return Err(moved(&e, app));
    }
    progress(Step::Beside);
    let staged = checked(&new, "after").and_then(|()| {
        if !moving.names_new(app) {
            return Err(format!("{} is not the dist moved there", new.display()));
        }
        write(&moving.now(State::Staged))
    });
    if let Err(why) = staged {
        // Only the dist moved there is removed, never another put in its place meanwhile. One
        // that could not be removed keeps its note, for the next start.
        if !moving.names_new(app)
            || aside::remove_or_keep(browser, &new, &named, &|_| Ok(false)).is_ok()
        {
            let _ = note::remove(browser);
        }
        return Err(why);
    }
    drop(lock);
    let _ = remove_tree(&dir.join(number.to_string()));
    Ok(named)
}

/// Why moving the dist beside `app` failed, in words for the person.
fn moved(e: &io::Error, app: &Path) -> String {
    let folder = app.parent().unwrap_or(app).display();
    match e.kind() {
        io::ErrorKind::CrossesDevices => format!(
            "{folder} is on another volume than oso's state directory, so the dist cannot be moved there; keep oso.app in ~/Applications"
        ),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => format!(
            "oso cannot write {folder}; keep oso.app in ~/Applications, which needs no admin rights"
        ),
        _ => format!("the dist could not be moved beside oso.app: {e}"),
    }
}

#[cfg(test)]
#[path = "stage_tests.rs"]
mod tests;
