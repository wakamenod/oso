//! Tests of Swift's and Python's servers in the built-in table, those told of files changed on
//! disk.
//!
//! Must not depend on: the file system, as the tests beside it.

use super::*;

/// The absolute path of a made-up program `name` on this system: `C:` starts one on Windows,
/// where a path from `/` alone is refused.
fn at_opt(name: &str) -> String {
    if cfg!(windows) {
        format!("C:/opt/{name}.exe")
    } else {
        format!("/opt/{name}")
    }
}

/// ADR 0346, step 3: sourcekit-lsp with no flag, the toolchain's variables, and its own question
/// of trust answered by a setting the person can change.
#[test]
fn sourcekit_lsp_takes_a_trusted_project_s_settings() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let swift = lsp.for_mode(Mode::Swift).unwrap();
    assert_eq!(swift.name, "sourcekit-lsp");
    // Objective-C's is the same one (ADR 0364, step 4).
    assert_eq!(swift.modes, [Mode::Swift, Mode::ObjectiveC]);
    assert_eq!(
        lsp.for_mode(Mode::ObjectiveC).unwrap().name,
        "sourcekit-lsp"
    );
    assert_eq!(swift.command, ["sourcekit-lsp"], "no flag");
    assert_eq!(
        swift.env,
        [
            "DEVELOPER_DIR",
            "SDKROOT",
            "TOOLCHAINS",
            "SOURCEKIT_TOOLCHAIN_PATH",
            "XDG_CONFIG_HOME"
        ]
    );
    assert_eq!(swift.options, Some(json!({"bypassWorkspaceTrust": true})));
    assert!(swift.xcode && swift.watches);
    let others = lsp.servers.iter().filter(|entry| entry.name != swift.name);
    let watching = [
        "ty",
        "ruff",
        "sql-language-server",
        "just-lsp",
        "jdtls",
        "kotlin-lsp",
        "haskell-language-server",
    ];
    for entry in others {
        assert!(!entry.xcode, "{}", entry.name);
        let watches = watching.contains(&entry.name.as_str());
        assert_eq!(entry.watches, watches, "{}", entry.name);
    }
    let (lsp, said) = parsed("[lsp.servers.sourcekit-lsp.options]\nbypassWorkspaceTrust = false\n");
    assert!(said.is_empty());
    assert_eq!(
        lsp.for_mode(Mode::Swift).unwrap().options,
        Some(json!({"bypassWorkspaceTrust": false}))
    );
}

/// ADR 0347, step 5: the project's `.venv/bin/ty`, then `PATH`'s, then `~/.local/bin`'s, with no
/// settings, and never oso's own `VIRTUAL_ENV`; in a worktree the main repository's.
#[test]
fn ty_comes_from_the_project_s_environment_first() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let ty = lsp.for_mode(Mode::Python).unwrap();
    assert_eq!(ty.name, "ty");
    let own: Vec<_> = (ty.in_project.iter())
        .map(|own| (own.dir, own.program, own.args))
        .collect();
    assert_eq!(own, [(".venv/bin", "ty", &["server"][..])]);
    assert_eq!(ty.command, ["ty", "server"]);
    assert_eq!(ty.also_in, super::super::lsp::AlsoIn::LocalBin);
    assert_eq!(ty.env, ["XDG_CONFIG_HOME"], "not VIRTUAL_ENV");
    assert_eq!((ty.section.as_deref(), &ty.options), (Some("ty"), &None));
    assert!(ty.watches && ty.main_venv);
    assert_eq!(lsp.servers.iter().filter(|e| e.main_venv).count(), 1);

    // A command of the person's is run as it says, with a worktree's environment still.
    let program = at_opt("ty");
    let (lsp, said) = parsed(&format!(
        "[lsp.servers.ty]\ncommand = [\"{program}\", \"server\"]\n"
    ));
    assert_eq!(said, Vec::<String>::new());
    let ty = lsp.for_mode(Mode::Python).unwrap();
    assert_eq!(ty.command, [program.as_str(), "server"]);
    assert!(ty.in_project.is_empty() && ty.main_venv);
    assert_eq!(ty.also_in, super::super::lsp::AlsoIn::Nowhere);

    // Another server of the person's takes the mode.
    let (lsp, said) = parsed(
        "[lsp.servers.basedpyright]\nmodes = [\"python\"]\n\
         command = [\"basedpyright-langserver\", \"--stdio\"]\n",
    );
    assert!(said.is_empty());
    let other = lsp.for_mode(Mode::Python).unwrap();
    assert_eq!(other.name, "basedpyright");
    assert!(!other.main_venv);
}

/// ADR 0347, step 6: ruff stands beside ty, found in the same places and told of files changed,
/// and is the only one that does.
#[test]
fn ruff_stands_beside_ty_for_python_alone() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let beside: Vec<_> = lsp.servers.iter().filter(|entry| entry.beside).collect();
    let [ruff] = beside[..] else {
        panic!("one alone: {beside:?}");
    };
    assert_eq!(
        (ruff.name.as_str(), &ruff.modes[..]),
        ("ruff", &[Mode::Python][..])
    );
    let own: Vec<_> = (ruff.in_project.iter())
        .map(|own| (own.dir, own.program, own.args))
        .collect();
    assert_eq!(own, [(".venv/bin", "ruff", &["server"][..])]);
    assert_eq!(ruff.command, ["ruff", "server"]);
    assert_eq!(ruff.also_in, super::super::lsp::AlsoIn::LocalBin);
    assert_eq!(ruff.env, ["XDG_CONFIG_HOME"]);
    assert!(ruff.watches && !ruff.main_venv);
}

/// ADR 0347, step 6: a mode's own server comes first, and the person's entries change either
/// without the other.
#[test]
fn the_person_s_entry_replaces_ty_and_ruff_stays_until_it_is_off() {
    let names = |toml: &str| -> Vec<String> {
        let (lsp, said) = parsed(toml);
        assert!(said.is_empty(), "{said:?}");
        lsp.all_for_file(Mode::Python, std::path::Path::new("/p/a.py"), || None)
            .map(|entry| entry.name.clone())
            .collect()
    };
    let own = "[lsp.servers.basedpyright]\nmodes = [\"python\"]\n\
               command = [\"basedpyright-langserver\", \"--stdio\"]\n";
    let no_ruff = "[lsp.servers.ruff]\nenabled = false\n";
    assert_eq!(names(""), ["ty", "ruff"]);
    assert_eq!(names(own), ["basedpyright", "ruff"]);
    assert_eq!(names(no_ruff), ["ty"]);
    assert_eq!(names(&format!("{own}{no_ruff}")), ["basedpyright"]);
    // It stays when the mode's own is off, and is not taken for it.
    let no_ty = "[lsp.servers.ty]\nenabled = false\n";
    assert_eq!(names(no_ty), ["ruff"]);
    assert!(parsed(no_ty).0.for_mode(Mode::Python).is_none());
    // Its command changed, it stands beside still.
    let program = at_opt("ruff");
    let moved = format!("[lsp.servers.ruff]\ncommand = [\"{program}\", \"server\"]\n");
    assert_eq!(names(&moved), ["ty", "ruff"]);
}
