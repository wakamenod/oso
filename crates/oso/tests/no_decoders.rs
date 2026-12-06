//! Guards that oso links no picture decoder (ADR 0231): every decoder is in `oso-view-helper`,
//! a process of its own in its sandbox. `cargo tree` resolves oso's dependencies as a build of
//! oso alone does, with each of its feature sets, and none holds a decoder, oso-platform's
//! `view-decoders`, or tiny-skia's `png-format`. The helper's own tree holds them all, so the
//! check sees what it looks for. A build of the whole workspace is `just release-safety`'s to
//! check, as the helper is built only with its `helper` feature, in an invocation of its own.
//!
//! Must not depend on: anything but oso-platform's process module; it reads what cargo prints.

use std::path::Path;

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

/// The crates that decode a file's picture or read a PDF, which only the helper may link.
const DECODERS: [&str; 8] = [
    "image",
    "png",
    "zune-jpeg",
    "gif",
    "image-webp",
    "resvg",
    "objc2-image-io",
    "objc2-pdf-kit",
];

/// oso's feature sets that change what it links.
const OSO_FEATURES: [&str; 4] = ["", "browser", "dev", "dev,browser"];

/// Each package of `package`'s tree with `features`, for every target, one line each:
/// `name vX.Y.Z [feature,…]`, with a path or `(*)` between for some.
fn tree(package: &str, features: &str) -> Vec<String> {
    let cargo = Executable::absolute(env!("CARGO")).expect("cargo's path");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut args: Vec<std::ffi::OsString> = [
        "tree",
        "--quiet",
        // Not --offline: `--target all` needs every target's manifests, and a machine that
        // builds for one target lacks the others' crates until cargo fetches them, each
        // checked against Cargo.lock's checksum.
        "--locked",
        "--package",
        package,
        "--target",
        "all",
        "--edges",
        "normal,build",
        "--prefix",
        "none",
        "--format",
        "{p} [{f}]",
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    if !features.is_empty() {
        args.extend(["--features".into(), features.into()]);
    }
    let child = spawn(&Spawn {
        executable: &cargo,
        args: &args,
        cwd: Some(&root),
        project: None,
        // What cargo and rustup need to find the toolchain and the downloaded crates.
        inherit: &["CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "RUSTC"],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .expect("start cargo tree");
    let output = child.wait_with_output().expect("cargo tree's output");
    assert!(
        output.status.success(),
        "cargo tree -p {package} --features '{features}' failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("cargo tree prints UTF-8")
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The package's name and its features, from one of [`tree`]'s lines.
fn package_and_features(line: &str) -> (&str, Vec<&str>) {
    let name = line.split(' ').next().unwrap_or_default();
    let features = line
        .rsplit_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(features, _)| features.split(',').filter(|f| !f.is_empty()).collect())
        .unwrap_or_default();
    (name, features)
}

/// What of the view helper's decoders `lines` hold, one finding each.
fn decoders_in(lines: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for line in lines {
        let (name, features) = package_and_features(line);
        let version = line.split(' ').nth(1).unwrap_or_default();
        if DECODERS.contains(&name)
            || (name == "oso-platform" && features.contains(&"view-decoders"))
            || (name == "tiny-skia"
                && version.starts_with("v0.12.")
                && features.contains(&"png-format"))
        {
            found.push(line.clone());
        }
    }
    found.sort();
    found.dedup();
    found
}

#[test]
fn oso_alone_links_no_decoder_with_any_of_its_features() {
    for features in OSO_FEATURES {
        let lines = tree("oso", features);
        assert!(
            lines.iter().any(|line| line.starts_with("oso-platform v")),
            "oso's tree with '{features}' shows no oso-platform; fix this test"
        );
        let found = decoders_in(&lines);
        assert!(
            found.is_empty(),
            "oso with features '{features}' links the view helper's decoders, which only \
             oso-view-helper may (ADR 0231):\n{}",
            found.join("\n")
        );
    }
}

#[test]
fn the_helper_s_tree_holds_what_the_check_looks_for() {
    let found = decoders_in(&tree("oso-view-helper", "oso-view-helper/helper"));
    for wanted in [
        "image ",
        "png ",
        "zune-jpeg ",
        "gif ",
        "image-webp ",
        "resvg ",
        "objc2-image-io ",
        "oso-platform ",
        "tiny-skia ",
    ] {
        assert!(
            found.iter().any(|line| line.starts_with(wanted)),
            "the helper's tree shows no {wanted}; fix this test:\n{}",
            found.join("\n")
        );
    }
}
