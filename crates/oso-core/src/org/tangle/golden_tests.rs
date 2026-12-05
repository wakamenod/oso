//! The golden fixtures: synthetic Org files with the bytes Org 9.8.10 tangled from them (see
//! `fixtures/README.md`), planned here and compared byte for byte, with each target's mode.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::{Scope, plan};
use crate::rope::Rope;

/// Where the fixtures place the Org file's directory and the home directory.
const ROOT: &str = "/fixture";

/// The files Emacs wrote for one case, by path under `ROOT`, with their modes.
fn expected(case: &Path) -> BTreeMap<String, (Vec<u8>, u32)> {
    let modes = fs::read_to_string(case.join("modes")).unwrap_or_default();
    let mut files = BTreeMap::new();
    for line in modes.lines() {
        let (mode, path) = line.split_once('\t').expect("a mode and a path");
        let bytes = fs::read(case.join("out").join(path)).expect("an expected file");
        let mode = u32::from_str_radix(mode, 8).expect("an octal mode");
        files.insert(path.to_owned(), (bytes, mode));
    }
    files
}

/// A path under `ROOT` as the fixtures write it.
fn relative(path: &Path) -> String {
    let rest = path
        .strip_prefix(ROOT)
        .expect("a target under the fixture root");
    rest.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// How one case came out.
enum Outcome {
    Same,
    Refused(String),
    Different(String),
}

/// Checks one case.
fn check(case: &Path) -> Outcome {
    match compare(case) {
        Ok(()) => Outcome::Same,
        Err(why) if why.starts_with("refused") => Outcome::Refused(why),
        Err(why) => Outcome::Different(why),
    }
}

/// Compares one case; the reason it differs, if it does.
fn compare(case: &Path) -> Result<(), String> {
    let text = fs::read_to_string(case.join("case.org")).map_err(|e| e.to_string())?;
    let rope = Rope::from(text.as_str());
    let root = PathBuf::from(ROOT);
    let scope = match fs::read_to_string(case.join("args")) {
        Ok(args) => {
            let mut words = args.split_whitespace();
            let arg = words.next().unwrap_or_default();
            let line: usize = words.next().and_then(|l| l.parse().ok()).unwrap_or(1);
            let offset = rope.line_start(line - 1);
            match arg {
                "4" => Scope::Block(offset),
                "16" => Scope::TargetOf(offset),
                _ => return Err(format!("bad args {args:?}")),
            }
        }
        Err(_) => Scope::File,
    };
    let source = root.join("work").join("case.org");
    let plan = plan(&rope, &source, &root.join("home"), scope)
        .map_err(|refusal| format!("refused: {refusal:?}"))?;
    let want = expected(case);
    let mut got = BTreeMap::new();
    for target in plan.targets() {
        let path = relative(&target.path);
        let parent = path.rsplit_once('/').map_or("", |(dir, _)| dir);
        if parent != "work" && parent != "home" && !target.mkdirp {
            return Err(format!(
                "{path}: Emacs made its directory, the plan would not"
            ));
        }
        got.insert(path, (target.bytes.clone(), target.mode.unwrap_or(0o644)));
    }
    if got != want {
        let show = |files: &BTreeMap<String, (Vec<u8>, u32)>| {
            files
                .iter()
                .map(|(p, (b, m))| format!("{p} {m:o} {:?}", String::from_utf8_lossy(b)))
                .collect::<Vec<_>>()
                .join("\n")
        };
        return Err(format!("got:\n{}\nwant:\n{}", show(&got), show(&want)));
    }
    if scope == Scope::File {
        let set: Vec<String> = plan
            .target_set()
            .paths()
            .iter()
            .map(|p| relative(p))
            .collect();
        let mut written: Vec<String> = want.keys().cloned().collect();
        written.sort();
        let mut set_sorted = set.clone();
        set_sorted.sort();
        if set_sorted != written {
            return Err(format!("target set {set:?}, written {written:?}"));
        }
    }
    Ok(())
}

/// Checks every case in `dir`: the number of cases and the refusals, each `case: why`. Every
/// case that differs fails, and every case refused unless `refusals_allowed`.
fn check_all(dir: &Path, refusals_allowed: bool) -> (usize, Vec<String>) {
    let mut cases: Vec<PathBuf> = fs::read_dir(dir)
        .expect("a fixture directory")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("case.org").is_file())
        .collect();
    cases.sort();
    let mut failures = Vec::new();
    let mut refused = Vec::new();
    for case in &cases {
        match check(case) {
            Outcome::Same => {}
            Outcome::Refused(why) if refusals_allowed => {
                refused.push(format!("{}: {why}", case.display()));
            }
            Outcome::Refused(why) | Outcome::Different(why) => {
                failures.push(format!("{}: {why}", case.display()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
    (cases.len(), refused)
}

#[test]
fn every_golden_fixture_plans_emacs_bytes() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/org/tangle/fixtures");
    let (count, _) = check_all(&dir, false);
    assert!(count >= 20, "only {count} fixtures");
}

/// The same check on a directory of cases made elsewhere, for a local comparison with more
/// cases than the repository keeps: `OSO_ORG_TANGLE_CASES=DIR cargo test -- --ignored`.
#[test]
#[ignore = "needs OSO_ORG_TANGLE_CASES, a directory of cases made with regen.sh"]
#[expect(
    clippy::disallowed_macros,
    reason = "a local comparison reports what was refused"
)]
fn cases_from_the_environment_plan_emacs_bytes() {
    let dir = std::env::var_os("OSO_ORG_TANGLE_CASES").expect("OSO_ORG_TANGLE_CASES");
    let (count, refused) = check_all(Path::new(&dir), true);
    for line in &refused {
        eprintln!("{line}");
    }
    eprintln!("{count} cases, {} refused", refused.len());
}
