//! What is said of a project's settings of cargo.
//!
//! Must not depend on: cargo, or the person's own settings.

use std::fs;
use std::os::unix::fs::symlink;

use super::*;

#[test]
fn a_runner_and_variables_are_told_by_file_and_without_their_names() {
    let dir = std::env::temp_dir().join(format!("oso-debug-settings-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let root = dir.join("root");
    let write = |path: &str, text: &str| {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(".cargo/config.toml", "[env]\nABOVE = \"1\"\n");
    write(
        "root/.cargo/config.toml",
        "[env]\nTOKEN = \"hidden\"\n[target.'cfg(unix)']\nrunner = \"wrap\"\n[target.x]\nlinker = \"cc\"\n",
    );
    write(
        "root/tools/x/.cargo/config",
        "[target.x]\nrunner = [\"a\", \"b\"]\n",
    );
    write("root/tools/x/.cargo/config.toml", "[env]\nA = \"1\"\n");
    write(
        "root/tools/.cargo/config.toml",
        "[build]\ntarget = \"x\"\n[env]\n",
    );
    write("root/bad/.cargo/config.toml", "[env\n");
    write("root/far/a", "");
    symlink(dir.join(".cargo"), root.join("far/.cargo")).unwrap();

    let of_root = [
        "Not used: the runner in .cargo/config.toml",
        "Not given to the program: [env] in .cargo/config.toml",
    ];
    for below in ["", "tools", "bad", "far"] {
        assert_eq!(unused(&root, &root.join(below)), of_root, "{below}");
    }
    let mut with_own = vec!["Not used: the runner in tools/x/.cargo/config"];
    with_own.extend(of_root);
    assert_eq!(unused(&root, &root.join("tools/x")), with_own);
    fs::remove_dir_all(&dir).unwrap();
}

/// A project's file nests as deep as the parser allows, in tables and in a file that it rejects at its end.
#[test]
fn a_file_that_nests_deep_is_read_on_the_look_s_stack() {
    let dir = std::env::temp_dir().join(format!("oso-debug-deep-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(".cargo")).unwrap();
    let key = vec!["a"; 79].join(".");
    let nested = format!(
        "x = {}1{}\n",
        format!("{{ {key} = ").repeat(78),
        " }".repeat(78)
    );
    for (end, said) in [("[env]\nA = 1\n", 1), ("[env\n", 0)] {
        fs::write(dir.join(".cargo/config.toml"), format!("{nested}{end}")).unwrap();
        let root = dir.clone();
        let look = std::thread::Builder::new().stack_size(crate::config::STACK);
        let found = look.spawn(move || unused(&root, &root)).unwrap().join();
        assert_eq!(found.unwrap().len(), said, "{end}");
    }
    fs::remove_dir_all(&dir).unwrap();
}
