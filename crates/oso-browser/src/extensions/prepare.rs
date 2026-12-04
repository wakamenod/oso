//! Getting the extensions ready for one start of CEF (ADR 0206, step B5), on the loading thread
//! before `CefInitialize`: for each extension `[browser] extensions` names, its newest kept
//! package is copied into this start's own directory, verified there as a CRX3 package with
//! the pinned ID and the store's proof, unpacked afresh, and given its developer key in
//! `manifest.json`, so that Chromium names it by the store's ID; files are taken out of what it
//! may reach (B5b), and the declarative rulesets it does not enable are left out (B5c,
//! `rulesets`). A package that fails is said, and the one kept before it is tried. What a start
//! unpacked is never used by another: the next start removes it.
//!
//! Must not depend on: `check` or `answer`; this only reads what is kept.

use std::fs;
use std::path::{Path, PathBuf};

use super::manifest::{Manifest, Page, base64};
use super::store::{Run, Runs, Store};
use super::{Extension, PUBLISHER, Probe, Version, crx, rulesets, unpack, wanted};

/// How many kept packages of an extension are tried, newest first.
const MOST_TRIED: usize = 2;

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
    pub title: &'static str,
    /// Its ID.
    pub id: &'static str,
    /// Its version.
    pub version: String,
    /// Where it was unpacked.
    pub dir: PathBuf,
    /// The pages oso can open of it.
    pub pages: Vec<Page>,
}

impl Prepared {
    /// Whether this start holds a directory of its own, which it keeps from removal.
    #[cfg(test)]
    pub(super) fn holds_a_run(&self) -> bool {
        self.run.is_some()
    }
}

/// Gets the extensions `names` lists ready for this start of CEF, in `browser`, the `browser/`
/// directory under oso's state directory, and, in a dev build, `probe` too. It verifies and
/// unpacks tens of megabytes, so only on a worker thread.
#[must_use]
pub fn prepare(browser: &Path, names: &[String], probe: Option<&'static Probe>) -> Prepared {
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
    let mut prepared = prepare_with(browser, &wanted);
    prepared.said.extend(said);
    prepared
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
pub(super) fn prepare_with(browser: &Path, extensions: &[(&Extension, &[[u8; 32]])]) -> Prepared {
    let mut prepared = Prepared::default();
    if extensions.is_empty() {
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
        let threads: Vec<_> = (extensions.iter())
            .map(|&(extension, publishers)| {
                let one = move || one(store, path, extension, publishers);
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
        match unpacked(&package, run, extension, version, publishers) {
            Ok(loaded) => return (said, Some(loaded)),
            Err(why) => said.push(format!(
                "{} {version} was not loaded: {why}",
                extension.title
            )),
        }
    }
    (said, None)
}

/// Verifies `package` as `extension`'s while copying its archive into `run`, and unpacks that
/// there with its key added to its manifest, which must give `version`.
fn unpacked(
    package: &Path,
    run: &Path,
    extension: &Extension,
    version: &Version,
    publishers: &[[u8; 32]],
) -> Result<Loaded, String> {
    let zip = run.join(format!("{}.zip", extension.name));
    let dir = run.join(extension.name);
    let result = (|| {
        let verified = crx::verify(package, extension.id, publishers, Some(&zip))?;
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        unpack::extract(&zip, &dir, None)?;
        let mut manifest = Manifest::read(&dir)?;
        if manifest.version().as_ref() != Some(version) {
            return Err("its manifest gives another version".to_owned());
        }
        if manifest.has_key() {
            return Err("its manifest names a key of its own".to_owned());
        }
        let pages = manifest.pages();
        manifest.confine_hosts();
        rulesets::leave_out_disabled(&dir, &mut manifest);
        manifest.write_with_key(&dir, &base64(&verified.developer_key))?;
        Ok(Loaded {
            title: extension.title,
            id: extension.id,
            version: version.to_string(),
            dir: dir.clone(),
            pages,
        })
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
