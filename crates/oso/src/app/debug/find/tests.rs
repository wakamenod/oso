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
