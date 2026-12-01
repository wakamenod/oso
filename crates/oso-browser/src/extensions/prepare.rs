//! Getting the extensions ready for one start of CEF (ADR 0206, step B5), on the loading thread
//! before `CefInitialize`: for each extension `[browser] extensions` names, its newest kept
//! package is copied into this start's own directory, verified there as a CRX3 package with
//! the pinned ID and the store's proof, unpacked afresh, and given its developer key in
//! `manifest.json`, so that Chromium names it by the store's ID. A package that fails is said,
//! and the one kept before it is tried. What a start unpacked is never used by another: the
//! next start removes it.
//!
//! Must not depend on: `check` or `answer`; this only reads what is kept.

use std::fs;
use std::path::{Path, PathBuf};

use super::manifest::{Manifest, Page, base64};
use super::store::{Run, Runs, Store};
use super::{Extension, PUBLISHER, Version, crx, unpack, wanted};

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
/// directory under oso's state directory. It verifies and unpacks tens of megabytes, so only on
/// a worker thread.
#[must_use]
pub fn prepare(browser: &Path, names: &[String]) -> Prepared {
    prepare_with(browser, &wanted(names), &[PUBLISHER])
}

/// [`prepare`] of `extensions`, proved by one of `publishers`.
pub(super) fn prepare_with(
    browser: &Path,
    extensions: &[&Extension],
    publishers: &[[u8; 32]],
) -> Prepared {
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
    for extension in extensions {
        if store.withdrawn(extension) {
            prepared.said.push(format!(
                "{} is not loaded: the Chrome Web Store no longer has it",
                extension.title
            ));
            continue;
        }
        let versions = match store.versions(extension) {
            Ok(versions) => versions,
            Err(e) => {
                let why = format!("{}: its packages cannot be read: {e}", extension.title);
                prepared.said.push(why);
                continue;
            }
        };
        if versions.is_empty() {
            prepared.said.push(format!(
                "{} is not fetched yet: browser-update-check fetches it, and it loads from the browser's next start",
                extension.title
            ));
        }
        for version in versions.iter().take(MOST_TRIED) {
            let package = store.package(extension, version);
            match unpacked(&package, run.path(), extension, version, publishers) {
                Ok(loaded) => {
                    prepared.loaded.push(loaded);
                    break;
                }
                Err(why) => prepared.said.push(format!(
                    "{} {version} was not loaded: {why}",
                    extension.title
                )),
            }
        }
    }
    prepared.run = Some(run);
    prepared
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
        let manifest = Manifest::read(&dir)?;
        if manifest.version().as_ref() != Some(version) {
            return Err("its manifest gives another version".to_owned());
        }
        if manifest.has_key() {
            return Err("its manifest names a key of its own".to_owned());
        }
        let pages = manifest.pages();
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
