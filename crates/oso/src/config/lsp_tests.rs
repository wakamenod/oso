//! The tests of `[lsp]` in [`parse`](super::parse): the built-in table, the person's changes
//! to it, a mode's one server, `options` as JSON, and what is reported of bad ones
//! (ADR 0138, Q3).
//!
//! Must not depend on: `app`, `dispatch` or the file system; these run on strings alone.

use oso_core::buffer::Mode;
use serde_json::json;

use super::lsp::{Lsp, StartWhen};
use super::tests::{Fixture, messages};

fn parsed(text: &str) -> (Lsp, Vec<String>) {
    let f = Fixture::new();
    let loaded = f.parse(text);
    let said = messages(&loaded);
    (loaded.settings.lsp, said)
}

#[test]
fn the_built_in_table_needs_no_configuration() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    assert_eq!(lsp.start, StartWhen::Trusted);
    let rust = lsp.for_mode(Mode::Rust).unwrap();
    assert_eq!(rust.name, "rust-analyzer");
    assert_eq!(rust.command, ["rust-analyzer"]);
    assert_eq!(rust.also_in, super::lsp::AlsoIn::CargoBin);
    assert_eq!(rust.env, ["CARGO_HOME", "RUSTUP_HOME"]);
    assert_eq!(rust.section.as_deref(), Some("rust-analyzer"));
    assert_eq!(rust.options, Some(json!({"cargo": {"targetDir": true}})));
    let go = lsp.for_mode(Mode::Go).unwrap();
    assert_eq!(go.name, "gopls");
    assert_eq!(go.also_in, super::lsp::AlsoIn::GoBin);
    assert_eq!(go.section.as_deref(), Some("gopls"));
    for name in ["GOPATH", "GOPRIVATE", "GOPROXY", "GONOSUMDB", "GOFLAGS"] {
        assert!(go.env.iter().any(|kept| kept == name), "{name}");
    }
    assert_eq!(
        go.options,
        Some(json!({
            "usePlaceholders": true,
            "gofumpt": true,
            "staticcheck": true,
            "completeUnimported": true,
            "matcher": "CaseSensitive",
        }))
    );
    let command = |mode| lsp.for_mode(mode).unwrap().command.clone();
    assert_eq!(command(Mode::Latex), ["texlab"]);
    assert_eq!(command(Mode::Swift), ["sourcekit-lsp"]);
    assert_eq!(command(Mode::Toml), ["taplo", "lsp", "stdio"]);
    assert_eq!(command(Mode::Markdown), ["marksman", "server"]);
    assert!(lsp.for_mode(Mode::Fundamental).is_none());
}

/// TypeScript's entry (ADR 0138, as amended 2026-12-22): typescript-language-server while
/// `tsserver.js` is there, in the project or beside a `tsc` on `PATH`; else the project's `tsc`,
/// then the one on `PATH`.
#[test]
fn typescript_s_entry_picks_by_tsserver_js() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    for mode in [Mode::TypeScript, Mode::Tsx, Mode::JavaScript] {
        let typescript = lsp.for_mode(mode).unwrap();
        assert_eq!(typescript.name, "typescript");
        assert_eq!(typescript.command, ["tsc", "--lsp", "--stdio"]);
        let programs: Vec<&str> = typescript.in_project.iter().map(|p| p.program).collect();
        assert_eq!(programs, ["tsc"]);
        let there = typescript.when_there.as_ref().unwrap();
        assert_eq!(
            (there.file, there.program, there.args),
            (
                "node_modules/typescript/lib/tsserver.js",
                "typescript-language-server",
                &["--stdio"][..]
            )
        );
        assert_eq!(there.in_package, "lib/tsserver.js");
    }
}

/// ruby-lsp (ADR 0192): its Ruby and gem managers' names, never `BUNDLE_GEMFILE`, with which it
/// would not compose its own bundle.
#[test]
fn ruby_lsp_follows_ruby_with_the_names_of_its_ruby_and_gems() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let ruby = lsp.for_mode(Mode::Ruby).unwrap();
    assert_eq!(ruby.name, "ruby-lsp");
    assert_eq!(ruby.command, ["ruby-lsp"]);
    assert_eq!(ruby.also_in, super::lsp::AlsoIn::Nowhere);
    assert_eq!(
        (ruby.section.as_deref(), ruby.options.as_ref()),
        (None, None)
    );
    assert_eq!(
        ruby.env,
        [
            "GEM_HOME",
            "GEM_PATH",
            "GEM_SPEC_CACHE",
            "BUNDLE_PATH",
            "BUNDLE_APP_CONFIG",
            "BUNDLE_USER_HOME",
            "BUNDLE_USER_CONFIG",
            "BUNDLE_USER_CACHE",
            "BUNDLE_WITH",
            "BUNDLE_WITHOUT",
            "RUBY_ROOT",
            "RUBY_ENGINE",
            "RUBY_VERSION",
            "RBENV_ROOT",
            "RBENV_VERSION",
            "ASDF_DIR",
            "ASDF_DATA_DIR",
            "MISE_DATA_DIR",
            "MISE_CONFIG_DIR",
            "MISE_CACHE_DIR",
            "MISE_STATE_DIR",
            "XDG_DATA_HOME",
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
        ]
    );
    assert!(!ruby.env.iter().any(|name| name == "BUNDLE_GEMFILE"));
}

#[test]
fn a_command_of_the_persons_replaces_the_projects_choices() {
    let (lsp, said) = parsed("[lsp.servers.typescript]\ncommand = [\"tsserver-wrapper\"]\n");
    assert!(said.is_empty(), "{said:?}");
    let typescript = lsp.for_mode(Mode::TypeScript).unwrap();
    assert_eq!(typescript.command, ["tsserver-wrapper"]);
    assert!(typescript.in_project.is_empty());
    assert_eq!(typescript.when_there, None);
}

#[test]
fn an_override_changes_only_the_keys_it_names() {
    // An absolute path on this system: `C:` starts one on Windows.
    let program = if cfg!(windows) {
        "C:/ra/bin/rust-analyzer.exe"
    } else {
        "/opt/ra/bin/rust-analyzer"
    };
    let (lsp, said) = parsed(&format!(
        "[lsp]\nstart = \"manual\"\n\
         [lsp.servers.rust-analyzer]\ncommand = [\"{program}\"]\n\
         env = [\"RUSTUP_TOOLCHAIN\", \"CARGO_HOME\"]\n\
         [lsp.servers.rust-analyzer.options]\ncheck.command = \"clippy\"\ncargo.features = [\"a\"]\n",
    ));
    assert_eq!(said, Vec::<String>::new());
    assert_eq!(lsp.start, StartWhen::Manual);
    let rust = lsp.for_mode(Mode::Rust).unwrap();
    assert_eq!(rust.command, [program]);
    assert!(
        rust.also_in == super::lsp::AlsoIn::Nowhere,
        "a command of the person's is looked for where it says"
    );
    assert_eq!(rust.env, ["CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN"]);
    assert_eq!(
        rust.options,
        Some(json!({
            "cargo": {"targetDir": true, "features": ["a"]},
            "check": {"command": "clippy"},
        }))
    );
}

#[test]
fn an_entry_can_be_turned_off_or_added() {
    let (lsp, said) = parsed(
        "[lsp.servers.rust-analyzer]\nenabled = false\n\
         [lsp.servers.my-server]\nmodes = [\"toml\", \"rust\"]\ncommand = [\"my-server\", \"--stdio\"]\n",
    );
    assert_eq!(said, Vec::<String>::new());
    let mine = lsp.for_mode(Mode::Toml).unwrap();
    assert_eq!(mine.name, "my-server");
    assert_eq!(mine.command, ["my-server", "--stdio"]);
    assert_eq!(mine.section.as_deref(), Some("my-server"));
    assert_eq!(lsp.for_mode(Mode::Rust).unwrap().name, "my-server");
    assert!(
        !lsp.servers
            .iter()
            .any(|entry| entry.name == "rust-analyzer" || entry.name == "taplo"),
        "one turned off, one that lost its only mode"
    );
}

#[test]
fn the_persons_entry_wins_a_mode_and_a_second_is_reported() {
    let (lsp, said) = parsed(
        "[lsp.servers.a]\nmodes = [\"rust\"]\ncommand = [\"a\"]\n\
         [lsp.servers.b]\nmodes = [\"rust\"]\ncommand = [\"b\"]\n",
    );
    assert_eq!(lsp.for_mode(Mode::Rust).unwrap().name, "a");
    assert!(
        !lsp.servers
            .iter()
            .any(|entry| entry.name == "rust-analyzer"),
        "the built-in one lost its only mode"
    );
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("[lsp.servers.b] names a mode [lsp.servers.a] has already"));
}

#[test]
fn bad_values_are_reported_and_left_out() {
    let (lsp, said) = parsed(
        "[lsp]\nstart = \"always\"\nother = 1\n\
         [lsp.servers.x]\nmodes = [\"fundamental\", \"klingon\"]\ncommand = [\"x\"]\n\
         [lsp.servers.y]\nmodes = [\"toml\"]\ncommand = [\"bin/y\"]\n\
         [lsp.servers.z]\nmodes = [\"markdown\"]\ncommand = []\n\
         [lsp.servers.rust-analyzer]\nenv = [\"PATH\"]\noptions = 3\nfoo = true\n",
    );
    assert_eq!(lsp.start, StartWhen::Trusted);
    let names: Vec<&str> = lsp
        .servers
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "rust-analyzer",
            "gopls",
            "typescript",
            "texlab",
            "sourcekit-lsp",
            "taplo",
            "marksman",
            "ruby-lsp",
            "clangd",
            "bash-language-server",
            "dart"
        ],
        "only the built-in table: none of the bad ones"
    );
    let all = said.join("\n");
    for part in [
        "[lsp] start takes \"trusted\" or \"manual\", not \"always\"",
        "unknown name \"other\" in [lsp]",
        "[lsp.servers.x] modes takes rust, markdown, toml, go, typescript, tsx, javascript, html, css, json, yaml, c, cpp, ruby, bash, dart, python, latex or swift, skipped",
        "[lsp.servers.x] needs a command and modes, skipped",
        "the program is a name on PATH or an absolute path",
        "from 1 to 64 words",
        "[lsp.servers.rust-analyzer] env cannot pass \"PATH\"",
        "[lsp.servers.rust-analyzer] options takes a table, not a number",
        "unknown name \"foo\" in [lsp.servers.rust-analyzer]",
    ] {
        assert!(all.contains(part), "{part:?} in:\n{all}");
    }
    assert_eq!(lsp.servers[0].env, ["CARGO_HOME", "RUSTUP_HOME"]);
}

#[test]
fn options_nest_only_so_deep() {
    let deep = format!(
        "[lsp.servers.rust-analyzer.options]\n{} = 1\n",
        vec!["a"; 40].join(".")
    );
    let (lsp, said) = parsed(&deep);
    assert!(
        said.iter()
            .any(|line| line.contains("nests more than 32 deep")),
        "{said:?}"
    );
    assert_eq!(
        lsp.for_mode(Mode::Rust).unwrap().options,
        Some(json!({"cargo": {"targetDir": true}})),
        "the built-in settings stay"
    );
    let (lsp, said) =
        parsed("[lsp.servers.rust-analyzer.options]\nwhen = 1979-05-27\nratio = 0.5\nbig = 0x10\n");
    assert!(said.is_empty(), "{said:?}");
    let options = lsp.for_mode(Mode::Rust).unwrap().options.clone().unwrap();
    assert_eq!(options["when"], "1979-05-27");
    assert_eq!(options["ratio"], 0.5);
    assert_eq!(options["big"], 16);
}

#[test]
fn a_bad_name_is_reported() {
    let (_, said) = parsed("[lsp.servers.\"a b\"]\ncommand = [\"x\"]\n");
    assert!(
        said.iter()
            .any(|line| line.contains("a server's name takes letters")),
        "{said:?}"
    );
}

/// ADR 0346, step 3: sourcekit-lsp with no flag, the toolchain's variables, and its own question
/// of trust answered by a setting the person can change.
#[test]
fn sourcekit_lsp_takes_a_trusted_project_s_settings() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let swift = lsp.for_mode(Mode::Swift).unwrap();
    assert_eq!(swift.name, "sourcekit-lsp");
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
    assert!(
        others
            .into_iter()
            .all(|entry| !entry.xcode && !entry.watches)
    );
    let (lsp, said) = parsed("[lsp.servers.sourcekit-lsp.options]\nbypassWorkspaceTrust = false\n");
    assert!(said.is_empty());
    assert_eq!(
        lsp.for_mode(Mode::Swift).unwrap().options,
        Some(json!({"bypassWorkspaceTrust": false}))
    );
}

/// ADR 0192, step 3: clangd for C and C++, with no arguments and no settings.
#[test]
fn clangd_serves_c_and_cpp_with_no_arguments() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    for mode in [Mode::C, Mode::Cpp] {
        let clangd = lsp.for_mode(mode).unwrap();
        assert_eq!(clangd.name, "clangd");
        assert_eq!(clangd.command, ["clangd"], "never --query-driver");
        assert_eq!(clangd.also_in, super::lsp::AlsoIn::Nowhere);
        assert_eq!(clangd.section, None);
        assert_eq!(clangd.options, None);
        assert_eq!(
            clangd.env,
            [
                "SDKROOT",
                "DEVELOPER_DIR",
                "CPATH",
                "C_INCLUDE_PATH",
                "CPLUS_INCLUDE_PATH",
                "XDG_CACHE_HOME"
            ]
        );
        assert!(clangd.helpers.is_empty());
        assert_eq!(
            clangd.flags_from,
            [
                "compile_commands.json",
                "build/compile_commands.json",
                "compile_flags.txt"
            ]
        );
    }
}

/// ADR 0192, step 3: bash-language-server for Bash, with ShellCheck and shfmt as its helpers
/// and explainshell off.
#[test]
fn bash_language_server_serves_bash_with_its_helpers() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let bash = lsp.for_mode(Mode::Bash).unwrap();
    assert_eq!(bash.name, "bash-language-server");
    assert_eq!(bash.command, ["bash-language-server", "start"]);
    assert_eq!(bash.section.as_deref(), Some("bashIde"));
    assert_eq!(bash.options, Some(json!({"explainshellEndpoint": ""})));
    assert!(bash.env.is_empty());
    assert!(bash.flags_from.is_empty());
    let helpers: Vec<(&str, &str)> = bash
        .helpers
        .iter()
        .map(|helper| (helper.program, helper.setting))
        .collect();
    assert_eq!(
        helpers,
        [("shellcheck", "/shellcheckPath"), ("shfmt", "/shfmt/path")]
    );
    // No other entry has any.
    for entry in &lsp.servers {
        if entry.name != "bash-language-server" {
            assert!(entry.helpers.is_empty(), "{}", entry.name);
        }
    }
}

/// ADR 0192 (Q5): the built-in bash-language-server follows no zsh file, by name or shebang;
/// every other entry follows each file of its modes.
#[test]
fn bash_language_server_skips_zsh_s_files() {
    use std::path::Path;
    let (lsp, _) = parsed("");
    let follows = |path: &str| lsp.for_file(Mode::Bash, Path::new(path), || None).is_some();
    for path in [
        "/p/run.sh",
        "/p/x.bash",
        "/p/a.command",
        "/home/me/.bashrc",
        "/home/me/.profile",
        "/p/.envrc",
        // Only the name counts: a directory named as zsh's file is not one.
        "/home/.zshrc/run.sh",
    ] {
        assert!(follows(path), "{path}");
    }
    for path in [
        "/p/prompt.zsh",
        "/p/PROMPT.ZSH",
        "/home/me/.zshrc",
        "/home/me/.zshenv",
        "/home/me/.zprofile",
        "/home/me/.zlogin",
        "/home/me/.zlogout",
    ] {
        assert!(!follows(path), "{path}");
    }
    assert!(
        lsp.for_file(Mode::Rust, Path::new("/p/.zshrc"), || None)
            .is_some()
    );
    // Each name skipped is one `Mode::for_path` gives Bash, so the two lists stay in step.
    for name in super::lsp::ZSH_NAMES {
        let path = Path::new("/home/me").join(name);
        assert_eq!(Mode::for_path(&path), Mode::Bash, "{name}");
        assert!(!follows(path.to_str().unwrap()), "{name}");
    }
    // A change of the person's to the entry keeps the skip.
    let (lsp, said) = parsed("[lsp.servers.bash-language-server]\ncommand = [\"my-bash-ls\"]\n");
    assert!(said.is_empty(), "{said:?}");
    assert!(
        lsp.for_file(Mode::Bash, Path::new("/home/me/.zshrc"), || None)
            .is_none()
    );
    // The person's own entry for Bash follows zsh's files: the skip is the built-in one's.
    let (lsp, said) = parsed("[lsp.servers.my-sh]\nmodes = [\"bash\"]\ncommand = [\"my-sh\"]\n");
    assert!(said.is_empty(), "{said:?}");
    let mine = lsp
        .for_file(Mode::Bash, Path::new("/home/me/.zshrc"), || None)
        .unwrap();
    assert_eq!(mine.name, "my-sh");
    let mine = lsp.for_file(Mode::Bash, Path::new("/p/bin/prompt"), || Some("zsh"));
    assert_eq!(mine.unwrap().name, "my-sh");
}

/// ADR 0192, step 6: the built-in bash-language-server follows no script whose shebang runs
/// zsh, and reads the first line only where the name has not decided and something is skipped.
#[test]
fn bash_language_server_skips_a_zsh_shebang() {
    use std::path::Path;
    let (lsp, _) = parsed("");
    // A loaded zsh script's own interpreter, so the two crates' spellings stay in step.
    let mut zsh = oso_core::buffer::Buffer::visiting("/p/bin/prompt".into());
    zsh.judge_secret(Some(&["/p/bin/prompt".into()]));
    zsh.apply_load(oso_core::load::decode_all(
        b"#!/usr/bin/env zsh\n",
        Default::default(),
    ));
    assert_eq!(zsh.file_mode(), Mode::Bash);
    let path = Path::new("/p/bin/prompt");
    assert!(
        lsp.for_file(Mode::Bash, path, || zsh.interpreter())
            .is_none()
    );
    // The first line is read only where the name has not decided, for an entry that skips.
    let unread = || -> Option<&'static str> { panic!("the first line was read") };
    assert!(
        lsp.for_file(Mode::Bash, Path::new("/p/a.zsh"), unread)
            .is_none()
    );
    assert!(
        lsp.for_file(Mode::Rust, Path::new("/p/main.rs"), unread)
            .is_some()
    );
    assert!(
        lsp.for_file(Mode::Fundamental, Path::new("/p/run"), unread)
            .is_none()
    );
    // A shebang that runs zsh, as `Buffer::interpreter` names it (step 6); others follow.
    let script = Path::new("/p/bin/prompt");
    assert!(lsp.for_file(Mode::Bash, script, || Some("zsh")).is_none());
    for shell in ["bash", "sh", "dash", "ksh"] {
        assert!(
            lsp.for_file(Mode::Bash, script, || Some(shell)).is_some(),
            "{shell}"
        );
    }
}

/// The person's `options` merge over the built-in settings, as ever: a helper's path of theirs
/// is kept for the start to see.
#[test]
fn the_persons_helper_path_is_kept_in_the_options() {
    let (lsp, said) = parsed(
        "[lsp.servers.bash-language-server.options]\nshellcheckPath = \"/opt/sc/shellcheck\"\n",
    );
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(
        lsp.for_mode(Mode::Bash).unwrap().options,
        Some(json!({"explainshellEndpoint": "", "shellcheckPath": "/opt/sc/shellcheck"}))
    );
}

/// Dart's (ADR 0343): the SDK's own server, whose SDK `[flutter] sdk` may name, wherever in the
/// file; a command of the person's is run as it says.
#[test]
fn dart_s_server_is_the_sdk_s() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let dart = lsp.for_mode(Mode::Dart).unwrap();
    assert_eq!(dart.name, "dart");
    assert_eq!(
        dart.command[..5],
        [
            "dart",
            "language-server",
            "--client-id",
            "oso",
            "--client-version"
        ]
    );
    assert_eq!(dart.in_sdk.as_ref().unwrap().sdk, None);
    assert_eq!(dart.section.as_deref(), Some("dart"));
    assert_eq!(
        dart.options,
        Some(json!({
            "completeFunctionCalls": false,
            "enableSnippets": false,
            "inlayHints": false,
        }))
    );
    assert_eq!(
        dart.env,
        [
            "FLUTTER_ROOT",
            "PUB_CACHE",
            "PUB_HOSTED_URL",
            "FLUTTER_STORAGE_BASE_URL",
            "XDG_CONFIG_HOME",
        ]
    );
    let sdk = |text: &str| {
        let (lsp, said) = parsed(text);
        let dart = lsp.for_mode(Mode::Dart).unwrap();
        (dart.in_sdk.as_ref().map(|in_sdk| in_sdk.sdk.clone()), said)
    };
    let options = "[lsp.servers.dart.options]\nenableSnippets = true\n";
    for text in [
        format!("[flutter]\nsdk = \"~/flutter\"\n{options}"),
        format!("{options}[flutter]\nsdk = \"~/flutter\"\n"),
    ] {
        assert_eq!(sdk(&text), (Some(Some("~/flutter".into())), Vec::new()));
    }
    let (own, said) = sdk("[flutter]\nsdk = \"~/f\"\n[lsp.servers.dart]\ncommand = [\"d\"]\n");
    assert_eq!((own, said.len()), (None, 0), "the person's command");
    let (kept, said) = sdk("[flutter]\nsdk = \"flutter\"\nchannel = \"beta\"\n");
    assert_eq!(kept, Some(None));
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(
        said[0].contains("[flutter] sdk takes an absolute path"),
        "{said:?}"
    );
}

/// `[flutter] env` names variables, never values, and is Flutter's tool's alone.
#[test]
fn flutter_s_device_is_an_id_or_a_name() {
    let f = Fixture::new();
    let device = |text: &str| {
        let loaded = f.parse(text);
        let said = messages(&loaded).len();
        (loaded.settings.flutter.device, said)
    };
    let given = device("[flutter]\ndevice = \"iPhone 16\"\n");
    assert_eq!(given, (Some("iPhone 16".to_owned()), 0));
    assert_eq!(device("[flutter]\ndevice = \" \"\n"), (None, 1));
    assert_eq!(device("[flutter]\ndevice = 3\n"), (None, 1));
}

#[test]
fn flutter_s_env_is_names() {
    let f = Fixture::new();
    let env = |text: &str| {
        let loaded = f.parse(text);
        let said = messages(&loaded).len();
        (loaded.settings.flutter.env, said)
    };
    let given = env("[flutter]\nenv = [\"HTTPS_PROXY\"]\n");
    assert_eq!(given, (vec!["HTTPS_PROXY".to_owned()], 0));
    assert_eq!(env("[flutter]\nenv = [\"A=b\"]\n"), (Vec::new(), 1));
}
