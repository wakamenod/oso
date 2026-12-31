//! Each check of a program inside the project, and the TypeScript entry's choices, on files in
//! a scratch directory.
//!
//! Must not depend on: the editor or a server; these look at files only.

use super::*;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};

/// A fresh project for one test, with `node_modules/.bin`.
fn project(name: &str) -> PathBuf {
    let dir = fs::canonicalize(env::temp_dir())
        .unwrap()
        .join(format!("oso-find-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("node_modules/.bin")).unwrap();
    dir
}

/// A program file at `path`, executable, with `mode`.
fn program_at(path: &Path, mode: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The built-in entry's shape, with `server` for typescript-language-server and `tsc` for
/// the compiler, as looked for on `PATH`, which no test may set: `sh` stands in for one
/// installed there.
fn typescript_with(server: &'static str, tsc: &str) -> Where {
    Where {
        in_project: vec![InProject {
            dir: "node_modules/.bin",
            program: "tsc",
            args: &["--lsp", "--stdio"],
            dir_first: false,
        }],
        when_there: Some(WhenThere {
            file: "node_modules/typescript/lib/tsserver.js",
            program: server,
            args: &["--stdio"],
            means: "the project's TypeScript is older than 7, whose tsc has no --lsp",
            in_package: "lib/tsserver.js",
            means_in_package: "the tsc on PATH is TypeScript older than 7, which has no --lsp",
        }),
        command: vec![tsc.into(), "--lsp".into(), "--stdio".into()],
        also_in: AlsoIn::Nowhere,
        xcode: false,
    }
}

fn typescript() -> Where {
    typescript_with("typescript-language-server", "oso-no-such-tsc")
}

/// `sh` as `PATH` gives it, standing in for a program installed there.
fn sh_on_path(root: &Path) -> PathBuf {
    Executable::from_path("sh", Some(root))
        .unwrap()
        .path()
        .to_owned()
}

#[test]
fn the_projects_server_comes_first_when_its_typescript_is_there() {
    let root = project("first");
    let server = root.join("node_modules/typescript-language-server/lib/cli.mjs");
    program_at(&server, 0o755);
    symlink(
        &server,
        root.join("node_modules/.bin/typescript-language-server"),
    )
    .unwrap();
    program_at(&root.join("node_modules/typescript/lib/tsserver.js"), 0o644);
    program_at(&root.join("node_modules/.bin/tsc"), 0o755);
    let mut passed = Vec::new();
    let (found, args) = program(&typescript(), &root, &mut passed).unwrap();
    assert_eq!(found.path(), server, "the link is followed");
    assert_eq!(args, ["--stdio"]);
    assert!(passed.is_empty());

    // Without tsserver.js, a TypeScript 7, the project's tsc.
    fs::remove_file(root.join("node_modules/typescript/lib/tsserver.js")).unwrap();
    let (found, args) = program(&typescript(), &root, &mut passed).unwrap();
    assert_eq!(found.path(), root.join("node_modules/.bin/tsc"));
    assert_eq!(args, ["--lsp", "--stdio"]);
    assert!(passed.is_empty(), "{passed:?}");
    fs::remove_dir_all(root).unwrap();
}

/// A TypeScript before 7 (6.0.3's layout: tsserver.js and a tsc that knows no `--lsp`) with
/// no typescript-language-server of its own gets the one on `PATH`, never a tsc.
#[test]
fn a_typescript_before_7_gets_the_server_on_path_never_its_tsc() {
    let root = project("six");
    program_at(&root.join("node_modules/typescript/lib/tsserver.js"), 0o644);
    program_at(&root.join("node_modules/.bin/tsc"), 0o755);
    let mut passed = Vec::new();
    let (found, args) = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap();
    assert_eq!(found.path(), sh_on_path(&root));
    assert_eq!(args, ["--stdio"], "the server's, not tsc's");
    assert!(
        passed[0].contains("node_modules/.bin/sh is not used: it is not there"),
        "{passed:?}"
    );

    // With none on `PATH` either, no server, and why; tsc is never tried.
    let mut passed = Vec::new();
    let error = program(
        &typescript_with("oso-no-such-server", "sh"),
        &root,
        &mut passed,
    )
    .unwrap_err();
    assert_eq!(
        error,
        "the project's TypeScript is older than 7, whose tsc has no --lsp, and \
         oso-no-such-server is not installed (looked in node_modules/.bin and on PATH)"
    );
    assert!(passed.iter().all(|why| !why.contains("tsc")), "{passed:?}");
    fs::remove_dir_all(root).unwrap();
}

/// TypeScript 7, the native compiler, has no tsserver.js: its own tsc runs as the server,
/// before the one on `PATH`, and typescript-language-server is not looked for.
#[test]
fn a_typescript_7_gets_its_own_tsc() {
    let root = project("seven");
    program_at(&root.join("node_modules/typescript/lib/tsc.js"), 0o644);
    program_at(&root.join("node_modules/.bin/tsc"), 0o755);
    program_at(
        &root.join("node_modules/.bin/typescript-language-server"),
        0o755,
    );
    let mut passed = Vec::new();
    let (found, args) = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap();
    assert_eq!(found.path(), root.join("node_modules/.bin/tsc"));
    assert_eq!(args, ["--lsp", "--stdio"]);
    assert!(passed.is_empty(), "{passed:?}");

    // Without its own tsc, the one on `PATH`.
    fs::remove_file(root.join("node_modules/.bin/tsc")).unwrap();
    let (found, args) = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap();
    assert_eq!(found.path(), sh_on_path(&root));
    assert_eq!(args, ["--lsp", "--stdio"]);
    fs::remove_dir_all(root).unwrap();
}

/// A tsc installed as npm and Homebrew do, `typescript/bin/tsc` behind a link, standing in
/// for one on `PATH`, which no test may set: before 7 (`lib/tsserver.js` beside its `bin`),
/// typescript-language-server on `PATH` runs in its place, or none, and why; from 7, or laid
/// out otherwise, as a version manager's shim is, it runs.
#[test]
fn a_tsc_on_path_before_7_gives_way_to_the_server_on_path() {
    let root = project("path-tsc");
    fs::remove_dir_all(root.join("node_modules")).unwrap();
    let installed = root
        .parent()
        .unwrap()
        .join(format!("oso-find-installed-{}", std::process::id()));
    let _ = fs::remove_dir_all(&installed);
    let package = installed.join("lib/node_modules/typescript");
    program_at(&package.join("bin/tsc"), 0o755);
    program_at(&package.join("lib/tsserver.js"), 0o644);
    let tsc = installed.join("bin/tsc");
    fs::create_dir_all(tsc.parent().unwrap()).unwrap();
    symlink(package.join("bin/tsc"), &tsc).unwrap();
    let tsc = tsc.to_str().unwrap();
    let mut passed = Vec::new();

    let (found, args) = program(&typescript_with("sh", tsc), &root, &mut passed).unwrap();
    assert_eq!(found.path(), sh_on_path(&root));
    assert_eq!(args, ["--stdio"], "the server's, not tsc's");

    let error = program(
        &typescript_with("oso-no-such-server", tsc),
        &root,
        &mut passed,
    )
    .unwrap_err();
    assert_eq!(
        error,
        format!(
            "the tsc on PATH is TypeScript older than 7, which has no --lsp ({tsc}), and \
             oso-no-such-server is not installed (looked on PATH)"
        )
    );

    // TypeScript 7's package has no tsserver.js: its tsc runs.
    fs::remove_file(package.join("lib/tsserver.js")).unwrap();
    let (found, args) = program(&typescript_with("sh", tsc), &root, &mut passed).unwrap();
    assert_eq!(found.path(), Path::new(tsc));
    assert_eq!(args, ["--lsp", "--stdio"]);

    // A program not in a package's `bin`, such as a shim, cannot be told: it runs.
    program_at(&package.join("lib/tsserver.js"), 0o644);
    let shim = installed.join("shims/tsc");
    program_at(&shim, 0o755);
    let shim = shim.to_str().unwrap();
    let (found, _) = program(&typescript_with("sh", shim), &root, &mut passed).unwrap();
    assert_eq!(found.path(), Path::new(shim));
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(installed).unwrap();
}

/// A project with no `node_modules` at all gets `tsc --lsp` on `PATH`, as before.
#[test]
fn a_project_without_node_modules_gets_tsc_on_path() {
    let root = project("neither");
    fs::remove_dir_all(root.join("node_modules")).unwrap();
    let mut passed = Vec::new();
    let (found, args) = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap();
    assert_eq!(found.path(), sh_on_path(&root));
    assert_eq!(args, ["--lsp", "--stdio"]);
    assert!(
        passed
            .iter()
            .all(|why| why.contains("node_modules/.bin/tsc")),
        "{passed:?}"
    );
    let error = program(&typescript(), &root, &mut passed).unwrap_err();
    assert_eq!(error, "oso-no-such-tsc is not installed (looked on PATH)");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_program_that_leads_out_or_that_others_can_change_is_passed_over() {
    let root = project("checks");
    let outside = root
        .parent()
        .unwrap()
        .join(format!("oso-find-outside-{}", std::process::id()));
    program_at(&outside, 0o755);
    symlink(&outside, root.join("node_modules/.bin/tsc")).unwrap();
    let mut passed = Vec::new();
    let error = program(&typescript(), &root, &mut passed).unwrap_err();
    assert!(
        passed
            .iter()
            .any(|why| why.contains("leads outside the project")),
        "{passed:?}"
    );
    assert!(
        error.contains("oso-no-such-tsc is not installed"),
        "{error}"
    );

    fs::remove_file(root.join("node_modules/.bin/tsc")).unwrap();
    program_at(&root.join("node_modules/.bin/tsc"), 0o775);
    let mut passed = Vec::new();
    assert!(program(&typescript(), &root, &mut passed).is_err());
    assert!(
        passed
            .iter()
            .any(|why| why.contains("others can change it")),
        "{passed:?}"
    );

    fs::remove_file(root.join("node_modules/.bin/tsc")).unwrap();
    fs::create_dir(root.join("node_modules/.bin/tsc")).unwrap();
    let mut passed = Vec::new();
    assert!(program(&typescript(), &root, &mut passed).is_err());
    assert!(
        passed.iter().any(|why| why.contains("not a regular file")),
        "{passed:?}"
    );
    fs::remove_dir_all(root).unwrap();
    fs::remove_file(outside).unwrap();
}

#[test]
fn a_directory_others_can_change_on_the_way_is_refused_too() {
    let root = project("way");
    program_at(&root.join("node_modules/.bin/tsc"), 0o755);
    fs::set_permissions(
        root.join("node_modules/.bin"),
        fs::Permissions::from_mode(0o775),
    )
    .unwrap();
    let mut passed = Vec::new();
    assert!(program(&typescript(), &root, &mut passed).is_err());
    assert!(
        passed.iter().any(|why| why.contains("or the way to it")),
        "{passed:?}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_file_the_projects_server_needs_must_be_the_projects_too() {
    let root = project("needs");
    let server = root.join("node_modules/typescript-language-server/lib/cli.mjs");
    program_at(&server, 0o755);
    symlink(
        &server,
        root.join("node_modules/.bin/typescript-language-server"),
    )
    .unwrap();
    // node_modules/typescript leads to another place than the project.
    let elsewhere = root
        .parent()
        .unwrap()
        .join(format!("oso-find-typescript-{}", std::process::id()));
    program_at(&elsewhere.join("lib/tsserver.js"), 0o644);
    symlink(&elsewhere, root.join("node_modules/typescript")).unwrap();
    // Neither the project's server nor `PATH`'s, which would read it, nor any tsc.
    let mut passed = Vec::new();
    let error = program(&typescript_with("sh", "sh"), &root, &mut passed).unwrap_err();
    assert!(
        error.ends_with("tsserver.js is not used: it leads outside the project"),
        "{error}"
    );
    assert!(passed.is_empty(), "{passed:?}");
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(elsewhere).unwrap();
}

#[test]
fn an_absolute_path_or_a_name_on_path_is_found() {
    let root = env::temp_dir();
    let mut passed = Vec::new();
    let (found, args) = program(
        &plain(&["/bin/sh", "-x"], AlsoIn::Nowhere),
        &root,
        &mut passed,
    )
    .unwrap();
    assert_eq!(found.path(), Path::new("/bin/sh"));
    assert_eq!(args, ["-x"]);
    assert!(program(&plain(&["sh"], AlsoIn::Nowhere), &root, &mut passed).is_ok());
    assert!(
        program(
            &plain(&["/no/such/server"], AlsoIn::Nowhere),
            &root,
            &mut passed
        )
        .is_err()
    );
}

/// ty's entry (ADR 0347): the project's `.venv/bin/ty` first, under every check, then the command.
#[test]
fn a_project_s_own_ty_comes_before_path_s_and_must_stay_inside() {
    let root = project("ty");
    let ty = Where {
        in_project: vec![InProject {
            dir: ".venv/bin",
            program: "ty",
            args: &["server"],
            dir_first: false,
        }],
        ..plain(&["sh", "server"], AlsoIn::LocalBin)
    };
    let mut passed = Vec::new();
    let (found, args) = program(&ty, &root, &mut passed).unwrap();
    assert_eq!(found.path(), sh_on_path(&root));
    assert_eq!(args, ["server"]);
    assert_eq!(
        passed,
        ["the project's .venv/bin/ty is not used: it is not there"]
    );

    let own = root.join(".venv/bin/ty");
    program_at(&own, 0o755);
    let (found, args) = program(&ty, &root, &mut passed).unwrap();
    assert_eq!((found.path(), args), (&*own, vec!["server".into()]));

    // One that others can change, and one that leads out of the project.
    fs::set_permissions(&own, fs::Permissions::from_mode(0o777)).unwrap();
    let (found, _) = program(&ty, &root, &mut passed).unwrap();
    assert_eq!(found.path(), sh_on_path(&root));
    assert!(passed[1].contains("others can change it"), "{passed:?}");
    fs::remove_file(&own).unwrap();
    symlink("/bin/sh", &own).unwrap();
    let (found, _) = program(&ty, &root, &mut passed).unwrap();
    assert_eq!(found.path(), sh_on_path(&root));
    assert!(passed[2].contains("it leads outside"), "{passed:?}");
    fs::remove_dir_all(root).unwrap();
}

/// ADR 0367: an npm package's program is a script, wherever the link to it is; a native one is not.
#[test]
fn a_program_of_an_npm_package_is_told_through_its_link() {
    let dir = project("npms");
    let script = dir.join("lib/node_modules/typescript/bin/tsc");
    program_at(&script, 0o755);
    program_at(&dir.join("bin/native"), 0o755);
    symlink(&script, dir.join("bin/tsc")).unwrap();
    assert!(is_npms(&dir.join("bin/tsc")));
    assert!(!is_npms(&dir.join("bin/native")));
    assert!(!is_npms(&dir.join("bin/none")));
    let _ = fs::remove_dir_all(&dir);
}
