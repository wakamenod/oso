//! Getting the extensions ready for one start of CEF (ADR 0206, step B5), on the loading thread
//! before `CefInitialize`: for each extension `[browser] extensions` names, its newest kept
//! package is copied into this start's own directory, verified there as a CRX3 package with
//! the pinned ID and the store's proof, unpacked afresh, and given its developer key in
//! `manifest.json`, so that Chromium names it by the store's ID; files are taken out of what it
//! may reach (B5b), and the declarative rulesets it does not enable are left out (B5c,
//! `rulesets`). A package that fails is said, and the one kept before it is tried. The person's
//! own extensions (ADR 0311) are verified from where the person keeps them, by their developer
//! proof alone, and unpacked the same way, with no older copy to try. What a start unpacked is
//! never used by another: the next start removes it.
//!
//! Must not depend on: `check` or `answer`; this only reads what is kept and what the person
//! packed.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::crx::{Publishers, Verified};
use super::manifest::{Manifest, Page, base64};
use super::own::{self, Own};
use super::store::{Run, Runs, Store};
use super::{
    EXTENSIONS, Extension, ONE_PASSWORD, PUBLISHER, Probe, Version, crx, rulesets, unpack, wanted,
};

/// How many kept packages of an extension are tried, newest first.
const MOST_TRIED: usize = 2;
/// What 1Password's service worker runs first, so that it finds the open pages to tell them it
/// was unlocked (ADR 0206, "1Password's tabs").
const ONE_PASSWORD_TABS: &str = include_str!("one_password_tabs.js");

/// What one start of CEF loads.
#[derive(Debug, Default)]
pub struct Prepared {
    /// The extensions ready, each unpacked in a directory of this start's own.
    pub loaded: Vec<Loaded>,
    /// What went wrong, each naming the extension, for `*Messages*`.
    pub said: Vec<String>,
    /// This start's directory, kept from removal while it lives.
    run: Option<Run>,
}

/// An extension ready to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// Its name for the person.
    pub title: String,
    /// Its ID.
    pub id: String,
    /// Its version.
    pub version: String,
    /// Where it was unpacked.
    pub dir: PathBuf,
    /// The pages oso can open of it.
    pub pages: Vec<Page>,
    /// Where its package came from.
    pub source: Source,
    /// The script of oso's that its service worker runs first, if it has one. Chromium keeps
    /// the worker it registered until the extension's version changes, so a profile takes up a
    /// changed script only once what it keeps is gone.
    pub first: Option<&'static str>,
}

/// Where a loaded extension's package came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// One oso pins: from the Chrome Web Store, or, in a dev build, oso's probe.
    Pinned,
    /// The person's own (ADR 0311), proved by their key alone.
    Own {
        /// Where the person keeps its package.
        package: PathBuf,
        /// The SHA-256 of the package as read, to tell two packs apart.
        sha256: [u8; 32],
        /// What it may reach after the narrowing: its permissions and hosts, those it may ask
        /// for later, and its scripts' pages.
        reach: Vec<String>,
    },
}

/// One extension to get ready.
#[derive(Debug, Clone, Copy)]
enum Job<'a> {
    /// A pinned one, proved by one of its publishers.
    Pinned(&'a Extension, &'a [[u8; 32]]),
    /// The person's own.
    Own(&'a Own),
}

impl Prepared {
    /// Whether this start holds a directory of its own, which it keeps from removal.
    #[cfg(test)]
    pub(super) fn holds_a_run(&self) -> bool {
        self.run.is_some()
    }
}

/// Gets the extensions `names` lists ready for this start of CEF, in `browser`, the `browser/`
/// directory under oso's state directory, then the person's `own` (ADR 0311), which the
/// caller has let in, and, in a dev build, `probe` too. It verifies and unpacks tens of
/// megabytes, so only on a worker thread.
#[must_use]
pub fn prepare(
    browser: &Path,
    names: &[String],
    own: &[Own],
    probe: Option<&'static Probe>,
) -> Prepared {
    let mut wanted: Vec<(&Extension, &[[u8; 32]])> = wanted(names)
        .into_iter()
        .map(|extension| (extension, &[PUBLISHER][..]))
        .collect();
    let mut said = Vec::new();
    if let Some(probe) = probe {
        match keep_probe(browser, probe) {
            Ok(()) => wanted.push((&probe.extension, std::slice::from_ref(&probe.publisher))),
            Err(why) => said.push(format!("{}: {why}", probe.extension.title)),
        }
    }
    let own = own_wanted(own, probe, &mut said);
    let mut prepared = prepare_all(browser, &wanted, &own);
    prepared.said.extend(said);
    prepared
}

/// The person's extensions of `own` to get ready: each ID once, and none that is the probe's or
/// a pinned one's, which [`Own::new`] already refuses. What is left out is said.
fn own_wanted<'a>(own: &'a [Own], probe: Option<&Probe>, said: &mut Vec<String>) -> Vec<&'a Own> {
    let mut wanted: Vec<&Own> = Vec::new();
    for one in own {
        let taken = (EXTENSIONS.iter().chain(probe.map(|probe| &probe.extension)))
            .any(|pinned| pinned.id == one.id() || pinned.name == one.name());
        if taken {
            said.push(format!(
                "{} was not loaded: its name or ID is an extension oso pins",
                one.name()
            ));
        } else if wanted.iter().any(|seen| seen.id() == one.id()) {
            said.push(format!(
                "{} was not loaded: another of your extensions has its ID",
                one.name()
            ));
        } else {
            wanted.push(one);
        }
    }
    wanted
}

/// Keeps `probe`'s package in the store, as fetched packages are, if it is not there.
fn keep_probe(browser: &Path, probe: &Probe) -> Result<(), String> {
    let version = Version::parse(probe.version).ok_or("its version is broken")?;
    let store = Store::open(browser).map_err(|e| e.to_string())?;
    if store
        .versions(&probe.extension)
        .map_err(|e| e.to_string())?
        .contains(&version)
    {
        return Ok(());
    }
    let work = store
        .work(std::time::SystemTime::now())
        .map_err(|e| e.to_string())?;
    let package = work.path().join("probe.crx");
    fs::write(&package, probe.package).map_err(|e| e.to_string())?;
    store
        .keep(&probe.extension, &version, &package)
        .map(drop)
        .map_err(|e| e.to_string())
}

/// [`prepare`] of `extensions`, each proved by one of its publishers.
#[cfg(test)]
pub(super) fn prepare_with(browser: &Path, extensions: &[(&Extension, &[[u8; 32]])]) -> Prepared {
    prepare_all(browser, extensions, &[])
}

/// [`prepare`] of `extensions`, each proved by one of its publishers, and of the person's `own`.
fn prepare_all(browser: &Path, extensions: &[(&Extension, &[[u8; 32]])], own: &[&Own]) -> Prepared {
    let mut prepared = Prepared::default();
    let jobs: Vec<Job<'_>> = (extensions.iter())
        .map(|&(extension, publishers)| Job::Pinned(extension, publishers))
        .chain(own.iter().map(|&own| Job::Own(own)))
        .collect();
    if jobs.is_empty() {
        // The copies earlier starts left still go.
        if let Ok(runs) = Runs::open(browser) {
            runs.sweep();
        }
        return prepared;
    }
    let opened = Store::open(browser).and_then(|store| Ok((store, Runs::open(browser)?.start()?)));
    let (store, run) = match opened {
        Ok(opened) => opened,
        Err(e) => {
            prepared
                .said
                .push(format!("the extensions' directory cannot be used: {e}"));
            return prepared;
        }
    };
    // Each on a thread of its own, so that the first page waits for the longest, not the sum.
    let (store, path) = (&store, run.path());
    let each: Vec<(Vec<String>, Option<Loaded>)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (jobs.iter())
            .map(|&job| {
                let one = move || match job {
                    Job::Pinned(extension, publishers) => one(store, path, extension, publishers),
                    Job::Own(own) => one_own(path, own),
                };
                let thread = std::thread::Builder::new()
                    .name("oso-browser-extension".into())
                    .spawn_scoped(scope, one);
                (thread, one)
            })
            .collect();
        (threads.into_iter())
            .map(|(thread, one)| match thread {
                Ok(thread) => thread
                    .join()
                    .unwrap_or_else(|_| (vec!["an extension's preparation panicked".into()], None)),
                // Without a thread, here.
                Err(_) => one(),
            })
            .collect()
    });
    for (said, loaded) in each {
        prepared.said.extend(said);
        prepared.loaded.extend(loaded);
    }
    prepared.run = Some(run);
    prepared
}

/// Gets `extension` ready in `run`, from its newest kept package or the one before: what to say,
/// and the extension if it is ready.
fn one(
    store: &Store,
    run: &Path,
    extension: &Extension,
    publishers: &[[u8; 32]],
) -> (Vec<String>, Option<Loaded>) {
    let mut said = Vec::new();
    if store.withdrawn(extension) {
        said.push(format!(
            "{} is not loaded: the Chrome Web Store no longer has it",
            extension.title
        ));
        return (said, None);
    }
    let versions = match store.versions(extension) {
        Ok(versions) => versions,
        Err(e) => {
            said.push(format!(
                "{}: its packages cannot be read: {e}",
                extension.title
            ));
            return (said, None);
        }
    };
    if versions.is_empty() {
        said.push(format!(
            "{} is not fetched yet: browser-update-check fetches it, and it loads from the browser's next start",
            extension.title
        ));
    }
    for version in versions.iter().take(MOST_TRIED) {
        let package = store.package(extension, version);
        match unpacked(&package, run, extension, version, publishers, &mut said) {
            Ok(loaded) => return (said, Some(loaded)),
            Err(why) => said.push(format!(
                "{} {version} was not loaded: {why}",
                extension.title
            )),
        }
    }
    (said, None)
}

/// Gets the person's `own` ready in `run`, from its package where they keep it: what to say,
/// and the extension if it is ready. No older copy is tried, as oso keeps none.
fn one_own(run: &Path, own: &Own) -> (Vec<String>, Option<Loaded>) {
    match own::open(own.package()).and_then(|reading| own_unpacked(reading, run, own)) {
        Ok(loaded) => (Vec::new(), Some(loaded)),
        Err(why) => (vec![format!("{} was not loaded: {why}", own.name())], None),
    }
}

/// Verifies the package `reading` gives as `own`'s, by its developer proof alone, and unpacks it
/// in `run`: its manifest gives a version, names no key but its developer key, and loses native
/// messaging.
fn own_unpacked(reading: impl Read, run: &Path, own: &Own) -> Result<Loaded, String> {
    let name = own.dir_name();
    let ids = (own.id(), Publishers::Own);
    unpack_verified(reading, run, &name, ids, |dir, verified, mut manifest| {
        let version = (manifest.version()).ok_or("its manifest gives no version Chromium reads")?;
        let key = base64(&verified.developer_key);
        if manifest.names_key(&key) == Some(false) {
            return Err("its manifest names a key that is not its developer key".to_owned());
        }
        let pages = manifest.pages();
        manifest.confine_hosts();
        manifest.leave_out_native_messaging();
        let reach = manifest.permissions().into_iter().collect();
        manifest.write_with_key(dir, &key)?;
        Ok(Loaded {
            title: own.name().to_owned(),
            id: own.id().to_owned(),
            version: version.to_string(),
            dir: dir.to_owned(),
            pages,
            source: Source::Own {
                package: own.package().to_owned(),
                sha256: verified.sha256,
                reach,
            },
            first: None,
        })
    })
}

/// Verifies `package` as `extension`'s while copying its archive into `run`, and unpacks that
/// there with its key added to its manifest, which must give `version`.
fn unpacked(
    package: &Path,
    run: &Path,
    extension: &Extension,
    version: &Version,
    publishers: &[[u8; 32]],
    said: &mut Vec<String>,
) -> Result<Loaded, String> {
    let reading =
        fs::File::open(package).map_err(|e| format!("the package could not be read: {e}"))?;
    let ids = (extension.id, Publishers::OneOf(publishers));
    unpack_verified(
        reading,
        run,
        extension.name,
        ids,
        |dir, verified, mut manifest| {
            if manifest.version().as_ref() != Some(version) {
                return Err("its manifest gives another version".to_owned());
            }
            if manifest.has_key() {
                return Err("its manifest names a key of its own".to_owned());
            }
            let pages = manifest.pages();
            manifest.confine_hosts();
            rulesets::leave_out_disabled(dir, &mut manifest);
            let mut first = (extension.name == ONE_PASSWORD).then_some(ONE_PASSWORD_TABS);
            if let Some(script) = first
                && let Err(why) = manifest.run_first(dir, script)
            {
                said.push(format!(
                    "a page opened before {} is unlocked may show it locked until reloaded: {why}",
                    extension.title
                ));
                first = None;
            }
            manifest.write_with_key(dir, &base64(&verified.developer_key))?;
            Ok(Loaded {
                title: extension.title.to_owned(),
                id: extension.id.to_owned(),
                version: version.to_string(),
                dir: dir.to_owned(),
                pages,
                source: Source::Pinned,
                first,
            })
        },
    )
}

/// Verifies the package `reading` gives as the one with `ids`' ID, proved as it asks, while
/// copying its archive into `run`, unpacks that into `run`'s `name`, and hands `finish` the
/// directory, what verified and its manifest. Nothing is left in `run` if any of it fails.
fn unpack_verified(
    reading: impl Read,
    run: &Path,
    name: &str,
    (id, publishers): (&str, Publishers<'_>),
    finish: impl FnOnce(&Path, &Verified, Manifest) -> Result<Loaded, String>,
) -> Result<Loaded, String> {
    let zip = run.join(format!("{name}.zip"));
    let dir = run.join(name);
    let result = (|| {
        let verified = crx::verify_reading(reading, id, publishers, Some(&zip))?;
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        unpack::extract(&zip, &dir, None)?;
        let manifest = Manifest::read(&dir)?;
        finish(&dir, &verified, manifest)
    })();
    let _ = fs::remove_file(&zip);
    if result.is_err() {
        let _ = crate::fetching::remove_tree(&dir);
    }
    result
}

#[cfg(test)]
#[path = "prepare_tests.rs"]
mod tests;
