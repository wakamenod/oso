//! The tests that what a check takes out of a tarball, or removes, stays where it belongs, even
//! when the archive or the state directory is crafted to lead elsewhere.
//!
//! Must not depend on: the network; nothing here is fetched.

use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::Path;

use super::{
    Files, LIST, NEW, OLD, OLDER, Scratch, Served, address, check_with, crafted, failure, line,
    names, now, tarball,
};

#[test]
fn tar_writes_nothing_outside_through_dots_or_a_link() {
    let scratch = Scratch::new("crafted");
    let outside = scratch.0.join("outside");
    fs::create_dir(&outside).unwrap();
    let made = scratch.0.join(format!("made-{NEW}"));
    fs::create_dir_all(made.join("extra")).unwrap();
    fs::write(made.join("extra/escape"), "out").unwrap();
    fs::write(made.join("extra/evil"), "out").unwrap();
    let framework = format!(
        "cef_binary_{NEW}_macosarm64_minimal/Release/Chromium Embedded Framework.framework"
    );
    let link_to = outside.clone();
    let bytes = crafted(
        &scratch.0,
        NEW,
        move |f| symlink(&link_to, f.join("Resources")).unwrap(),
        &[
            (
                "extra/escape",
                format!("{framework}/../../../../../../escape"),
            ),
            ("extra/evil", format!("{framework}/Resources/evil")),
        ],
    );
    let served = Served(vec![
        (
            LIST.to_owned(),
            line(NEW, &bytes, 13300, 15800).into_bytes(),
        ),
        (address(NEW), bytes),
    ]);
    let browser = scratch.0.join("state");
    let error = failure(&served, &browser);
    assert!(
        error.contains("tar could not extract") || error.contains("links outside"),
        "{error}"
    );
    assert_eq!(names(&outside), Vec::<String>::new());
    // Nowhere in the scratch directory but where it was made.
    let mut found = Vec::new();
    let mut pending = vec![scratch.0.clone()];
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(&dir).unwrap() {
            let item = item.unwrap();
            if item.file_type().unwrap().is_dir() {
                pending.push(item.path());
            } else if item.file_name() == "escape" {
                found.push(item.path());
            }
        }
    }
    assert_eq!(found, [made.join("extra/escape")]);
    assert_eq!(names(&browser), ["cef", "lock"]);
}

#[test]
fn a_directory_its_owner_cannot_change_is_refused_and_still_removed() {
    let scratch = Scratch::new("readonly");
    let locked = |f: &Path, mode| {
        let dir = f.join("Versions/A/Libraries");
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    };
    let bytes = tarball(&scratch.0, NEW, |f| locked(f, 0o555));
    let made = scratch.0.join(format!(
        "made-{NEW}/cef_binary_{NEW}_macosarm64_minimal/Release/Chromium Embedded Framework.framework"
    ));
    locked(&made, 0o755);
    let served = Served(vec![
        (
            LIST.to_owned(),
            line(NEW, &bytes, 13300, 15800).into_bytes(),
        ),
        (address(NEW), bytes),
    ]);
    let browser = scratch.0.join("state");
    let error = failure(&served, &browser);
    assert!(error.contains("cannot be changed by its owner"), "{error}");
    assert_eq!(names(&browser), ["cef", "lock"]);
}

#[test]
fn removing_never_follows_a_link() {
    let scratch = Scratch::new("links-kept");
    let sentinel = scratch.0.join("sentinel");
    let keep = sentinel.join("Chromium Embedded Framework.framework/keep");
    fs::create_dir_all(keep.parent().unwrap()).unwrap();
    fs::write(&keep, "kept").unwrap();
    let builds: Vec<(&str, Vec<u8>)> = [OLDER, OLD, NEW]
        .into_iter()
        .map(|v| (v, tarball(&scratch.0, v, |_| {})))
        .collect();
    let browser = scratch.0.join("state");
    let old_name = "150.0.0+gabcdef0+chromium-150.0.0.0";
    for count in 1..=builds.len() {
        if count == 2 {
            symlink(&sentinel, browser.join("cef").join(old_name)).unwrap();
            symlink(&sentinel, browser.join("gone-0123456789abcdef")).unwrap();
        }
        let mut served: Files = builds
            .iter()
            .map(|(v, b)| (address(v), b.clone()))
            .collect();
        let text: Vec<String> = builds[..count]
            .iter()
            .map(|(v, b)| line(v, b, 13300, 15800))
            .collect();
        served.push((LIST.to_owned(), text.join("\n").into_bytes()));
        let report = check_with(&Served(served), &browser, now(), None).unwrap();
        assert_eq!(report.failed, None);
    }
    // The oldest build went; the links stayed, and what they lead to.
    assert_eq!(fs::read_to_string(&keep).unwrap(), "kept");
    assert_eq!(names(&browser.join("cef")), [old_name, OLD, NEW]);
}

#[test]
fn one_instance_checks_at_a_time() {
    let scratch = Scratch::new("lock");
    let browser = scratch.0.join("state");
    let _ = check_with(&Served(vec![]), &browser, now(), None);
    let held = fs::OpenOptions::new()
        .write(true)
        .open(browser.join("lock"))
        .unwrap();
    // A child another test forked may share the lock the check just let go, until it execs.
    assert!(crate::fetching::try_lock_briefly(&held).unwrap());
    let error = check_with(&Served(vec![]), &browser, now(), None).unwrap_err();
    assert!(matches!(error, crate::update::UpdateError::Busy), "{error}");
    drop(held);
    let error = check_with(&Served(vec![]), &browser, now(), None).unwrap_err();
    assert!(error.to_string().contains("fetching failed"), "{error}");
}
