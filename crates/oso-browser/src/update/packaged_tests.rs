//! The updater's list of a bundle's programs against `packaging/macos`: a dist checks a newer
//! dist by that list (ADR 0212), so a program the packaging adds and the list lacks would make
//! every dist refuse the next one. The names are read from the scripts, and a bundle the scripts
//! assemble and sign ad hoc, its programs copies of `/usr/bin/true`, goes through the updater's
//! check and its CEF install. The scripts run with `/bin/bash`. Nothing is fetched.
//!
//! Must not depend on: the network, the person's keychain or their `oso.app`.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};

use oso_platform::process::{self, Executable, Sink, Source, Spawn};
use oso_platform::signature::Signer;

use super::{
    DEVICE_HELPER, DEVICE_HELPER_IDENTIFIER, FRAMEWORK_IDENTIFIER, IDENTIFIER, Layout, OPTIONAL,
    SESSION_HOST, SESSION_HOST_IDENTIFIER, VIEW_HELPER, VIEW_HELPER_IDENTIFIER, check, check_as,
    sign,
};
use crate::update::FRAMEWORK;
use crate::update::install::installed_version;
use crate::update::install::tests::{VERSION, framework, ready, staged};
use crate::update::note::new_of;
use crate::update::tests::Scratch;

const APP_BUNDLE: &str = include_str!("../../../../packaging/macos/app-bundle.sh");
const BROWSER_BUNDLE: &str = include_str!("../../../../packaging/macos/browser-bundle.sh");

/// The CEF the packaged bundle holds, older than [`VERSION`].
const BEFORE: &str = "158.0.6+g23f1736+chromium-158.0.8127.89";

const TRUE: &str = "/usr/bin/true";

/// Runs `packaging/macos/<script>` with `args`, which must succeed.
fn packaging(script: &str, args: &[&OsStr]) {
    let bash = Executable::absolute("/bin/bash").unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging/macos")
        .join(script);
    let args: Vec<OsString> = std::iter::once(script.into_os_string())
        .chain(args.iter().map(|a| (*a).to_owned()))
        .collect();
    let output = process::spawn(&Spawn {
        executable: &bash,
        args: &args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap()
    .wait_with_output()
    .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
}

/// An `oso.app` in `dir` as an install puts one together, signed ad hoc by the scripts.
fn packaged(dir: &Path) -> PathBuf {
    let app = assembled(dir);
    signed(&app);
    app
}

/// Signs `app` ad hoc with the scripts.
fn signed(app: &Path) {
    packaging(
        "browser-bundle.sh",
        &[
            "sign".as_ref(),
            app.as_os_str(),
            "-".as_ref(),
            "none".as_ref(),
        ],
    );
}

/// An `oso.app` in `dir` as the scripts assemble it, not signed yet.
fn assembled(dir: &Path) -> PathBuf {
    let app = dir.join("packaged/oso.app");
    let work = dir.join("packaging");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(app.parent().unwrap()).unwrap();
    let release = dir.join(format!("x/cef_binary_{BEFORE}_macosarm64_minimal/Release"));
    let cef = release.join(FRAMEWORK);
    framework(&cef);
    let (at, program) = (app.as_os_str(), OsStr::new(TRUE));
    let version = OsStr::new("1.2.3");
    // oso, then the view helper, the session's host and the device helper.
    packaging(
        "app-bundle.sh",
        &[
            "assemble".as_ref(),
            at,
            program,
            version,
            work.as_os_str(),
            program,
            program,
            program,
        ],
    );
    packaging(
        "browser-bundle.sh",
        &["assemble".as_ref(), at, program, version, cef.as_os_str()],
    );
    app
}

/// An empty directory to sign or check in.
fn work(scratch: &Scratch, name: &str) -> PathBuf {
    let work = scratch.0.join(name);
    fs::create_dir(&work).unwrap();
    work
}

/// The names of the programs the updater knows in `Contents/MacOS`.
fn known() -> BTreeSet<String> {
    let optional = OPTIONAL.map(|(program, _)| program);
    ["Contents/MacOS/oso", VIEW_HELPER]
        .into_iter()
        .chain(optional)
        .map(|program| program.strip_prefix("Contents/MacOS/").unwrap().to_owned())
        .collect()
}

/// The names `script` gives programs in `Contents/MacOS`, but one a variable or a pattern holds.
fn named(script: &str) -> BTreeSet<String> {
    script
        .split("Contents/MacOS/")
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect::<String>()
        })
        .filter(|name| !name.is_empty())
        .collect()
}

#[test]
fn every_program_the_packaging_names_is_one_the_updater_knows() {
    let why = "a program in Contents/MacOS that update/sign.rs does not know: every dist would \
               refuse a newer one with it. Release a dist whose updater knows it first";
    assert_eq!(named(APP_BUNDLE), known(), "app-bundle.sh: {why}");
    assert_eq!(named(BROWSER_BUNDLE), known(), "browser-bundle.sh: {why}");
}

#[test]
fn a_bundle_the_packaging_makes_passes_the_updater_s_check() {
    let scratch = Scratch::new("packaged");
    let app = packaged(&scratch.0);
    let made: BTreeSet<String> = fs::read_dir(app.join("Contents/MacOS"))
        .unwrap()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(made, known());
    check(&app, Signer::AdHoc, &work(&scratch, "check")).unwrap();
    // As a dist checks it: each piece as its own identifier.
    let asked = RefCell::new(Vec::new());
    let again = work(&scratch, "again");
    check_as(&app, Signer::AdHoc, &again, &|path, identifier| {
        let path = path.strip_prefix(&app).unwrap().to_path_buf();
        asked.borrow_mut().push((path, identifier.to_owned()));
        Ok(())
    })
    .unwrap();
    let framework = format!("Contents/Frameworks/{FRAMEWORK}");
    assert_eq!(
        asked.into_inner(),
        [
            (framework.as_str(), FRAMEWORK_IDENTIFIER),
            (VIEW_HELPER, VIEW_HELPER_IDENTIFIER),
            (SESSION_HOST, SESSION_HOST_IDENTIFIER),
            (DEVICE_HELPER, DEVICE_HELPER_IDENTIFIER),
            ("", IDENTIFIER),
        ]
        .map(|(path, identifier)| (PathBuf::from(path), identifier.to_owned()))
    );
    // Signed again by the updater, it passes the packaging's own check.
    sign(&app, Signer::AdHoc, &work(&scratch, "sign")).unwrap();
    packaging("browser-bundle.sh", &["check".as_ref(), app.as_os_str()]);
}

/// Whether a dist holds the device helper is `app-bundle.sh`'s to say (`dist_device_helper`): the
/// check takes the bundle `just dist` makes either way.
#[test]
fn a_dist_the_packaging_makes_passes_the_updater_s_check() {
    let scratch = Scratch::new("packaged-dist");
    let app = assembled(&scratch.0);
    fs::write(app.join("Contents/Resources/distribution"), "1\n").unwrap();
    packaging("app-bundle.sh", &["dist-parts".as_ref(), app.as_os_str()]);
    signed(&app);
    let has = APP_BUNDLE.contains("\ndist_device_helper=yes\n");
    assert_ne!(has, APP_BUNDLE.contains("\ndist_device_helper=no\n"));
    assert_eq!(app.join(DEVICE_HELPER).exists(), has);
    packaging("browser-bundle.sh", &["check".as_ref(), app.as_os_str()]);
    check(&app, Signer::AdHoc, &work(&scratch, "check")).unwrap();
}

#[test]
fn a_cef_build_is_installed_into_a_bundle_the_packaging_makes() {
    let scratch = Scratch::new("packaged-cef");
    let (_, browser, served) = ready(&scratch);
    let app = packaged(&scratch.0);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    let new = new_of(&app);
    assert_eq!(installed_version(&new).as_deref(), Some(VERSION));
    assert_eq!(Layout::of(&new).optional().unwrap().len(), OPTIONAL.len());
    packaging("browser-bundle.sh", &["check".as_ref(), new.as_os_str()]);
}
