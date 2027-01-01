//! Which adapter is taken of the places there are.
//!
//! Must not depend on: a real debugger, which is never started.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::*;

#[test]
fn the_first_place_with_one_that_can_be_run_is_taken() {
    let dir = std::env::temp_dir().join(format!("oso-debug-find-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let places: Vec<_> = ["none", "plain", "one", "two"]
        .map(|d| dir.join(d).join(NAME))
        .into();
    for (place, mode) in places[1..].iter().zip([0o644, 0o755, 0o755]) {
        fs::create_dir_all(place.parent().unwrap()).unwrap();
        fs::write(place, "").unwrap();
        fs::set_permissions(place, fs::Permissions::from_mode(mode)).unwrap();
    }
    assert_eq!(first(&places).unwrap().path(), places[2]);
    assert!(first(&places[..2]).is_none());
    // Where the system has no place of its own, as on Linux, the one on `PATH` is taken.
    let on_path = || Executable::absolute(&places[3]).ok();
    let path = |found: Option<Executable>| found.map(|found| found.path().to_owned());
    assert_eq!(path(find(None, &[], on_path)).as_ref(), Some(&places[3]));
    assert_eq!(
        path(find(None, &places, on_path)).as_ref(),
        Some(&places[2])
    );
    // A stand-in is the only one, even one that is not there.
    let only = |only: usize| path(find(Some(&places[only]), &places[2..], on_path));
    assert_eq!(only(3).as_ref(), Some(&places[3]));
    assert_eq!(only(0), None);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_person_s_own_is_the_only_one_and_lies_outside_the_project() {
    let dir = std::env::temp_dir().join(format!("oso-debug-own-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let root = dir.join("proj");
    fs::create_dir_all(root.join("bin")).unwrap();
    let put = |name: &str, mode| {
        let path = dir.join(name);
        fs::write(&path, "").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    };
    let (own, plain) = (put("own", 0o755), put("plain", 0o644));
    let inside = put("proj/bin/lldb-dap", 0o755);
    let (into, out) = (dir.join("into"), root.join("out"));
    std::os::unix::fs::symlink(&inside, &into).unwrap();
    std::os::unix::fs::symlink(&own, &out).unwrap();
    let asked = |path: &Path| {
        let named = OwnAdapter::At(path.to_str().unwrap().to_owned());
        adapter(&root, &named).map(|found| found.path().to_owned())
    };
    assert_eq!(asked(&own), Ok(own));
    for (path, why) in [
        (&plain, "is no file that can be run"),
        (&dir, "is no file that can be run"),
        (&dir.join("none"), "is not there"),
        (&inside, "lies in the project"),
        (&into, "lies in the project"),
        (&out, "lies in the project"),
    ] {
        let said = asked(path).unwrap_err();
        assert!(said.contains(why), "{}: {said}", path.display());
    }
    let said = adapter(&root, &OwnAdapter::Mistake).unwrap_err();
    assert!(said.contains("has a mistake"), "{said}");
    // Delve's setting is its own, and is looked at in the same way.
    let named = |path: &Path| OwnAdapter::At(path.to_str().unwrap().to_owned());
    let own = dir.join("own");
    let found = delve(&root, &named(&own)).unwrap();
    assert_eq!(found.path(), own);
    let said = delve(&root, &named(&inside)).unwrap_err();
    assert!(
        said.starts_with("[debug] dlv lies in the project"),
        "{said}"
    );
    let said = delve(&root, &OwnAdapter::Mistake).unwrap_err();
    assert!(said.contains("[debug] dlv in config.toml"), "{said}");
    assert_eq!(debugpy(&root, &named(&own)).unwrap().path(), own);
    let said = debugpy(&root, &named(&inside)).unwrap_err();
    assert!(
        said.starts_with("[debug] debugpy lies in the project"),
        "{said}"
    );
    // What a person installed is taken from its place, but not if that is in the project.
    let name = "oso-no-such-adapter";
    let place = dir.join("programs");
    for at in [&place, &root.join("programs")] {
        fs::create_dir_all(at).unwrap();
        fs::copy(&own, at.join(name)).unwrap();
        let found = installed(&root, (Adapter::Delve, name), Some(at.clone()));
        let wanted = (at == &place).then(|| place.join(name));
        assert_eq!(found.map(|found| found.path().to_owned()), wanted);
    }
    assert!(installed(&root, (Adapter::Delve, name), None).is_none());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_project_s_own_python_runs_its_programs_and_a_broken_one_is_not_passed_over() {
    let dir = std::env::temp_dir().canonicalize().unwrap();
    let dir = dir.join(format!("oso-debug-python-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let bin = dir.join(".venv/bin");
    fs::create_dir_all(&bin).unwrap();
    assert!(python(&dir, &[]).is_err(), "an environment with no Python");
    fs::write(dir.join(".venv/pyvenv.cfg"), "home = /usr/bin\n").unwrap();
    std::os::unix::fs::symlink("/bin/sh", bin.join("python")).unwrap();
    let found = python(&dir, &[]).unwrap();
    assert!(found.path().starts_with(&dir), "{}", found.path().display());
    fs::remove_dir_all(&dir).unwrap();
}
