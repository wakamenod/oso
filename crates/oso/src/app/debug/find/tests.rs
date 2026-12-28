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
    fs::remove_dir_all(&dir).unwrap();
}
