//! Signing a copy of `oso.app` again once CEF's framework is in it, and checking it (ADR 0206,
//! "Installing", step B7b), by the rules `packaging/macos/browser-bundle.sh` follows for
//! `just install`: `/usr/bin/codesign` from the inside out (the framework's
//! `Libraries/*.dylib`, the framework, `oso Helper`, `oso Helper (Renderer)`, the view helper,
//! a session's host and the device helper if the bundle has them, then the app), the hardened
//! runtime on, no timestamp, no `--deep`, and the entitlements of ADR 0206's table for the kind
//! of identity, from the same files in `packaging/macos/`; the view helper with its own
//! identifier and no entitlements whatever the kind, as `app-bundle.sh sign-view-helper` signs
//! it (ADR 0231), and the host (ADR 0312) and the device helper (ADR 0357) the same way, each
//! with its own. Then every Mach-O in the bundle must
//! be one signed here, each with the runtime and exactly its entitlements, and the bundle must
//! pass a strict check with its nested code. Before signing, `/usr/bin/xattr -c -r` clears what
//! a clone carried, as `just install` clears it.
//!
//! Must not depend on: `list`, `fetch`, `unpack` or `store`.

use std::ffi::OsString;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oso_platform::signature::{self, Signer};

use super::FRAMEWORK;
use crate::fetching::{Ended, run};

/// The one codesign oso starts.
const CODESIGN: &str = "/usr/bin/codesign";

/// The one xattr oso starts.
const XATTR: &str = "/usr/bin/xattr";

/// How long one codesign may take: the keychain may ask the person first.
const SIGN_TIME: Duration = Duration::from_secs(600);

/// The app's identifier, as `just install` signs it.
pub(super) const IDENTIFIER: &str = "io.github.wakamenod.oso";

/// The two helper apps in `Contents/Frameworks`, the base one first.
pub(super) const HELPERS: [&str; 2] = ["oso Helper", "oso Helper (Renderer)"];

/// The view helper that decodes pictures in its sandbox (ADR 0231), beside oso, as
/// `packaging/macos/app-bundle.sh` puts it there.
pub(super) const VIEW_HELPER: &str = "Contents/MacOS/oso-view-helper";

/// The view helper's identifier, as `app-bundle.sh sign-view-helper` signs it.
pub(super) const VIEW_HELPER_IDENTIFIER: &str = "io.github.wakamenod.oso.view-helper";

/// A native session's host (ADR 0312), beside oso. A bundle may hold one or not: a dist
/// accepts a newer one with it before any dist is made with it, so that a dist with no host
/// takes the first that has one.
pub(super) const SESSION_HOST: &str = "Contents/MacOS/oso-session-host";

/// The host's identifier, as `app-bundle.sh sign-session-host` signs it.
pub(super) const SESSION_HOST_IDENTIFIER: &str = "io.github.wakamenod.oso.session-host";

/// The device helper (ADR 0357), beside oso. A bundle may hold one or not: a build made before
/// it had one is still taken.
pub(super) const DEVICE_HELPER: &str = "Contents/MacOS/oso-device-helper";

/// The device helper's identifier, as `app-bundle.sh sign-device-helper` signs it.
pub(super) const DEVICE_HELPER_IDENTIFIER: &str = "io.github.wakamenod.oso.device-helper";

/// The programs beside oso that a bundle may hold or not, each with its identifier, in the order
/// they are signed. One that `packaging/macos/app-bundle.sh` puts there and neither this list
/// nor [`Layout`] names makes the check refuse every bundle it makes, so a test compares them.
const OPTIONAL: [(&str, &str); 2] = [
    (SESSION_HOST, SESSION_HOST_IDENTIFIER),
    (DEVICE_HELPER, DEVICE_HELPER_IDENTIFIER),
];

/// The framework's identifier: CEF's `CFBundleIdentifier`, which codesign takes, as no script
/// gives the framework one of its own.
pub(super) const FRAMEWORK_IDENTIFIER: &str = "org.cef.framework";

const JIT: &str = "com.apple.security.cs.allow-jit";
const DLV: &str = "com.apple.security.cs.disable-library-validation";

/// ADR 0206's table, as `just install` reads it: the same files.
const PLIST_DLV: &str = include_str!("../../../../packaging/macos/entitlements-dlv.plist");
const PLIST_JIT: &str = include_str!("../../../../packaging/macos/entitlements-jit.plist");
const PLIST_JIT_DLV: &str = include_str!("../../../../packaging/macos/entitlements-jit-dlv.plist");

/// What is signed: the app, the base helper, or the renderer's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    App,
    Helper,
    Renderer,
}

/// The entitlements of `what` for `signer`, and the file of the table that gives them.
fn entitlements(
    what: What,
    signer: Signer,
) -> (
    &'static [&'static str],
    Option<(&'static str, &'static str)>,
) {
    let developer_id = matches!(
        signer,
        Signer::Certificate {
            developer_id: true,
            ..
        }
    );
    match (what, developer_id) {
        (What::App | What::Helper, true) => (&[], None),
        (What::Renderer, true) => (&[JIT], Some(("entitlements-jit.plist", PLIST_JIT))),
        (What::App | What::Helper, false) => (&[DLV], Some(("entitlements-dlv.plist", PLIST_DLV))),
        (What::Renderer, false) => (
            &[JIT, DLV],
            Some(("entitlements-jit-dlv.plist", PLIST_JIT_DLV)),
        ),
    }
}

/// The framework, the helper apps, the view helper and the main executable of the bundle `app`.
struct Layout {
    app: PathBuf,
    framework: PathBuf,
    helpers: [PathBuf; 2],
    view_helper: PathBuf,
}

impl Layout {
    fn of(app: &Path) -> Self {
        let frameworks = app.join("Contents/Frameworks");
        Self {
            app: app.to_path_buf(),
            framework: frameworks.join(FRAMEWORK),
            helpers: HELPERS.map(|name| frameworks.join(format!("{name}.app"))),
            view_helper: app.join(VIEW_HELPER),
        }
    }

    /// Those of [`OPTIONAL`] the bundle has, each with its identifier: a file itself, not a link
    /// or a folder, so that what is signed and checked is what oso starts.
    fn optional(&self) -> Result<Vec<(PathBuf, &'static str)>, String> {
        let mut found = Vec::new();
        for (program, identifier) in OPTIONAL {
            let path = self.app.join(program);
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.file_type().is_file() => found.push((path, identifier)),
                Ok(_) => return Err(format!("{} is not a file", shown(&path))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("cannot read {}: {e}", shown(&path))),
            }
        }
        Ok(found)
    }

    /// The framework's `Libraries/*.dylib`, sorted.
    fn libraries(&self) -> Result<Vec<PathBuf>, String> {
        let dir = self.framework.join("Libraries");
        let mut found = Vec::new();
        for item in
            fs::read_dir(&dir).map_err(|e| format!("cannot list the framework's libraries: {e}"))?
        {
            let path = item.map_err(|e| e.to_string())?.path();
            if path.extension().is_some_and(|e| e == "dylib") {
                found.push(path);
            }
        }
        found.sort();
        Ok(found)
    }

    /// Every Mach-O signed here, each one's own file.
    fn mach_os(&self) -> Result<Vec<PathBuf>, String> {
        let mut signed = vec![
            self.app.join("Contents/MacOS/oso"),
            self.view_helper.clone(),
        ];
        signed.extend(self.optional()?.into_iter().map(|(path, _)| path));
        for (helper, name) in self.helpers.iter().zip(HELPERS) {
            signed.push(helper.join("Contents/MacOS").join(name));
        }
        signed.push(self.framework.join("Chromium Embedded Framework"));
        signed.extend(self.libraries()?);
        signed.sort();
        Ok(signed)
    }
}

/// Clears every extended attribute in the bundle `app`, as `just install` does before it
/// signs: Finder information a clone carried would make codesign refuse it. `work` is where
/// xattr runs: an empty private directory, as a run is killed once it holds more than 1 MiB.
///
/// # Errors
///
/// If `/usr/bin/xattr` failed, in words for the person.
pub(super) fn clear_attributes(app: &Path, work: &Path) -> Result<(), String> {
    let args: Vec<OsString> = vec!["-c".into(), "-r".into(), app.into()];
    match run(XATTR, &args, work, work, 1 << 20, Duration::from_secs(120))? {
        Ended::Exited(0) => Ok(()),
        _ => Err("xattr could not clear the copy's extended attributes".to_owned()),
    }
}

/// Signs the bundle `app` from the inside out with `signer`, writing the entitlements' files
/// into `work`, an empty private directory of the install's own, which codesign's runs watch:
/// past 1 MiB, they are killed.
///
/// # Errors
///
/// Which codesign failed, in words for the person; the identity's name is never said.
pub(super) fn sign(app: &Path, signer: Signer, work: &Path) -> Result<(), String> {
    let layout = Layout::of(app);
    let identity = signer.identity();
    for library in layout.libraries()? {
        codesign(&identity, None, None, &library, work)?;
    }
    codesign(&identity, None, None, &layout.framework, work)?;
    for (helper, what) in layout.helpers.iter().zip([What::Helper, What::Renderer]) {
        let file = written(entitlements(what, signer).1, work)?;
        codesign(&identity, file.as_deref(), None, helper, work)?;
    }
    codesign(
        &identity,
        None,
        Some(VIEW_HELPER_IDENTIFIER),
        &layout.view_helper,
        work,
    )?;
    for (program, identifier) in layout.optional()? {
        codesign(&identity, None, Some(identifier), &program, work)?;
    }
    let file = written(entitlements(What::App, signer).1, work)?;
    codesign(&identity, file.as_deref(), Some(IDENTIFIER), app, work)
}

/// The table's file `plist` written into `work`, if there is one.
fn written(plist: Option<(&str, &str)>, work: &Path) -> Result<Option<PathBuf>, String> {
    let Some((name, text)) = plist else {
        return Ok(None);
    };
    let path = work.join(name);
    fs::write(&path, text).map_err(|e| format!("cannot write {name}: {e}"))?;
    Ok(Some(path))
}

/// One codesign of `path`.
fn codesign(
    identity: &str,
    entitlements: Option<&Path>,
    identifier: Option<&str>,
    path: &Path,
    work: &Path,
) -> Result<(), String> {
    let mut args: Vec<OsString> = [
        "--force",
        "--sign",
        identity,
        "--options",
        "runtime",
        "--timestamp=none",
    ]
    .map(OsString::from)
    .to_vec();
    if let Some(file) = entitlements {
        args.push("--entitlements".into());
        args.push(file.into());
    }
    if let Some(identifier) = identifier {
        args.push("--identifier".into());
        args.push(identifier.into());
    }
    args.push(path.into());
    let name = shown(path);
    match run(CODESIGN, &args, work, work, 1 << 20, SIGN_TIME)? {
        Ended::Exited(0) => Ok(()),
        Ended::Exited(code) => Err(format!("codesign could not sign {name} (codesign {code})")),
        Ended::Signalled => Err(format!("codesign was ended by a signal at {name}")),
        Ended::TooLong | Ended::TooLarge => Err(format!("codesign took too long at {name}")),
    }
}

/// The last two names of `path`, for a message.
fn shown(path: &Path) -> String {
    let names: Vec<_> = path.iter().rev().take(2).collect();
    names
        .iter()
        .rev()
        .map(|n| n.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Checks the bundle `app` as signed by [`sign`] with `signer`: every Mach-O in it one of
/// those signed there; each with the hardened runtime and exactly its entitlements, the view
/// helper, a session's host and the device helper none; the framework, the view helper, the
/// host and the device helper if they are there, and the bundle validly signed, strictly and
/// with their nested code, by the certificate that signed this process, or only valid if it is
/// ad hoc; and `codesign --verify --strict --deep` content. It reads every file, hundreds of
/// megabytes.
///
/// # Errors
///
/// What is wrong, in words for the person.
pub(super) fn check(app: &Path, signer: Signer, work: &Path) -> Result<(), String> {
    check_as(app, signer, work, &|path, _| {
        signature::check_signed_like_this_app(path).map_err(|e| e.to_string())
    })
}

/// As [`check`], with `valid` saying whether the framework, the view helper, a session's host
/// and the device helper if they are there, and the app are validly signed by whom they must be,
/// each as the identifier it is called with: [`FRAMEWORK_IDENTIFIER`],
/// [`VIEW_HELPER_IDENTIFIER`], those of [`OPTIONAL`] and [`IDENTIFIER`]. A dist checks a
/// newer dist by its team and Apple's notarization (ADR 0212), and the entitlements by
/// `signer`'s kind.
///
/// # Errors
///
/// What is wrong, in words for the person.
pub(super) fn check_as(
    app: &Path,
    signer: Signer,
    work: &Path,
    valid: &dyn Fn(&Path, &str) -> Result<(), String>,
) -> Result<(), String> {
    let layout = Layout::of(app);
    let expected = layout.mach_os()?;
    let found = mach_os_in(app)?;
    let optional = layout.optional()?;
    if let Some((script, _)) = optional.iter().find(|(path, _)| !found.contains(path)) {
        return Err(format!("{} is there but is no Mach-O", shown(script)));
    }
    if let Some(odd) = found.iter().find(|f| !expected.contains(f)) {
        return Err(format!("{} is code that was not signed here", shown(odd)));
    }
    if let Some(missing) = expected.iter().find(|e| !found.contains(e)) {
        return Err(format!("{} is missing", shown(missing)));
    }
    let entitled = |path: &Path, keys: &[&str]| {
        signature::check_entitlements(path, keys).map_err(|e| format!("{}: {e}", shown(path)))
    };
    entitled(app, entitlements(What::App, signer).0)?;
    for (helper, what) in layout.helpers.iter().zip([What::Helper, What::Renderer]) {
        entitled(helper, entitlements(what, signer).0)?;
    }
    // No entitlements whatever the kind, as `app-bundle.sh check-view-helper` (ADR 0231), and
    // none for the host (ADR 0312) and the device helper (ADR 0357).
    entitled(&layout.view_helper, &[])?;
    for (program, _) in &optional {
        entitled(program, &[])?;
    }
    entitled(&layout.framework, &[])?;
    for library in layout.libraries()? {
        entitled(&library, &[])?;
    }
    let mut signed = vec![
        (layout.framework.as_path(), FRAMEWORK_IDENTIFIER),
        (layout.view_helper.as_path(), VIEW_HELPER_IDENTIFIER),
    ];
    signed.extend(optional.iter().map(|(path, id)| (path.as_path(), *id)));
    signed.push((layout.app.as_path(), IDENTIFIER));
    for (path, identifier) in signed {
        valid(path, identifier).map_err(|e| format!("{}: {e}", shown(path)))?;
    }
    let args: Vec<OsString> = ["--verify", "--strict", "--deep"]
        .map(OsString::from)
        .into_iter()
        .chain([app.as_os_str().to_owned()])
        .collect();
    match run(CODESIGN, &args, work, work, 1 << 20, SIGN_TIME)? {
        Ended::Exited(0) => Ok(()),
        _ => Err("codesign --verify --strict refused the bundle".to_owned()),
    }
}

/// Every file under `root` that starts as a Mach-O or a universal binary, links not followed,
/// sorted.
fn mach_os_in(root: &Path) -> Result<Vec<PathBuf>, String> {
    const MAGICS: [[u8; 4]; 6] = [
        [0xcf, 0xfa, 0xed, 0xfe],
        [0xce, 0xfa, 0xed, 0xfe],
        [0xfe, 0xed, 0xfa, 0xcf],
        [0xfe, 0xed, 0xfa, 0xce],
        [0xca, 0xfe, 0xba, 0xbe],
        [0xbe, 0xba, 0xfe, 0xca],
    ];
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    let fail = |e: std::io::Error| format!("cannot read the bundle: {e}");
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(&dir).map_err(fail)? {
            let item = item.map_err(fail)?;
            let kind = item.file_type().map_err(fail)?;
            if kind.is_dir() {
                pending.push(item.path());
            } else if kind.is_file() {
                let mut magic = [0_u8; 4];
                let read = fs::File::open(item.path())
                    .and_then(|mut f| f.read_exact(&mut magic))
                    .is_ok();
                if read && MAGICS.contains(&magic) {
                    found.push(item.path());
                }
            }
        }
    }
    found.sort();
    Ok(found)
}

#[cfg(test)]
#[path = "packaged_tests.rs"]
mod packaged_tests;

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::path::{Path, PathBuf};

    use oso_platform::signature::Signer;

    use super::{
        DLV, FRAMEWORK_IDENTIFIER, IDENTIFIER, JIT, OPTIONAL, PLIST_DLV, PLIST_JIT, PLIST_JIT_DLV,
        VIEW_HELPER, VIEW_HELPER_IDENTIFIER, What, check, check_as, codesign, entitlements, sign,
        written,
    };
    use crate::update::FRAMEWORK;
    use crate::update::install::tests::app;
    use crate::update::tests::Scratch;

    /// A stand-in `oso.app`, signed ad hoc as B7b signs it, and an empty directory to check in.
    fn signed_app(scratch: &Scratch) -> (PathBuf, PathBuf) {
        let app = app(&scratch.0);
        let work = scratch.0.join("work");
        fs::create_dir(&work).unwrap();
        (app, work)
    }

    #[test]
    fn a_bundle_with_the_view_helper_checks_out_each_part_as_its_identifier() {
        let scratch = Scratch::new("sign-view-helper");
        let (app, work) = signed_app(&scratch);
        check(&app, Signer::AdHoc, &work).unwrap();
        let asked = RefCell::new(Vec::new());
        check_as(&app, Signer::AdHoc, &work, &|path, identifier| {
            asked
                .borrow_mut()
                .push((path.to_path_buf(), identifier.to_owned()));
            Ok(())
        })
        .unwrap();
        let frameworks = app.join("Contents/Frameworks");
        assert_eq!(
            asked.into_inner(),
            [
                (frameworks.join(FRAMEWORK), FRAMEWORK_IDENTIFIER.to_owned()),
                (app.join(VIEW_HELPER), VIEW_HELPER_IDENTIFIER.to_owned()),
                (app.clone(), IDENTIFIER.to_owned()),
            ]
        );
        // A dist's refusal of any one of them is the check's.
        let error = check_as(&app, Signer::AdHoc, &work, &|path, _| {
            if path.ends_with(VIEW_HELPER) {
                Err("not notarized".to_owned())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(error, "MacOS/oso-view-helper: not notarized");
    }

    #[test]
    fn a_bundle_without_the_view_helper_or_with_another_mach_o_is_refused() {
        let scratch = Scratch::new("sign-odd");
        let (app, work) = signed_app(&scratch);
        let helper = app.join(VIEW_HELPER);
        let kept = scratch.0.join("kept-view-helper");
        fs::rename(&helper, &kept).unwrap();
        let error = check(&app, Signer::AdHoc, &work).unwrap_err();
        assert_eq!(error, "MacOS/oso-view-helper is missing");
        fs::rename(&kept, &helper).unwrap();
        // Another Mach-O, wherever it is, even signed like the rest.
        for odd in ["Contents/MacOS/oso-other-helper", "Contents/Resources/tool"] {
            let path = app.join(odd);
            fs::copy(&helper, &path).unwrap();
            let error = check(&app, Signer::AdHoc, &work).unwrap_err();
            assert!(
                error.ends_with("is code that was not signed here"),
                "{error}"
            );
            fs::remove_file(&path).unwrap();
        }
        check(&app, Signer::AdHoc, &work).unwrap();
    }

    #[test]
    fn a_view_helper_with_entitlements_is_refused() {
        let scratch = Scratch::new("sign-entitled");
        let (app, work) = signed_app(&scratch);
        // The view helper signed with entitlements and the bundle sealed again over it, so that
        // only the entitlements are wrong.
        let file = written(Some(("entitlements-dlv.plist", PLIST_DLV)), &work).unwrap();
        let helper = app.join(VIEW_HELPER);
        let at = |path: &Path, file: Option<&Path>, identifier| {
            codesign("-", file, Some(identifier), path, &work).unwrap();
        };
        at(&helper, file.as_deref(), VIEW_HELPER_IDENTIFIER);
        at(&app, file.as_deref(), IDENTIFIER);
        let error = check(&app, Signer::AdHoc, &work).unwrap_err();
        assert_eq!(
            error,
            format!("MacOS/oso-view-helper: its entitlements are wrong: found {DLV}, wanted none")
        );
        // Signed again with none, it checks out.
        at(&helper, None, VIEW_HELPER_IDENTIFIER);
        at(&app, file.as_deref(), IDENTIFIER);
        check(&app, Signer::AdHoc, &work).unwrap();
    }

    /// [`signed_app`] with `program` beside oso, a copy of the view helper, the bundle signed
    /// again over it as B7b signs it.
    fn signed_app_with(scratch: &Scratch, program: &str) -> (PathBuf, PathBuf) {
        let (app, work) = signed_app(scratch);
        fs::copy(app.join(VIEW_HELPER), app.join(program)).unwrap();
        let signing = scratch.0.join("signing");
        fs::create_dir(&signing).unwrap();
        sign(&app, Signer::AdHoc, &signing).unwrap();
        (app, work)
    }

    /// `program` as a message names it.
    fn said(program: &str) -> &str {
        program.strip_prefix("Contents/").unwrap()
    }

    /// A dist without one of them takes one with it, so each is checked only where it is (ADR
    /// 0312, ADR 0357): signed and checked as its own identifier, after the view helper.
    #[test]
    fn a_bundle_with_an_optional_program_checks_it_out_as_its_identifier() {
        for (program, own) in OPTIONAL {
            let scratch = Scratch::new("sign-optional");
            let (app, work) = signed_app_with(&scratch, program);
            check(&app, Signer::AdHoc, &work).unwrap();
            let asked = RefCell::new(Vec::new());
            check_as(&app, Signer::AdHoc, &work, &|path, identifier| {
                asked
                    .borrow_mut()
                    .push((path.to_path_buf(), identifier.to_owned()));
                Ok(())
            })
            .unwrap();
            let frameworks = app.join("Contents/Frameworks");
            assert_eq!(
                asked.into_inner(),
                [
                    (frameworks.join(FRAMEWORK), FRAMEWORK_IDENTIFIER.to_owned()),
                    (app.join(VIEW_HELPER), VIEW_HELPER_IDENTIFIER.to_owned()),
                    (app.join(program), own.to_owned()),
                    (app.clone(), IDENTIFIER.to_owned()),
                ]
            );
            let error = check_as(&app, Signer::AdHoc, &work, &|path, _| {
                if path.ends_with(program) {
                    Err("not notarized".to_owned())
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
            assert_eq!(error, format!("{}: not notarized", said(program)));
        }
    }

    #[test]
    fn an_optional_program_with_entitlements_is_refused() {
        for (program, own) in OPTIONAL {
            let scratch = Scratch::new("sign-optional-entitled");
            let (app, work) = signed_app_with(&scratch, program);
            let file = written(Some(("entitlements-dlv.plist", PLIST_DLV)), &work).unwrap();
            let at = |path: &Path, identifier| {
                codesign("-", file.as_deref(), Some(identifier), path, &work).unwrap();
            };
            at(&app.join(program), own);
            at(&app, IDENTIFIER);
            let error = check(&app, Signer::AdHoc, &work).unwrap_err();
            assert_eq!(
                error,
                format!(
                    "{}: its entitlements are wrong: found {DLV}, wanted none",
                    said(program)
                )
            );
        }
    }

    /// What oso is to start must be the file signed and checked: a link, a folder or a file that
    /// is no code in the program's place is refused, by the check and by the signing.
    #[test]
    fn an_optional_program_that_is_a_link_a_folder_or_no_mach_o_is_refused() {
        for (program, _) in OPTIONAL {
            let scratch = Scratch::new("sign-optional-odd");
            let (app, work) = signed_app(&scratch);
            let path = app.join(program);
            let no_file = format!("{} is not a file", said(program));
            std::os::unix::fs::symlink(app.join(VIEW_HELPER), &path).unwrap();
            assert_eq!(check(&app, Signer::AdHoc, &work).unwrap_err(), no_file);
            let signing = scratch.0.join("signing");
            fs::create_dir(&signing).unwrap();
            assert_eq!(sign(&app, Signer::AdHoc, &signing).unwrap_err(), no_file);
            fs::remove_file(&path).unwrap();
            fs::create_dir(&path).unwrap();
            assert_eq!(check(&app, Signer::AdHoc, &work).unwrap_err(), no_file);
            fs::remove_dir(&path).unwrap();
            fs::write(&path, b"#!/bin/sh\n").unwrap();
            assert_eq!(
                check(&app, Signer::AdHoc, &work).unwrap_err(),
                format!("{} is there but is no Mach-O", said(program))
            );
            fs::remove_file(&path).unwrap();
            check(&app, Signer::AdHoc, &work).unwrap();
        }
    }

    /// The keys a plist of the table names, each set to `<true/>`.
    fn keys(plist: &str) -> Vec<&str> {
        let mut keys: Vec<&str> = plist
            .split("<key>")
            .skip(1)
            .map(|rest| {
                let (key, after) = rest.split_once("</key>").unwrap();
                assert!(after.trim_start().starts_with("<true/>"), "{key} is true");
                key
            })
            .collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn the_table_is_packaging_s_files() {
        assert_eq!(keys(PLIST_DLV), [DLV]);
        assert_eq!(keys(PLIST_JIT), [JIT]);
        assert_eq!(keys(PLIST_JIT_DLV), [JIT, DLV]);
        let developer_id = Signer::Certificate {
            sha1: [1; 20],
            developer_id: true,
        };
        let local = Signer::Certificate {
            sha1: [1; 20],
            developer_id: false,
        };
        for signer in [Signer::AdHoc, local, developer_id] {
            for what in [What::App, What::Helper, What::Renderer] {
                let (expected, file) = entitlements(what, signer);
                let named = file.map_or_else(Vec::new, |(_, text)| keys(text));
                assert_eq!(named, expected, "{what:?} {signer:?}");
            }
        }
        assert_eq!(entitlements(What::App, developer_id).0, [] as [&str; 0]);
        assert_eq!(entitlements(What::Renderer, developer_id).0, [JIT]);
        assert_eq!(entitlements(What::Helper, Signer::AdHoc).0, [DLV]);
    }
}
