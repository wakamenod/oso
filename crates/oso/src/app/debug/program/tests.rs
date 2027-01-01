//! What the person's words name, and which files are a program of the project.
//!
//! Must not depend on: a process; no program is started.

use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

#[test]
fn a_line_is_split_with_no_shell() {
    let named = Named::of("target/debug/shop --name 'a b' $HOME").unwrap();
    assert_eq!(named.program, "target/debug/shop");
    assert_eq!(named.args, ["--name", "a b", "$HOME"]);
    for line in ["", "  ", "''", "'shop"] {
        assert!(Named::of(line).is_err(), "{line:?}");
    }
}

#[test]
fn only_a_program_under_the_root_is_taken() {
    let dir = std::env::temp_dir().join(format!("oso-debug-program-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let dir = {
        fs::create_dir_all(dir.join("root/sub")).unwrap();
        fs::canonicalize(&dir).unwrap()
    };
    let root = dir.join("root");
    for (file, mode) in [
        ("root/shop", 0o755),
        ("root/notes", 0o644),
        ("other", 0o755),
    ] {
        fs::write(dir.join(file), "").unwrap();
        fs::set_permissions(dir.join(file), fs::Permissions::from_mode(mode)).unwrap();
    }
    symlink("shop", root.join("near")).unwrap();
    symlink("../other", root.join("far")).unwrap();

    let shop = look(&root, "shop").unwrap();
    assert_eq!(shop.path, root.join("shop"));
    assert_eq!(look(&root, "near"), Ok(shop.clone()));
    assert_eq!(look(&root, shop.path.to_str().unwrap()), Ok(shop));
    for (named, why) in [
        ("gone", "is not there"),
        ("far", "is outside the project"),
        ("../other", "is outside the project"),
        ("/bin/sh", "is outside the project"),
        ("sub", "is not a file"),
        ("notes", "is not a program that can be run"),
    ] {
        assert_eq!(look(&root, named), Err(format!("{named} {why}")));
    }
    // What an interpreter runs need not be one, and stands from where it runs.
    fs::write(root.join("sub/main.py"), "").unwrap();
    let main = look_at_file(&root, "sub", "main.py").unwrap();
    assert_eq!(main.path, root.join("sub/main.py"));
    assert_eq!(look_at_file(&root, "", "sub/main.py"), Ok(main));
    for (file, why) in [
        ("../../other", "is outside the project"),
        ("main.py", "is not there"),
        (".", "is not a file"),
    ] {
        let below = if file == "main.py" { "" } else { "sub" };
        assert_eq!(
            look_at_file(&root, below, file),
            Err(format!("{file} {why}"))
        );
    }
    assert!(look_at_interpreter(&root.join("shop")).is_ok());
    assert!(look_at_interpreter(&root.join("gone")).is_err());
    symlink("sub", root.join("near-sub")).unwrap();
    symlink("..", root.join("up")).unwrap();
    assert_eq!(directory(&root, ""), Ok(root.clone()));
    assert_eq!(directory(&root, "near-sub"), Ok(root.join("sub")));
    for (below, why) in [
        ("up", "is outside the project"),
        ("shop", "is not a directory"),
        ("gone", "is not a directory"),
    ] {
        assert_eq!(directory(&root, below), Err(format!("{below} {why}")));
    }
    fs::remove_dir_all(&dir).unwrap();
}
