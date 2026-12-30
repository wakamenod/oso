//! The tests of staging, swapping, trying and rolling back, on a stand-in `oso.app` in a new
//! scratch directory: its Mach-Os are copies of `/usr/bin/true`, everything is signed ad hoc
//! with `/usr/bin/codesign`, the list comes from a stand-in for curl, and the tarball is made
//! here with `/usr/bin/tar`. Nothing is fetched, and no keychain is used.
//!
//! Must not depend on: the network, the person's keychain or their `oso.app`.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use oso_platform::signature::Signer;

use super::{
    DISTRIBUTION_SAYS, Step, Waiting, confirm_with, installed_version, self_built, stage_with,
    waiting,
};
use crate::update::note::{self, State, new_of};
use crate::update::self_list;
use crate::update::sign;
use crate::update::tests::{Scratch, Served, address, line, self_line, tar};
use crate::update::{FRAMEWORK, LIST, trial};

pub(in crate::update) const VERSION: &str = "158.0.9+gabcdef0+chromium-158.0.8127.99";
const BEFORE: &str = "158.0.6+g23f1736+chromium-158.0.8127.89";

/// A Mach-O to copy: any signed system binary will do, as each copy is signed again.
const TRUE: &str = "/usr/bin/true";

fn plist(name: &str, id: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>{name}</string><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>\n"
    )
}

/// A flat framework like CEF's at `at`.
pub(in crate::update) fn framework(at: &Path) {
    fs::create_dir_all(at.join("Libraries")).unwrap();
    fs::create_dir_all(at.join("Resources")).unwrap();
    fs::copy(TRUE, at.join("Chromium Embedded Framework")).unwrap();
    fs::copy(TRUE, at.join("Libraries/libcef_sandbox.dylib")).unwrap();
    fs::write(
        at.join("Resources/Info.plist"),
        plist("Chromium Embedded Framework", "org.cef.framework"),
    )
    .unwrap();
}

/// A stand-in `oso.app` in `dir`, with both helpers, the view helper and a framework of
/// [`BEFORE`], signed ad hoc as `just install` signs it: a copy of [`signed`]'s.
pub(in crate::update) fn app(dir: &Path) -> PathBuf {
    let app = dir.join("apps/oso.app");
    for (path, mode, bytes) in signed() {
        let to = app.join(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(&to, bytes).unwrap();
        fs::set_permissions(&to, fs::Permissions::from_mode(*mode)).unwrap();
    }
    app
}

/// The files of a stand-in `oso.app`, made and signed once in a process, as signing takes
/// several codesigns: each one's path in the bundle, mode and bytes. A signature holds no path
/// of the bundle's, so each copy checks out as the one signed did.
// `cfg(test)` again, as this file is a test module only through `install.rs`: the architecture
// test sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
fn signed() -> &'static [(PathBuf, u32, Vec<u8>)] {
    #[expect(
        clippy::disallowed_types,
        reason = "one signed stand-in for the whole test binary, read only once made: signing one per test took most of their time (ADR 0038)"
    )]
    static SIGNED: std::sync::OnceLock<Vec<(PathBuf, u32, Vec<u8>)>> = std::sync::OnceLock::new();
    SIGNED.get_or_init(|| {
        let scratch = Scratch::new("signed");
        let app = make_app(&scratch.0);
        let mut files = Vec::new();
        read_tree(&app, Path::new(""), &mut files);
        files
    })
}

/// Reads the files under `dir`, a tree of directories and files only, into `files`, each with
/// its path under `at`.
fn read_tree(dir: &Path, at: &Path, files: &mut Vec<(PathBuf, u32, Vec<u8>)>) {
    for item in fs::read_dir(dir).unwrap() {
        let item = item.unwrap();
        let kind = item.file_type().unwrap();
        let path = at.join(item.file_name());
        if kind.is_dir() {
            read_tree(&item.path(), &path, files);
        } else {
            assert!(kind.is_file(), "{}", item.path().display());
            let mode = item.metadata().unwrap().permissions().mode();
            files.push((path, mode, fs::read(item.path()).unwrap()));
        }
    }
}

/// A stand-in `oso.app` in `dir`, made and signed as [`app`] says.
fn make_app(dir: &Path) -> PathBuf {
    let app = dir.join("apps/oso.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::copy(TRUE, app.join("Contents/MacOS/oso")).unwrap();
    // Every oso.app holds the view helper beside oso (ADR 0231).
    fs::copy(TRUE, app.join(sign::VIEW_HELPER)).unwrap();
    fs::write(
        app.join("Contents/Info.plist"),
        plist("oso", "io.github.wakamenod.oso"),
    )
    .unwrap();
    let frameworks = app.join("Contents/Frameworks");
    for name in sign::HELPERS {
        let helper = frameworks.join(format!("{name}.app/Contents"));
        fs::create_dir_all(helper.join("MacOS")).unwrap();
        fs::copy(TRUE, helper.join("MacOS").join(name)).unwrap();
        fs::write(
            helper.join("Info.plist"),
            plist(name, "io.github.wakamenod.oso.helper"),
        )
        .unwrap();
    }
    framework(&frameworks.join(FRAMEWORK));
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(
        app.join("Contents/Resources/cef-version"),
        format!("{BEFORE}\n"),
    )
    .unwrap();
    let work = dir.join("sign-work");
    fs::create_dir_all(&work).unwrap();
    sign::sign(&app, Signer::AdHoc, &work).unwrap();
    app
}

/// [`VERSION`]'s tarball, flat as CEF's is, with `extra` called on its framework.
fn tarball(dir: &Path, extra: impl Fn(&Path)) -> Vec<u8> {
    let made = dir.join("made");
    let top = format!("cef_binary_{VERSION}_macosarm64_minimal");
    let at = made.join(&top).join("Release").join(FRAMEWORK);
    framework(&at);
    extra(&at);
    let out = dir.join("build.tar.bz2");
    let args: Vec<OsString> = vec![
        "-c".into(),
        "-j".into(),
        "-f".into(),
        out.clone().into(),
        "-C".into(),
        made.into(),
        top.into(),
    ];
    tar(&args);
    fs::read(out).unwrap()
}

/// The state directory's `browser/` with [`VERSION`]'s `bytes` kept pending, as the daily check
/// keeps it.
pub(in crate::update) fn kept(dir: &Path, bytes: &[u8]) -> PathBuf {
    let browser = dir.join("state/browser");
    let version_dir = browser.join("cef").join(VERSION);
    {
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&version_dir)
            .unwrap();
    }
    let name = format!("cef_binary_{VERSION}_macosarm64_minimal.tar.bz2");
    fs::write(version_dir.join(&name), bytes).unwrap();
    let digest = oso_platform::signature::file_sha256(&version_dir.join(&name)).unwrap();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    fs::write(
        version_dir.join("source.sha256"),
        format!("{hex}  {name}\n"),
    )
    .unwrap();
    fs::write(version_dir.join("pending"), "").unwrap();
    browser
}

/// The list serving `text`.
fn listing(text: String) -> Served {
    Served(vec![(LIST.to_owned(), text.into_bytes())])
}

/// Stages [`VERSION`] with `served`, as the person was asked about it with the same list,
/// saying each step into `steps`.
pub(in crate::update) fn staged(
    served: &Served,
    browser: &Path,
    app: &Path,
    steps: &mut Vec<Step>,
) -> Result<(), String> {
    let asked = confirm_with(served, &[], browser, VERSION)?;
    stage_with(served, &[], Signer::AdHoc, browser, app, &asked, &mut |s| {
        steps.push(s)
    })
}

/// A stand-in app with [`VERSION`] kept, and the list that names it.
pub(in crate::update) fn ready(scratch: &Scratch) -> (PathBuf, PathBuf, Served) {
    let bytes = tarball(&scratch.0, |_| {});
    let browser = kept(&scratch.0, &bytes);
    let served = listing(format!(
        "# builds\n{}\n",
        line(VERSION, &bytes, 13300, 15800)
    ));
    (app(&scratch.0), browser, served)
}

#[test]
fn a_kept_build_is_staged_signed_and_checked_in_a_copy() {
    let scratch = Scratch::new("stage");
    let (app, browser, served) = ready(&scratch);
    assert_eq!(waiting(&browser, &app).as_deref(), Some(VERSION));
    // The question shows the SHA-256 of the list fetched for it, not the one kept on disk.
    fs::write(
        browser.join("cef").join(VERSION).join("source.sha256"),
        "f".repeat(64),
    )
    .unwrap();
    let asked = confirm_with(&served, &[], &browser, VERSION).unwrap();
    let listed = served.0[0].1.clone();
    let listed = String::from_utf8(listed).unwrap();
    assert!(listed.contains(&asked.sha256), "{asked:?}");
    let mut steps = Vec::new();
    staged(&served, &browser, &app, &mut steps).unwrap();
    assert_eq!(
        steps,
        [
            Step::List,
            Step::Tarball,
            Step::Unpack,
            Step::Copy,
            Step::Sign,
            Step::Check
        ]
    );
    let new = new_of(&app);
    assert_eq!(installed_version(&new).as_deref(), Some(VERSION));
    assert_eq!(installed_version(&app).as_deref(), Some(BEFORE));
    assert_eq!(
        fs::read_to_string(new.join("Contents/Resources/cef-source")).unwrap(),
        "cdn\n"
    );
    let note = note::read(&browser).unwrap().unwrap();
    assert_eq!(
        (note.state, note.version.as_str()),
        (State::Staged, VERSION)
    );
    assert!(note.holds(&app));
}

#[test]
fn a_self_built_build_is_staged_against_the_compiled_line_with_no_list() {
    let scratch = Scratch::new("stage-self");
    let bytes = tarball(&scratch.0, |_| {});
    let browser = kept(&scratch.0, &bytes);
    fs::write(browser.join("cef").join(VERSION).join("origin"), "self\n").unwrap();
    let app = app(&scratch.0);
    let lines = self_list::parse(&self_line(VERSION, &bytes, "2026-12-20")).unwrap();
    let sha = lines[0].sha256.clone();
    // Nothing is served: no list is fetched for it.
    let nothing = Served(Vec::new());
    let asked = confirm_with(&nothing, &lines, &browser, VERSION).unwrap();
    assert_eq!(asked.sha256, sha);
    let mut steps = Vec::new();
    stage_with(
        &nothing,
        &lines,
        Signer::AdHoc,
        &browser,
        &app,
        &asked,
        &mut |s| {
            steps.push(s);
        },
    )
    .unwrap();
    assert_eq!(
        steps,
        [
            Step::Tarball,
            Step::Unpack,
            Step::Copy,
            Step::Sign,
            Step::Check
        ]
    );
    let new = new_of(&app);
    assert_eq!(installed_version(&new).as_deref(), Some(VERSION));
    assert_eq!(self_built(&new), Some(sha));

    // A kept tarball the line does not give is refused, and nothing is left.
    let scratch = Scratch::new("stage-self-other");
    let browser = kept(
        &scratch.0,
        &tarball(&scratch.0, |f| {
            fs::write(f.join("other"), "").unwrap();
        }),
    );
    let app = self::app(&scratch.0);
    let error = stage_with(
        &nothing,
        &lines,
        Signer::AdHoc,
        &browser,
        &app,
        &asked,
        &mut |_| {},
    )
    .unwrap_err();
    assert!(
        error.ends_with("the line compiled into oso, so it is not signed"),
        "{error}"
    );
    assert!(!new_of(&app).exists());
    // Without its line, the kept build is asked about as the list gives it.
    assert!(confirm_with(&nothing, &[], &browser, VERSION).is_err());
}

#[test]
fn a_tarball_or_a_list_that_does_not_match_is_refused_and_nothing_is_left() {
    let scratch = Scratch::new("refused");
    let bytes = tarball(&scratch.0, |_| {});
    let browser = kept(&scratch.0, &bytes);
    let app = app(&scratch.0);
    let good = line(VERSION, &bytes, 13300, 15800);
    let other_sha = {
        let mut fields: Vec<String> = good.split(' ').map(str::to_owned).collect();
        fields[6] = "0".repeat(64);
        fields.join(" ")
    };
    let cases = [
        (other_sha, "another SHA-256"),
        (format!("{good}\n{good}"), "2 lines for CEF"),
        (format!("{good}\ncef broken"), "not in its format"),
        (format!("{good}\nwhat else"), "not in its format"),
        (line(VERSION, &bytes, 13300, 15700), "not oso's 15800"),
        (String::new(), "0 lines for CEF"),
        (format!("{good}\n\u{7f}"), "printable ASCII"),
    ];
    for (text, why) in cases {
        let error = staged(&listing(text), &browser, &app, &mut Vec::new()).unwrap_err();
        assert!(error.contains(why), "{why}: {error}");
        assert!(!new_of(&app).exists());
        assert_eq!(note::read(&browser).unwrap(), None);
    }
    let error = staged(&Served(Vec::new()), &browser, &app, &mut Vec::new()).unwrap_err();
    assert!(error.contains("so nothing is signed"), "{error}");
    assert_eq!(
        address(VERSION).len(),
        good.split(' ').nth(4).unwrap().len()
    );
}

#[test]
fn a_framework_with_a_link_or_a_stranger_s_copy_is_refused() {
    let scratch = Scratch::new("link");
    let bytes = tarball(&scratch.0, |at| {
        std::os::unix::fs::symlink("Libraries", at.join("Linked")).unwrap();
    });
    let browser = kept(&scratch.0, &bytes);
    let app = app(&scratch.0);
    let served = listing(line(VERSION, &bytes, 13300, 15800));
    let error = staged(&served, &browser, &app, &mut Vec::new()).unwrap_err();
    assert!(error.contains("holds a link"), "{error}");
    fs::create_dir(new_of(&app)).unwrap();
    let error = staged(&served, &browser, &app, &mut Vec::new()).unwrap_err();
    assert!(error.contains("not a copy this oso made"), "{error}");
    assert!(new_of(&app).is_dir(), "a copy oso did not make stays");
}

#[test]
fn a_bad_build_is_not_staged_and_one_staged_is_swapped_in_and_back() {
    let scratch = Scratch::new("swap");
    let (app, browser, served) = ready(&scratch);
    staged(&served, &browser, &app, &mut Vec::new()).unwrap();
    let swapped = trial::swap_in(&browser, &app, || Ok(())).unwrap().unwrap();
    assert!(swapped.installs());
    assert_eq!(installed_version(&app).as_deref(), Some(VERSION));
    assert_eq!(note::read(&browser).unwrap().unwrap().state, State::Swapped);
    swapped.undo().unwrap();
    assert_eq!(installed_version(&app).as_deref(), Some(BEFORE));
    let note = note::read(&browser).unwrap().unwrap();
    assert_eq!(note.state, State::Staged);
    assert!(note.holds(&app));
    fs::write(browser.join("cef/bad"), format!("{VERSION}\n")).unwrap();
    let error = staged(&served, &browser, &app, &mut Vec::new()).unwrap_err();
    assert!(error.contains("marked bad"), "{error}");
}

#[test]
fn a_list_that_changed_since_the_question_or_cannot_be_fetched_stops_it() {
    let scratch = Scratch::new("changed");
    let (app, browser, served) = ready(&scratch);
    let asked = Waiting {
        version: VERSION.to_owned(),
        sha256: "0".repeat(64),
    };
    let error = stage_with(
        &served,
        &[],
        Signer::AdHoc,
        &browser,
        &app,
        &asked,
        &mut |_| {},
    )
    .unwrap_err();
    assert!(
        error.contains("another SHA-256 than the one you were asked about"),
        "{error}"
    );
    assert!(!new_of(&app).exists());
    let error = confirm_with(&Served(Vec::new()), &[], &browser, VERSION).unwrap_err();
    assert!(error.contains("could not be fetched"), "{error}");
}

#[test]
fn a_distribution_stages_nothing() {
    let scratch = Scratch::new("stage-dist");
    let (app, browser, served) = ready(&scratch);
    fs::write(app.join("Contents/Resources/distribution"), "1\n").unwrap();
    assert_eq!(waiting(&browser, &app), None);
    let mut steps = Vec::new();
    let refused = staged(&served, &browser, &app, &mut steps).unwrap_err();
    assert_eq!(refused, DISTRIBUTION_SAYS);
    assert_eq!(steps, []);
    assert!(!new_of(&app).exists());
}

#[test]
fn a_bundle_says_a_self_built_cef_only_by_its_sha_256() {
    let scratch = Scratch::new("cef-source");
    let resources = scratch.0.join("oso.app/Contents/Resources");
    fs::create_dir_all(&resources).unwrap();
    let app = scratch.0.join("oso.app");
    assert_eq!(self_built(&app), None);
    let sha = "0123456789abcdef".repeat(4);
    for (text, said) in [
        (format!("self {sha}\n"), Some(sha.as_str())),
        ("cdn\n".to_owned(), None),
        (format!("self {sha}"), None),
        (format!("self {}\n", sha.to_uppercase()), None),
        (format!("self {}\n", &sha[1..]), None),
        (format!("self {sha} x\n"), None),
        (format!("cdn {sha}\n"), None),
    ] {
        fs::write(resources.join("cef-source"), &text).unwrap();
        assert_eq!(self_built(&app).as_deref(), said, "{text:?}");
    }
}
