//! oso's own table of language servers (ADR 0138, Q2; ADR 0192): each mode's server, how it
//! is found and what it is told, before the person's changes.
//!
//! Must not depend on: `app`, `dispatch` or the file system, as `[lsp]`'s parsing.

use oso_core::buffer::Mode;
use oso_lsp::protocol::ClassText;
use oso_lsp::server::Import;
use serde_json::json;

use super::{AlsoIn, Entry, Helper, InProject, InSdk, Keeps, Needs, Skips, WhenThere};

/// What ruby-lsp takes from oso's environment: the person's Ruby and gems, as chruby, rbenv,
/// asdf and mise set them (ADR 0192). Never `BUNDLE_GEMFILE`: with it, ruby-lsp would not
/// compose its own bundle.
const RUBY_ENV: [&str; 24] = [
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
];

/// An entry of `name` for `modes`, running `command`, its section its name, and nothing else.
pub(super) fn entry(name: &str, modes: &[Mode], command: &[&str]) -> Entry {
    Entry {
        name: name.to_owned(),
        modes: modes.to_vec(),
        in_project: Vec::new(),
        when_there: None,
        in_sdk: None,
        command: command.iter().map(|word| (*word).to_owned()).collect(),
        also_in: AlsoIn::Nowhere,
        env: Vec::new(),
        section: Some(name.to_owned()),
        settings_by_section: false,
        options: None,
        helpers: &[],
        skips: Skips::Nothing,
        flags_from: &[],
        xcode: false,
        watches: false,
        main_venv: false,
        asks_dune: false,
        keeps_data: None,
        imports_by: None,
        shows_classes: None,
        snippets: false,
        beside: false,
        needs: None,
        leaves_out: Vec::new(),
    }
}

/// `entry`, told that oso takes snippets (ADR 0379).
fn told(mut entry: Entry) -> Entry {
    entry.snippets = true;
    entry
}

/// Vue's components (ADR 0367): TypeScript reads one from 7.1 on, through a program the project's
/// `tsconfig.json` names, which runs in Node.
const VUE: Needs = Needs {
    of: oso_lsp::server::Needs {
        language: "vue",
        server: "typescript",
        from: (7, 1),
        says: "Vue files get no server: they need TypeScript 7.1 or later in the project",
        formats: false,
    },
    program: "node",
    without: "Vue files get no server: node is not installed (looked on PATH)",
    server_without: "node is not installed (looked on PATH), and TypeScript's server runs in it",
};

/// oso's own table (ADR 0138, Q2).
pub(super) fn builtin() -> Vec<Entry> {
    vec![
        Entry {
            also_in: AlsoIn::CargoBin,
            // rustup's proxy needs them when they are not the defaults (step 3's Q3).
            env: vec!["CARGO_HOME".into(), "RUSTUP_HOME".into()],
            options: Some(json!({
                // Its own target directory, so that its checks never wait on `cargo`'s lock.
                "cargo": {"targetDir": true},
                // Of its inlay hints, the types and the names of parameters (ADR 0369).
                "inlayHints": {"chainingHints": {"enable": false}},
            })),
            // Seen (ADR 0379, step 5a).
            snippets: true,
            ..entry("rust-analyzer", &[Mode::Rust], &["rust-analyzer"])
        },
        gopls(),
        Entry {
            // A TypeScript before 7, which has `tsserver.js`, gets typescript-language-server,
            // the project's or else `PATH`'s: its `tsc` has no `--lsp`. Any other gets the
            // native compiler's own server, the project's `tsc` first (ADR 0138, Which servers,
            // as amended 2026-12-22).
            when_there: Some(WhenThere {
                file: "node_modules/typescript/lib/tsserver.js",
                program: "typescript-language-server",
                args: &["--stdio"],
                means: "the project's TypeScript is older than 7, whose tsc has no --lsp",
                // A tsc on `PATH` from npm or Homebrew is `typescript/bin/tsc` (ADR 0138, as
                // amended 2026-12-22).
                in_package: "lib/tsserver.js",
                means_in_package: "the tsc on PATH is TypeScript older than 7, which has no --lsp",
            }),
            in_project: vec![InProject {
                dir: "node_modules/.bin",
                program: "tsc",
                args: &["--lsp", "--stdio"],
                dir_first: false,
            }],
            options: Some(typescript_options()),
            needs: Some(VUE),
            ..entry(
                "typescript",
                &[Mode::TypeScript, Mode::Tsx, Mode::JavaScript, Mode::Vue],
                &["tsc", "--lsp", "--stdio"],
            )
        },
        told(entry("texlab", &[Mode::Latex], &["texlab"])),
        sourcekit_lsp(),
        phpantom_lsp(),
        lemminx(),
        told(entry("taplo", &[Mode::Toml], &["taplo", "lsp", "stdio"])),
        entry("marksman", &[Mode::Markdown], &["marksman", "server"]),
        Entry {
            env: RUBY_ENV.map(str::to_owned).to_vec(),
            // Its settings come with no section of `workspace/configuration`.
            section: None,
            ..entry("ruby-lsp", &[Mode::Ruby], &["ruby-lsp"])
        },
        clangd(),
        bash_language_server(),
        dart(),
        ty(),
        ruff(),
        sql_language_server(),
        just_lsp(),
        docker_langserver(),
        jdtls(),
        kotlin_lsp(),
        haskell_language_server(),
        ocamllsp(),
    ]
}

/// gopls for Go.
fn gopls() -> Entry {
    Entry {
        also_in: AlsoIn::GoBin,
        // The person's Go settings, from oso's own environment: without them gopls's module
        // loading would ask the public proxy about private modules.
        env: [
            "GOPATH",
            "GOROOT",
            "GOBIN",
            "GOFLAGS",
            "GOPROXY",
            "GOPRIVATE",
            "GONOPROXY",
            "GONOSUMDB",
            "GOSUMDB",
            "GOINSECURE",
            "GOMODCACHE",
            "GOTOOLCHAIN",
        ]
        .map(str::to_owned)
        .to_vec(),
        options: Some(json!({
            "usePlaceholders": true,
            "gofumpt": true,
            "staticcheck": true,
            "completeUnimported": true,
            "matcher": "CaseSensitive",
            // It gives none by default (ADR 0369).
            "hints": {
                "assignVariableTypes": true,
                "rangeVariableTypes": true,
                "parameterNames": true,
            },
        })),
        // Seen (ADR 0379, step 5a).
        snippets: true,
        ..entry("gopls", &[Mode::Go], &["gopls"])
    }
}

/// What TypeScript's servers are told as they start, and the native compiler's again when it asks for
/// the section `typescript`. Neither gives inlay hints by default (ADR 0369): the compiler's own
/// server reads `inlayHints` of that section, and typescript-language-server `preferences` at the
/// start.
fn typescript_options() -> serde_json::Value {
    json!({
        // Without it no component is read. It lets a trusted project's `tsconfig.json` name a
        // program that runs (ADR 0367, Q1). typescript-language-server ignores it.
        "runExternalCode": true,
        "inlayHints": {
            "parameterNames": {"enabled": "all"},
            "variableTypes": {"enabled": true},
        },
        "preferences": {
            "includeInlayParameterNameHints": "all",
            "includeInlayVariableTypeHints": true,
        },
    })
}

/// jdtls for Java (ADR 0356). Its import runs the project's build, so what it starts with and
/// may fetch is said in security.md.
fn jdtls() -> Entry {
    Entry {
        // The person's Gradle and its caches. Never `JAVA_HOME`: in many shells it names the
        // project's Java, too old to run the server.
        env: ["GRADLE_USER_HOME", "GRADLE_HOME", "XDG_CACHE_HOME"]
            .map(str::to_owned)
            .to_vec(),
        section: Some("java".into()),
        settings_by_section: true,
        options: Some(json!({
            // The Gradle daemon it leaves ends after 10 idle minutes, not 3 hours. A JVM
            // argument would not do it.
            "import": {"gradle": {"arguments": ["-Dorg.gradle.daemon.idletimeout=600000"]}},
            // With jars here it would send the hash of each to a public site.
            "project": {"referencedLibraries": []},
            // With libraries shown, the references of a common name in them too are tens of
            // thousands of places.
            "search": {"scope": "projectOnly"},
            // Its rows after a value come with parts of the text around them.
            "completion": {"postfix": {"enabled": false}},
        })),
        // Seen (ADR 0379, step 5c).
        snippets: true,
        keeps_data: Some(Keeps::Jdtls),
        // Of its requests the one that reaches builds in subfolders too.
        imports_by: Some(Import::Command("java.project.import")),
        shows_classes: Some(ClassText::Contents),
        // It takes each save's text with `didSave`, which oso does not send: this instead.
        watches: true,
        ..entry(
            "jdtls",
            &[Mode::Java],
            &[
                "jdtls",
                // The script's own is 1 GB at first and a quarter of the memory at most.
                "--jvm-arg=-Xms256m",
                "--jvm-arg=-Xmx2G",
                // No `.project`, `.classpath` or `.settings` in the project.
                "--jvm-arg=-Djava.import.generatesMetadataFilesAtProjectRoot=false",
            ],
        )
    }
}

/// kotlin-lsp for Kotlin (ADR 0359). Its import runs the project's build, so what it starts with and
/// may fetch is said in security.md.
fn kotlin_lsp() -> Entry {
    Entry {
        // As jdtls's. `JAVA_HOME` would choose the Java of the builds alone, as the server has its
        // own and finds one for them, and is left to the person.
        env: ["GRADLE_USER_HOME", "GRADLE_HOME", "XDG_CACHE_HOME"]
            .map(str::to_owned)
            .to_vec(),
        keeps_data: Some(Keeps::KotlinLsp),
        imports_by: Some(Import::Reload),
        shows_classes: Some(ClassText::Decompile),
        watches: true,
        ..entry(
            "kotlin-lsp",
            &[Mode::Kotlin],
            &["kotlin-lsp", "--stdio", "--data-sharing=none"],
        )
    }
}

/// haskell-language-server for Haskell (ADR 0375), by its wrapper, which starts the build of it for the
/// project's GHC. It runs the project's build and code of its files, which security.md says.
fn haskell_language_server() -> Entry {
    Entry {
        // Where the person's compilers, packages and settings are.
        env: [
            "GHCUP_INSTALL_BASE_PREFIX",
            "GHCUP_USE_XDG_DIRS",
            "CABAL_DIR",
            "CABAL_CONFIG",
            "STACK_ROOT",
            "STACK_XDG",
            "HIE_BIOS_CACHE_DIR",
            "XDG_CACHE_HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
        ]
        .map(str::to_owned)
        .to_vec(),
        section: Some("haskell".into()),
        // hlint's hints stay on, as the server has them (the author, 2026-12-29).
        options: Some(json!({
            // Only what is open: the whole project would take more memory still.
            "checkProject": false,
            // It offers to run the code in a comment.
            "plugin": {"eval": {"globalOn": false}},
        })),
        skips: Skips::Hsc,
        watches: true,
        ..entry(
            "haskell-language-server",
            &[Mode::Haskell, Mode::LiterateHaskell],
            &["haskell-language-server-wrapper", "--lsp"],
        )
    }
}

/// ocamllsp for OCaml (ADR 0378): the one of the project's own switch, which finds `dune` and
/// `ocamlformat` beside itself. It runs the project's compile-time programs, which security.md says.
fn ocamllsp() -> Entry {
    Entry {
        in_project: vec![InProject {
            dir: "_opam/bin",
            program: "ocamllsp",
            args: &[],
            dir_first: true,
        }],
        // Never `OCAMLLIB`, `OCAMLPATH` or `CAML_LD_LIBRARY_PATH`: they name another switch's libraries.
        env: Vec::new(),
        skips: Skips::OcamlScripts,
        asks_dune: true,
        ..entry("ocamllsp", &[Mode::Ocaml], &["ocamllsp"])
    }
}

/// The Dart SDK's own server (ADR 0343).
fn dart() -> Entry {
    Entry {
        in_sdk: Some(InSdk::default()),
        // The SDK's and the package cache's places, and the mirrors the person set.
        env: [
            "FLUTTER_ROOT",
            "PUB_CACHE",
            "PUB_HOSTED_URL",
            "FLUTTER_STORAGE_BASE_URL",
            "XDG_CONFIG_HOME",
        ]
        .map(str::to_owned)
        .to_vec(),
        // Calls with their arguments, and its templates (ADR 0379, step 5c).
        options: Some(json!({
            "completeFunctionCalls": true,
            "enableSnippets": true,
        })),
        snippets: true,
        ..entry(
            "dart",
            &[Mode::Dart],
            &[
                "dart",
                "language-server",
                "--client-id",
                "oso",
                "--client-version",
                env!("CARGO_PKG_VERSION"),
            ],
        )
    }
}

/// sourcekit-lsp for Swift (ADR 0346) and Objective-C (ADR 0364).
fn sourcekit_lsp() -> Entry {
    Entry {
        // The toolchain and SDK the person chose, and where the server's own settings are.
        env: [
            "DEVELOPER_DIR",
            "SDKROOT",
            "TOOLCHAINS",
            "SOURCEKIT_TOOLCHAIN_PATH",
            "XDG_CONFIG_HOME",
        ]
        .map(str::to_owned)
        .to_vec(),
        // It starts only for a project the person trusted, so its own question would ask the
        // same again. As a setting, not a flag: a server that does not know the flag ends.
        options: Some(json!({"bypassWorkspaceTrust": true})),
        xcode: true,
        // It builds a module again only once told that a file of it changed.
        watches: true,
        // Seen (ADR 0379, step 5b).
        snippets: true,
        ..entry(
            "sourcekit-lsp",
            &[Mode::Swift, Mode::ObjectiveC],
            &["sourcekit-lsp"],
        )
    }
}

/// `phpantom_lsp` for PHP (ADR 0366) and Blade (ADR 0372). It runs the project's own PHPStan and
/// the like by itself, which security.md says.
fn phpantom_lsp() -> Entry {
    Entry {
        // Where `cargo install` puts it.
        also_in: AlsoIn::CargoBin,
        // Where the person's own settings of it are, which can turn those tools off.
        env: vec!["XDG_CONFIG_HOME".into()],
        // It starts only for a project the person trusted, so its own question would ask the same
        // again. 1.1.0 knows neither the question nor the setting.
        options: Some(json!({"workspaceTrusted": true})),
        // An error on each variable that may be missing, as in `{{ $a ?? 'b' }}` or an `@isset`: a
        // template's come from outside it.
        leaves_out: vec![(Mode::Blade, vec!["unknown_variable".into()])],
        // Seen (ADR 0379, step 5b).
        snippets: true,
        ..entry("phpantom_lsp", &[Mode::Php, Mode::Blade], &["phpantom_lsp"])
    }
}

/// lemminx for XML (ADR 0362), which fetches nothing: its downloads are off, and its proxy leads
/// nowhere, for this computer's own addresses too.
fn lemminx() -> Entry {
    Entry {
        section: Some("xml".into()),
        settings_by_section: true,
        options: Some(json!({
            "downloadExternalResources": {"enabled": false},
            "validation": {"resolveExternalEntities": false},
            "useCache": true,
        })),
        snippets: true,
        ..entry(
            "lemminx",
            &[Mode::Xml],
            &[
                "lemminx",
                "-Dhttp.proxyHost=127.0.0.1",
                "-Dhttp.proxyPort=9",
                "-Dhttps.proxyHost=127.0.0.1",
                "-Dhttps.proxyPort=9",
                "-Dhttp.nonProxyHosts=",
            ],
        )
    }
}

/// ty for Python (ADR 0347).
fn ty() -> Entry {
    Entry {
        // The version the project pins.
        in_project: vec![InProject {
            dir: ".venv/bin",
            program: "ty",
            args: &["server"],
            dir_first: false,
        }],
        also_in: AlsoIn::LocalBin,
        // Where the person's own settings for it are. Never `VIRTUAL_ENV`: an oso started in a
        // shell with one active would give it to every project.
        env: vec!["XDG_CONFIG_HOME".into()],
        // It does not see a file changed on disk until told.
        watches: true,
        main_venv: true,
        ..entry("ty", &[Mode::Python], &["ty", "server"])
    }
}

/// sql-language-server for SQL (ADR 0348). It cannot connect to a database, and no entry of
/// this table may (Q3).
fn sql_language_server() -> Entry {
    Entry {
        also_in: AlsoIn::LocalBin,
        section: Some("sqlLanguageServer".into()),
        // It would write keywords in upper case (Q6).
        options: Some(json!({"format": {"keywordCase": "preserve"}})),
        // It knows the tables from the project's `.sql` files, and asks to be told of changes.
        watches: true,
        ..entry(
            "sql-language-server",
            &[Mode::Sql],
            &["sql-language-server", "--stdio"],
        )
    }
}

/// just-lsp for Justfiles (ADR 0349). Its command that runs a recipe is never sent: oso asks the
/// person and runs `just` itself.
fn just_lsp() -> Entry {
    Entry {
        // Where `cargo install` puts it.
        also_in: AlsoIn::CargoBin,
        // It reads the files a justfile imports, and its settings, again only once told.
        watches: true,
        snippets: true,
        ..entry("just-lsp", &[Mode::Just], &["just-lsp"])
    }
}

/// docker-langserver for Dockerfiles (ADR 0349). It is never asked for completions in a `FROM`, where
/// it would look the image up on the network: the app holds that for every server.
fn docker_langserver() -> Entry {
    told(entry(
        "docker-langserver",
        &[Mode::Dockerfile],
        &["docker-langserver", "--stdio"],
    ))
}

/// ruff for Python, beside ty: it lints, fixes and formats (ADR 0347, step 6).
fn ruff() -> Entry {
    Entry {
        // The version the project pins.
        in_project: vec![InProject {
            dir: ".venv/bin",
            program: "ruff",
            args: &["server"],
            dir_first: false,
        }],
        also_in: AlsoIn::LocalBin,
        // Where the person's own settings for it are.
        env: vec!["XDG_CONFIG_HOME".into()],
        // It reads `ruff.toml` and `pyproject.toml` again only once told.
        watches: true,
        beside: true,
        ..entry("ruff", &[Mode::Python], &["ruff", "server"])
    }
}

/// clangd for C and C++ (ADR 0192, Q7).
fn clangd() -> Entry {
    Entry {
        // The toolchain's: Xcode's `xcrun` shim and its SDK, and the include paths the
        // person's compiler takes (ADR 0192). No `--query-driver`, the one flag that makes
        // clangd run a compiler.
        env: [
            "SDKROOT",
            "DEVELOPER_DIR",
            "CPATH",
            "C_INCLUDE_PATH",
            "CPLUS_INCLUDE_PATH",
            "XDG_CACHE_HOME",
        ]
        .map(str::to_owned)
        .to_vec(),
        section: None,
        flags_from: &[
            "compile_commands.json",
            "build/compile_commands.json",
            "compile_flags.txt",
        ],
        // Calls with the names of their arguments; what it sends was seen (ADR 0379).
        snippets: true,
        ..entry("clangd", &[Mode::C, Mode::Cpp], &["clangd"])
    }
}

/// bash-language-server for Bash, but zsh's files (ADR 0192, Q5 and Q11).
fn bash_language_server() -> Entry {
    Entry {
        section: Some("bashIde".into()),
        // Its one feature that reaches the network, off by default, off for sure.
        options: Some(json!({"explainshellEndpoint": ""})),
        helpers: &[
            Helper {
                program: "shellcheck",
                setting: "/shellcheckPath",
                without: "lint",
            },
            Helper {
                program: "shfmt",
                setting: "/shfmt/path",
                without: "formatting",
            },
        ],
        // ShellCheck refuses zsh (Q5).
        skips: Skips::Zsh,
        ..told(entry(
            "bash-language-server",
            &[Mode::Bash],
            &["bash-language-server", "start"],
        ))
    }
}
