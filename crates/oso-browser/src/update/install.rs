//! Staging a verified CEF build into a copy of `oso.app` (ADR 0206, "Installing", step B7b),
//! once the person said yes. What is signed must be shown to come from a tarball whose size and
//! SHA-256 the list gives, fetched afresh now (the author's rule, 2026-12-01, shared with
//! `packaging/macos/browser-bundle.sh`): the list is fetched again and read strictly; the kept
//! tarball is copied, the copy checked against its one line, and the framework taken out of
//! the copy only, with no link in it at all. `oso.app` is cloned to `oso.app.new`, the
//! framework put in, `Contents/Resources/cef-version` written, the copy signed again with the
//! identity that signed this process and checked; then the note says it is staged, and the
//! next `oso-restart` swaps it in. Any failure removes `oso.app.new` and leaves `oso.app` as
//! it was. A self-built build (ADR 0271, decision 5) is checked against the line of
//! `self-builds.txt` compiled into oso in place of the list, which is not fetched for it, and
//! the copy's `Contents/Resources/cef-source` says `self <sha256>`; a CDN build's says `cdn`.
//! It takes a minute or so, and waits for the keychain, so only on a worker thread.
//!
//! Must not depend on: `trial`.

use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use oso_platform::file_meta;
use oso_platform::signature::{self, Signer};

use super::aside::{self, Done};
use super::list::{self, LIST_LIMIT, Version};
use super::note::{self, Note, State, identity, new_of};
use super::self_list::{self, SelfLine};
use super::sign::{self, HELPERS};
use super::store::Store;
use super::{FRAMEWORK, LIST, LIST_SECONDS, hex, unpack};
use crate::fetching::remove_tree;
use crate::fetching::{Curl, Fetch};
use crate::loader::API_VERSION;

/// Where a bundle says which CEF it holds.
const CEF_VERSION: &str = "Contents/Resources/cef-version";

/// Where a bundle `just dist` made says where its CEF came from: `cdn`, or `self <sha256>` for
/// a build oso's maintainers made (ADR 0266).
const CEF_SOURCE: &str = "Contents/Resources/cef-source";

/// What `just dist`, alone, puts in the bundles it makes (ADR 0205, "`just dist` with the
/// browser").
const DISTRIBUTION: &str = "Contents/Resources/distribution";

/// Why a distribution installs no CEF build by itself, in words for the person.
pub const DISTRIBUTION_SAYS: &str =
    "this oso is a distribution, updated as a whole app: CEF is not installed by itself";

/// A step of staging, said to the person as it starts: a CEF build's six, or a dist's three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Fetching the list again and finding the build in it.
    List,
    /// Copying the tarball and checking the copy.
    Tarball,
    /// Taking the framework out of the copy.
    Unpack,
    /// Cloning `oso.app` and putting the framework in.
    Copy,
    /// Signing the copy again; the keychain may ask.
    Sign,
    /// Checking the copy's signatures.
    Check,
    /// A dist's first: checking the dist that waits again.
    Again,
    /// Moving the dist beside `oso.app`.
    Move,
    /// Checking the dist there.
    Beside,
}

impl Step {
    /// Which step of an install it is, counted from 1, and of how many: the restart, which swaps
    /// the copy in, is the last.
    #[must_use]
    pub fn place(self) -> (u8, u8) {
        match self {
            Self::List => (1, 7),
            Self::Tarball => (2, 7),
            Self::Unpack => (3, 7),
            Self::Copy => (4, 7),
            Self::Sign => (5, 7),
            Self::Check => (6, 7),
            Self::Again => (1, 4),
            Self::Move => (2, 4),
            Self::Beside => (3, 4),
        }
    }
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::List => "checking it against the list of builds",
            Self::Tarball => "checking the download",
            Self::Unpack => "unpacking it",
            Self::Copy => "copying oso.app",
            Self::Sign => "signing the copy (the keychain may ask)",
            Self::Check => "checking the copy",
            Self::Again => "checking it again",
            Self::Move => "moving it beside oso.app",
            Self::Beside => "checking it there",
        })
    }
}

/// A verified build waiting to be installed, as the list fetched when the person is asked
/// gives it, or, for a self-built build, the line compiled into oso: what the question shows,
/// and what staging must find there again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    /// Its version.
    pub version: String,
    /// Its SHA-256 in the list fetched for the question, or in the line compiled into oso, never
    /// one kept in the state directory.
    pub sha256: String,
}

/// The bundle this process came from, `…/<name>.app`, if its executable is
/// `<name>.app/Contents/MacOS/<file>`, its links resolved.
#[must_use]
pub fn own_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().and_then(fs::canonicalize).ok()?;
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let named = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && app.extension()? == "app";
    named.then(|| app.to_path_buf())
}

/// The CEF version the bundle `app` holds, as its `Contents/Resources/cef-version` says.
#[must_use]
pub fn installed_version(app: &Path) -> Option<String> {
    let mut text = String::new();
    fs::File::open(app.join(CEF_VERSION))
        .ok()?
        .take(256)
        .read_to_string(&mut text)
        .ok()?;
    let version = Version::parse(text.strip_suffix('\n')?)?;
    Some(version.as_str().to_owned())
}

/// The SHA-256 of the self-built CEF tarball the bundle `app` was made from, as its
/// `Contents/Resources/cef-source` says (`self <sha256>`, ADR 0266); `None` for a CDN build
/// and for a bundle that does not say. It is shown to the person and decides nothing.
pub(super) fn self_built(app: &Path) -> Option<String> {
    let mut text = String::new();
    fs::File::open(app.join(CEF_SOURCE))
        .ok()?
        .take(256)
        .read_to_string(&mut text)
        .ok()?;
    let sha = text.strip_suffix('\n')?.strip_prefix("self ")?;
    let hex = sha.len() == 64
        && sha
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    hex.then(|| sha.to_owned())
}

/// Whether the bundle `app` is a distribution, made by `just dist`: it holds
/// `Contents/Resources/distribution` as a file, not a link. Such a bundle is updated as a whole
/// app, since only the key that signed it could sign a new framework into it, and no Mac it
/// runs on holds that key; its CEF updater reads the list only (ADR 0205). A file that cannot
/// be read for another reason counts as one, as that only stops CEF from being installed by
/// itself.
#[must_use]
pub fn is_distribution(app: &Path) -> bool {
    match fs::symlink_metadata(app.join(DISTRIBUTION)) {
        Ok(meta) => meta.is_file(),
        Err(e) => e.kind() != io::ErrorKind::NotFound,
    }
}

/// The newest build in `browser/cef/` marked pending, not bad and newer than the one the
/// bundle `app` holds: the version to ask about, once [`confirm`] found it in the list. Never
/// one for a distribution, which installs no build by itself.
#[must_use]
pub fn waiting(browser: &Path, app: &Path) -> Option<String> {
    if is_distribution(app) {
        return None;
    }
    let store = Store::open(browser).ok()?;
    let bad = store.bad().ok()?;
    let have = installed_version(app).and_then(|v| Version::parse(&v));
    let version = store
        .pending()
        .ok()?
        .into_iter()
        .find(|v| !bad.iter().any(|b| b == v.as_str()))
        .filter(|v| have.as_ref().is_none_or(|have| v > have))?;
    Some(version.as_str().to_owned())
}

/// `version` as the list, fetched now with `/usr/bin/curl`, gives it, read as staging reads
/// it: what the question shows. For a build kept as one that a line compiled into oso gives,
/// that line, with no list fetched. It waits for the network for a minute at most, so only on
/// a worker thread.
///
/// # Errors
///
/// Why the list could not be fetched or names no such build; then nothing is asked.
pub fn confirm(browser: &Path, version: &str) -> Result<Waiting, String> {
    confirm_with(&Curl, &self_list::compiled(), browser, version)
}

/// [`confirm`], fetching with `fetcher`, with the self-built builds `lines`.
pub(super) fn confirm_with(
    fetcher: &dyn Fetch,
    lines: &[SelfLine],
    browser: &Path,
    version: &str,
) -> Result<Waiting, String> {
    let store = Store::open(browser).map_err(|e| format!("the browser's state: {e}"))?;
    // What was kept only chooses the anchor; staging checks the tarball against it.
    if let Some(line) = store
        .kept_sha256(version)
        .and_then(|sha| self_list::anchor(lines, version, &sha))
    {
        return Ok(Waiting {
            version: version.to_owned(),
            sha256: line.sha256.clone(),
        });
    }
    let work = store.work(SystemTime::now()).map_err(|e| e.to_string())?;
    let entry = listed(fetcher, work.path(), version)?;
    Ok(Waiting {
        version: version.to_owned(),
        sha256: entry.sha256,
    })
}

/// Fetches the list into `work` and gives `version`'s one line, read strictly.
fn listed(fetcher: &dyn Fetch, work: &Path, version: &str) -> Result<list::Entry, String> {
    let list_path = work.join("cef-builds.txt");
    fetcher
        .fetch(LIST, LIST_LIMIT, LIST_SECONDS, &list_path, &|_| {})
        .map_err(|e| {
            format!("the list of builds could not be fetched, so nothing is signed: {e}")
        })?;
    let mut text = String::new();
    fs::File::open(&list_path)
        .and_then(|f| f.take(LIST_LIMIT + 1).read_to_string(&mut text))
        .map_err(|e| format!("the list of builds could not be read: {e}"))?;
    if text.len() as u64 > LIST_LIMIT {
        return Err("the list of builds is too large".to_owned());
    }
    let api = u32::try_from(API_VERSION).unwrap_or(0);
    list::the_one(&text, version, api)
}

/// Stages the build `asked` about, kept in `browser/cef/`, into `oso.app.new` beside the bundle
/// `app`, signed as this process is, only if the list fetched again still gives the SHA-256 the
/// person was shown. `progress` hears each step as it starts.
///
/// # Errors
///
/// Which step failed and why, in words for the person; `oso.app` is untouched and
/// `oso.app.new` removed.
pub fn stage(
    browser: &Path,
    app: &Path,
    asked: &Waiting,
    progress: &mut dyn FnMut(Step),
) -> Result<(), String> {
    if is_distribution(app) {
        return Err(DISTRIBUTION_SAYS.to_owned());
    }
    let signer = signature::own_signer().map_err(|e| e.to_string())?;
    stage_with(
        &Curl,
        &self_list::compiled(),
        signer,
        browser,
        app,
        asked,
        progress,
    )
}

/// [`stage`], fetching with `fetcher`, with the self-built builds `lines`, and signing as
/// `signer`.
pub(super) fn stage_with(
    fetcher: &dyn Fetch,
    lines: &[SelfLine],
    signer: Signer,
    browser: &Path,
    app: &Path,
    asked: &Waiting,
    progress: &mut dyn FnMut(Step),
) -> Result<(), String> {
    if is_distribution(app) {
        return Err(DISTRIBUTION_SAYS.to_owned());
    }
    let version = asked.version.as_str();
    let store = Store::open(browser).map_err(|e| format!("the browser's state: {e}"))?;
    // Held while the kept tarball is read, so that no check prunes it meanwhile; let go
    // before signing, which may wait minutes for the keychain.
    let fetching = store
        .lock()
        .map_err(|e| e.to_string())?
        .ok_or("another oso is checking for an update; try again in a minute")?;
    let lock = note::lock(store.browser()).map_err(|e| e.to_string())?;
    if store
        .bad()
        .map_err(|e| e.to_string())?
        .iter()
        .any(|b| b == version)
    {
        return Err(format!("CEF {version} is marked bad"));
    }
    let new = new_of(app);
    clear_new(store.browser(), app, &new)?;
    drop(lock);
    let at_app = identity(app).ok_or("this oso is not an app bundle with a main executable")?;
    for name in HELPERS {
        if !app.join(format!("Contents/Frameworks/{name}.app")).is_dir() {
            return Err(format!(
                "this oso.app has no {name}.app: install it with OSO_BROWSER=1 just install first"
            ));
        }
    }
    let work = store.work(SystemTime::now()).map_err(|e| e.to_string())?;
    let line = self_list::anchor(lines, version, &asked.sha256);
    let framework = verified(fetcher, line, &store, work.path(), asked, progress)?;
    drop(fetching);
    progress(Step::Copy);
    let source = line.map_or_else(|| "cdn\n".to_owned(), |l| format!("self {}\n", l.sha256));
    let staged = put_together(&framework, app, &new, version, &source)
        .and_then(|()| {
            progress(Step::Sign);
            // A directory of their own: a run is killed once what it watches outgrows its
            // bound, and `work` holds the tarball and what came out of it.
            let signing = work.path().join("sign");
            fs::DirBuilder::new()
                .mode(0o700)
                .create(&signing)
                .map_err(|e| format!("cannot make a directory to sign in: {e}"))?;
            sign::clear_attributes(&new, &signing)?;
            sign::sign(&new, signer, &signing)?;
            Ok(signing)
        })
        .and_then(|signing| {
            progress(Step::Check);
            sign::check(&new, signer, &signing)
        })
        .and_then(|()| {
            let at_new = identity(&new).ok_or("the copy has no main executable")?;
            let note = Note {
                state: State::Staged,
                version: version.to_owned(),
                app: app.to_path_buf(),
                at_app,
                at_new,
                by: None,
            };
            let _lock = note::lock(store.browser()).map_err(|e| e.to_string())?;
            note::write(store.browser(), &note).map_err(|e| format!("the install's note: {e}"))
        });
    if staged.is_err() {
        let _ = remove_tree(&new);
    }
    staged
}

/// Removes `oso.app.new` if the note in `browser` names it as oso's own copy, a rollback
/// kept or a staged build replaced, or moves it into `browser/kept/` while a process runs from
/// it, a session's host of the build before (ADR 0320); refuses one oso did not make. The
/// caller holds the note's lock.
pub(super) fn clear_new(browser: &Path, app: &Path, new: &Path) -> Result<(), String> {
    clear_new_with(browser, app, new, &oso_platform::process::running_from)
}

/// [`clear_new`], asking `in_use` whether a process runs from the copy.
pub(super) fn clear_new_with(
    browser: &Path,
    app: &Path,
    new: &Path,
    in_use: aside::InUse<'_>,
) -> Result<(), String> {
    if fs::symlink_metadata(new).is_err() {
        return Ok(());
    }
    let ours = note::read(browser)
        .ok()
        .flatten()
        .is_some_and(|n| n.app == app && identity(new) == Some(n.at_new));
    if !ours {
        return Err(format!(
            "{} is there and is not a copy this oso made; move it away first",
            new.display()
        ));
    }
    let built = aside::built(new);
    match aside::remove_or_keep(browser, new, &built, in_use) {
        Ok(Done::Removed) => {}
        Ok(Done::Kept(at)) => log::info!(
            "the updater kept {built} aside in {}, as a process runs from it",
            at.display()
        ),
        Err(e) => {
            return Err(format!(
                "cannot remove the copy kept for a rollback, nor keep it aside while a process runs from it: {e}"
            ));
        }
    }
    note::remove(browser).map_err(|e| e.to_string())
}

/// Fetches the list afresh into `work`, finds in it the SHA-256 the person was `asked` about,
/// checks a copy of the kept tarball against its line, and takes the framework out of the
/// copy. For a self-built build, `line`, compiled into oso, stands for the list's line. Gives
/// where the framework is.
fn verified(
    fetcher: &dyn Fetch,
    line: Option<&SelfLine>,
    store: &Store,
    work: &Path,
    asked: &Waiting,
    progress: &mut dyn FnMut(Step),
) -> Result<PathBuf, String> {
    let version = asked.version.as_str();
    let (entry, of) = if let Some(line) = line {
        let api = u32::try_from(API_VERSION).unwrap_or(0);
        if !line.serves(api) {
            return Err(format!(
                "CEF {version} serves API versions {} to {}, not oso's {api}",
                line.api_min, line.api_last
            ));
        }
        (line.entry(), "the line compiled into oso")
    } else {
        progress(Step::List);
        (listed(fetcher, work, version)?, "the list")
    };
    if entry.sha256 != asked.sha256 {
        return Err(format!(
            "the list now gives CEF {version} another SHA-256 than the one you were asked about, so nothing is signed"
        ));
    }
    progress(Step::Tarball);
    let kept = store.cef().join(version).join(entry.file_name());
    let meta = fs::symlink_metadata(&kept)
        .map_err(|e| format!("no tarball kept for CEF {version}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("the tarball kept for CEF {version} is not a file"));
    }
    let copy = work.join("source.tar.bz2");
    fs::copy(&kept, &copy).map_err(|e| format!("cannot copy the tarball: {e}"))?;
    let size = fs::symlink_metadata(&copy)
        .map_err(|e| e.to_string())?
        .len();
    if size != entry.size {
        return Err(format!(
            "CEF {version}'s tarball has {size} bytes, not the {} of {of}, so it is not signed",
            entry.size
        ));
    }
    let digest = signature::file_sha256(&copy).map_err(|e| e.to_string())?;
    if hex(&digest) != entry.sha256 {
        return Err(format!(
            "CEF {version}'s tarball has another SHA-256 than {of}, so it is not signed"
        ));
    }
    progress(Step::Unpack);
    let into = work.join("x");
    fs::create_dir(&into).map_err(|e| e.to_string())?;
    let distribution = list::distribution(version);
    let framework = unpack::unpack(&copy, &distribution, &into)?;
    plain(&into, &distribution, &framework)?;
    Ok(framework)
}

/// What `browser-bundle.sh` asks of an extracted framework beyond the updater's walk: `into`
/// holds `distribution` alone, nothing in it is a link, and the framework has its library and
/// `Libraries/libcef_sandbox.dylib`.
fn plain(into: &Path, distribution: &str, framework: &Path) -> Result<(), String> {
    let tops: Vec<_> = fs::read_dir(into)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.file_name())
        .collect();
    if tops.len() != 1 || tops[0] != distribution {
        return Err(format!(
            "the tarball does not hold the framework under {distribution}/ alone"
        ));
    }
    let mut pending = vec![into.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let item = item.map_err(|e| e.to_string())?;
            let kind = item.file_type().map_err(|e| e.to_string())?;
            if kind.is_symlink() {
                return Err("the framework holds a link, which an install refuses".to_owned());
            }
            if kind.is_dir() {
                pending.push(item.path());
            }
        }
    }
    for needed in [
        "Chromium Embedded Framework",
        "Libraries/libcef_sandbox.dylib",
    ] {
        if !fs::symlink_metadata(framework.join(needed)).is_ok_and(|m| m.is_file()) {
            return Err(format!("the framework has no {needed}"));
        }
    }
    Ok(())
}

/// Clones `app` to `new`, puts `framework` in it in place of any there, and writes which
/// `version` it holds and where it came from, its `source`.
fn put_together(
    framework: &Path,
    app: &Path,
    new: &Path,
    version: &str,
    source: &str,
) -> Result<(), String> {
    file_meta::clone_tree(app, new).map_err(|e| format!("cannot clone {}: {e}", app.display()))?;
    let target = new.join("Contents/Frameworks").join(FRAMEWORK);
    if fs::symlink_metadata(&target).is_ok() {
        remove_tree(&target).map_err(|e| format!("cannot remove the framework there: {e}"))?;
    }
    if fs::rename(framework, &target).is_err() {
        copy_tree(framework, &target).map_err(|e| format!("cannot copy the framework: {e}"))?;
    }
    let resources = new.join("Contents/Resources");
    fs::create_dir_all(&resources).map_err(|e| e.to_string())?;
    fs::write(new.join(CEF_VERSION), format!("{version}\n")).map_err(|e| e.to_string())?;
    fs::write(new.join(CEF_SOURCE), source).map_err(|e| e.to_string())
}

/// Copies the tree of directories and files at `from`, checked to hold no link, to `to`, with
/// each file's mode.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for item in fs::read_dir(from)? {
        let item = item?;
        let target = to.join(item.file_name());
        let kind = item.file_type()?;
        if kind.is_dir() {
            copy_tree(&item.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(item.path(), &target)?;
        } else {
            return Err(io::Error::other("not a file or a directory"));
        }
    }
    let mode = fs::symlink_metadata(from)?.permissions().mode();
    fs::set_permissions(to, fs::Permissions::from_mode(mode))
}

#[cfg(test)]
#[path = "install_tests.rs"]
pub(super) mod tests;
