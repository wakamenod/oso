//! The tests of a check, with a stand-in for curl and tarballs made here with `/usr/bin/tar`.
//!
//! Must not depend on: the network; nothing here is fetched.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use oso_platform::process::{self, Executable, Sink, Source, Spawn};

use super::{LIST, Report, check_with, is_distribution, waiting};
use crate::fetching::Fetch;

const NEW: &str = "158.0.9+gabcdef0+chromium-158.0.8127.99";
const OLD: &str = "158.0.6+g23f1736+chromium-158.0.8127.89";
const OLDER: &str = "158.0.3+g8c29be2+chromium-158.0.8127.18";
const APPEARED: &str = "2026-11-25T05:31:04Z";
const APPEARED_SECONDS: u64 = 1_795_584_664;

/// A new empty directory, removed when dropped.
pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new(name: &str) -> Self {
        let mut random = [0_u8; 6];
        oso_platform::random::fill(&mut random).unwrap();
        let tag: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let path = std::env::temp_dir().join(format!("oso-cef-{name}-{tag}"));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What the stand-in serves: the bytes for each address.
pub(super) type Files = Vec<(String, Vec<u8>)>;

/// curl's stand-in: the bytes for each address, written as curl would, within the limit.
pub(super) struct Served(pub(super) Files);

impl Fetch for Served {
    fn fetch(
        &self,
        address: &str,
        limit: u64,
        _: u32,
        into: &Path,
        grew: &dyn Fn(u64),
    ) -> Result<(), String> {
        let (_, bytes) = self
            .0
            .iter()
            .find(|(a, _)| a == address)
            .ok_or("the server answered with an error")?;
        if bytes.len() as u64 > limit {
            return Err("it was larger than expected".to_owned());
        }
        fs::write(into, bytes).map_err(|e| e.to_string())?;
        grew(bytes.len() as u64);
        Ok(())
    }
}

pub(super) fn address(version: &str) -> String {
    format!(
        "https://cef-builds.spotifycdn.com/cef_binary_{}_macosarm64_minimal.tar.bz2",
        version.replace('+', "%2B")
    )
}

/// A build's tarball as Spotify's is laid out, with `extra` called on its framework.
pub(super) fn tarball(scratch: &Path, version: &str, extra: impl Fn(&Path)) -> Vec<u8> {
    crafted(scratch, version, extra, &[])
}

/// [`tarball`], with each `(file, name)` of `added` added last: `file`, in the directory that
/// holds the distribution, under `name` as written, `..` and all.
fn crafted(
    scratch: &Path,
    version: &str,
    extra: impl Fn(&Path),
    added: &[(&str, String)],
) -> Vec<u8> {
    let made = scratch.join(format!("made-{version}"));
    let top = format!("cef_binary_{version}_macosarm64_minimal");
    let framework = made
        .join(&top)
        .join("Release/Chromium Embedded Framework.framework");
    fs::create_dir_all(framework.join("Versions/A/Libraries")).unwrap();
    fs::create_dir_all(made.join(&top).join("include")).unwrap();
    fs::write(made.join(&top).join("include/cef_version.h"), "// header").unwrap();
    fs::write(
        framework.join("Versions/A/Chromium Embedded Framework"),
        version,
    )
    .unwrap();
    fs::write(
        framework.join("Versions/A/Libraries/libcef_sandbox.dylib"),
        "sandbox",
    )
    .unwrap();
    symlink("A", framework.join("Versions/Current")).unwrap();
    symlink("Versions/Current/Libraries", framework.join("Libraries")).unwrap();
    extra(&framework);
    let out = scratch.join(format!("{version}.tar.bz2"));
    let mut args: Vec<OsString> = vec![
        "-c".into(),
        "-j".into(),
        "-P".into(),
        "-f".into(),
        out.clone().into(),
        "-C".into(),
        made.clone().into(),
    ];
    for (file, name) in added {
        args.push("-s".into());
        args.push(format!(",^{file}$,{name},").into());
    }
    args.push(top.into());
    args.extend(added.iter().map(|(file, _)| OsString::from(*file)));
    tar(&args);
    fs::read(out).unwrap()
}

/// Runs `/usr/bin/tar` with `args`, which must succeed.
pub(super) fn tar(args: &[OsString]) {
    let tar = Executable::absolute("/usr/bin/tar").unwrap();
    let output = process::spawn(&Spawn {
        executable: &tar,
        args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap()
    .wait_with_output()
    .unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// The list's line for `version`'s `bytes`, serving API versions `min` to `last`.
pub(super) fn line(version: &str, bytes: &[u8], min: u32, last: u32) -> String {
    let scratch = Scratch::new("hash");
    let file = scratch.0.join("t");
    fs::write(&file, bytes).unwrap();
    let digest = oso_platform::signature::file_sha256(&file).unwrap();
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "cef {version} {min} {last} {} {} {hex} {APPEARED} {APPEARED}",
        address(version),
        bytes.len()
    )
}

pub(super) fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(APPEARED_SECONDS + 3 * 86_400 + 60)
}

/// A `self-builds.txt` line for `version`'s `bytes`, built the day after the list's builds
/// appeared, and last fetched on `expires`.
pub(super) fn self_line(version: &str, bytes: &[u8], expires: &str) -> String {
    let sha = line(version, bytes, 0, 0)
        .split(' ')
        .nth(6)
        .unwrap()
        .to_owned();
    format!(
        "self {version} 13300 15800 cef_binary_{version}_macosarm64_minimal.tar.bz2 {} {sha} 2026-11-26T00:00:00Z {expires}",
        bytes.len()
    )
}

/// Why a check, which read the list, kept no build.
fn failure(served: &Served, browser: &Path) -> String {
    let report = check_with(served, browser, now(), None).unwrap();
    assert_eq!(report.fetched, None);
    report.failed.unwrap()
}

/// The names in `dir`, sorted.
pub(super) fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn the_newest_build_is_fetched_verified_and_kept_pending() {
    let scratch = Scratch::new("fetch");
    let new = tarball(&scratch.0, NEW, |_| {});
    let old = tarball(&scratch.0, OLD, |_| {});
    let list = format!(
        "# list\n{}\n{}\n",
        line(NEW, &new, 13300, 15800),
        line(OLD, &old, 13300, 15800)
    );
    let served = Served(vec![
        (LIST.to_owned(), list.clone().into_bytes()),
        (address(NEW), new.clone()),
        (address(OLD), old),
    ]);
    let browser = scratch.0.join("state/browser");
    let report = check_with(&served, &browser, now(), None).unwrap();
    assert_eq!(
        report,
        Report {
            fetched: Some(NEW.to_owned()),
            kept: Some(NEW.to_owned()),
            behind: None,
            beyond: None,
            failed: None,
            broken_lines: 0,
            whole_app: false,
            self_built: None,
            self_not_fetched: None,
            self_expired: None,
            token_days: None,
        }
    );
    // Only cef/ is left in browser/: the work directory is gone.
    assert_eq!(names(&browser), ["cef", "lock"]);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&browser), mode(&browser.join("cef"))), (0o700, 0o700));
    let kept = browser.join("cef").join(NEW);
    let tarball_name = format!("cef_binary_{NEW}_macosarm64_minimal.tar.bz2");
    assert_eq!(
        names(&kept),
        [tarball_name.as_str(), "entry", "pending", "source.sha256"]
    );
    // The tarball as fetched; nothing unpacked is kept.
    assert_eq!(fs::read(kept.join(&tarball_name)).unwrap(), new);
    let source = fs::read_to_string(kept.join("source.sha256")).unwrap();
    let sha = line(NEW, &new, 0, 0).split(' ').nth(6).unwrap().to_owned();
    assert_eq!(
        source,
        format!("{sha}  cef_binary_{NEW}_macosarm64_minimal.tar.bz2\n")
    );
    assert_eq!(
        fs::read_to_string(kept.join("entry")).unwrap(),
        format!("{}\n", line(NEW, &new, 13300, 15800))
    );
    // A second check finds nothing newer and fetches nothing.
    let again = check_with(&served, &browser, now(), None).unwrap();
    assert_eq!(again.fetched, None);
    assert_eq!(again.kept.as_deref(), Some(NEW));
}

#[test]
fn a_build_that_differs_from_the_list_is_refused_and_removed() {
    let scratch = Scratch::new("refuse");
    let new = tarball(&scratch.0, NEW, |_| {});
    let good = line(NEW, &new, 13300, 15800);
    let mut flipped = new.clone();
    let last = flipped.len() - 1;
    flipped[last] ^= 1;
    let mut longer = new.clone();
    longer.push(0);
    for (served, why) in [
        (flipped, "SHA-256"),
        (new[..new.len() - 1].to_vec(), "bytes"),
        (longer, "larger than expected"),
    ] {
        let served = Served(vec![
            (LIST.to_owned(), good.clone().into_bytes()),
            (address(NEW), served),
        ]);
        let browser = scratch.0.join(format!("state-{why}"));
        let error = failure(&served, &browser);
        assert!(error.contains(why), "{error}");
        assert_eq!(names(&browser), ["cef", "lock"]);
        assert_eq!(names(&browser.join("cef")), Vec::<String>::new());
    }
}

#[test]
fn a_framework_with_a_link_outside_or_a_second_name_is_refused() {
    let scratch = Scratch::new("links");
    let outside = tarball(&scratch.0, NEW, |f| {
        symlink("../../../../../../etc", f.join("Versions/A/Resources")).unwrap();
    });
    let check = |bytes: &[u8], state: &str| {
        let served = Served(vec![
            (LIST.to_owned(), line(NEW, bytes, 13300, 15800).into_bytes()),
            (address(NEW), bytes.to_vec()),
        ]);
        let browser = scratch.0.join(state);
        let error = failure(&served, &browser);
        assert_eq!(names(&browser.join("cef")), Vec::<String>::new());
        assert_eq!(names(&browser), ["cef", "lock"]);
        error
    };
    let error = check(&outside, "state-out");
    assert!(error.contains("could not be unpacked"), "{error}");
    assert!(error.contains("links outside"), "{error}");
    let scratch2 = Scratch::new("hard");
    let linked = tarball(&scratch2.0, NEW, |f| {
        fs::hard_link(
            f.join("Versions/A/Chromium Embedded Framework"),
            f.join("Versions/A/second"),
        )
        .unwrap();
    });
    let error = check(&linked, "state-hard");
    assert!(error.contains("another name"), "{error}");
}

#[test]
fn a_tarball_of_another_version_has_no_framework_to_take() {
    let scratch = Scratch::new("other");
    let other = tarball(&scratch.0, OLD, |_| {});
    let served = Served(vec![
        (
            LIST.to_owned(),
            line(NEW, &other, 13300, 15800).into_bytes(),
        ),
        (address(NEW), other),
    ]);
    let browser = scratch.0.join("state");
    let error = failure(&served, &browser);
    assert!(error.contains("tar could not extract"), "{error}");
    assert_eq!(names(&browser), ["cef", "lock"]);
}

#[test]
fn a_bad_version_is_passed_over_and_only_two_builds_are_kept() {
    let scratch = Scratch::new("bad");
    let builds: Vec<(&str, Vec<u8>)> = [NEW, OLD, OLDER]
        .into_iter()
        .map(|v| (v, tarball(&scratch.0, v, |_| {})))
        .collect();
    let browser = scratch.0.join("state");
    let serve = |list: &[&str]| {
        let mut served: Files = builds
            .iter()
            .map(|(v, b)| (address(v), b.clone()))
            .collect();
        let text: Vec<String> = builds
            .iter()
            .filter(|(v, _)| list.contains(v))
            .map(|(v, b)| line(v, b, 13300, 15800))
            .collect();
        served.push((LIST.to_owned(), text.join("\n").into_bytes()));
        Served(served)
    };
    // One after another, as the list grows.
    for (listed, fetched) in [(&[OLDER][..], OLDER), (&[OLDER, OLD], OLD)] {
        let report = check_with(&serve(listed), &browser, now(), None).unwrap();
        assert_eq!(report.fetched.as_deref(), Some(fetched));
    }
    fs::write(browser.join("cef/bad"), format!("# never\n{NEW}\n")).unwrap();
    let report = check_with(&serve(&[OLDER, OLD, NEW]), &browser, now(), None).unwrap();
    assert_eq!(report.fetched, None);
    fs::write(browser.join("cef/bad"), "").unwrap();
    let report = check_with(&serve(&[OLDER, OLD, NEW]), &browser, now(), None).unwrap();
    assert_eq!(report.fetched.as_deref(), Some(NEW));
    assert_eq!(names(&browser.join("cef")), [OLD, NEW, "bad"]);
}

#[test]
fn a_newer_major_beyond_osos_api_is_reported() {
    let scratch = Scratch::new("beyond");
    let new = tarball(&scratch.0, NEW, |_| {});
    let later = "160.0.1+gabcdef0+chromium-160.0.9000.1";
    let list = format!(
        "{}\n{}\n",
        line(NEW, &new, 13300, 15800),
        line(later, b"x", 16000, 16000)
    );
    let served = Served(vec![
        (LIST.to_owned(), list.into_bytes()),
        (address(NEW), new),
    ]);
    let report = check_with(&served, &scratch.0.join("state"), now(), None).unwrap();
    assert_eq!(report.fetched.as_deref(), Some(NEW));
    assert_eq!(report.beyond.as_deref(), Some(later));
}

#[test]
fn a_kept_build_behind_a_newer_one_that_fails_is_reported_with_the_failure() {
    let scratch = Scratch::new("behind");
    let new = tarball(&scratch.0, NEW, |_| {});
    let old = tarball(&scratch.0, OLD, |_| {});
    let browser = scratch.0.join("state");
    let only_old = Served(vec![
        (LIST.to_owned(), line(OLD, &old, 13300, 15800).into_bytes()),
        (address(OLD), old.clone()),
    ]);
    let report = check_with(&only_old, &browser, now(), None).unwrap();
    assert_eq!(
        (report.fetched.as_deref(), report.behind),
        (Some(OLD), None)
    );
    let mut broken = new.clone();
    broken[0] ^= 1;
    let list = format!(
        "{}\n{}\n",
        line(OLD, &old, 13300, 15800),
        line(NEW, &new, 13300, 15800)
    );
    let failing = Served(vec![
        (LIST.to_owned(), list.into_bytes()),
        (address(NEW), broken),
    ]);
    let report = check_with(&failing, &browser, now(), None).unwrap();
    assert_eq!(report.kept.as_deref(), Some(OLD));
    // Listed 3 days before `now`.
    assert_eq!(report.behind, Some((NEW.to_owned(), 3)));
    assert!(report.failed.unwrap().contains("SHA-256"));
}

#[test]
fn an_unusable_list_or_a_failed_fetch_says_why() {
    let scratch = Scratch::new("list");
    let browser = scratch.0.join("state");
    let cases: [(Files, &str); 4] = [
        (vec![], "fetching failed"),
        (
            vec![(LIST.to_owned(), b"# nothing\n".to_vec())],
            "names no build",
        ),
        (vec![(LIST.to_owned(), "caf\u{e9}\n".into())], "not ASCII"),
        (
            vec![(LIST.to_owned(), vec![b'#'; (1 << 20) + 1])],
            "larger than expected",
        ),
    ];
    for (served, why) in cases {
        let error = check_with(&Served(served), &browser, now(), None).unwrap_err();
        assert!(error.to_string().contains(why), "{error}");
        assert_eq!(names(&browser), ["cef", "lock"]);
    }
}

#[test]
fn a_leftover_work_directory_is_removed_and_a_fresh_one_kept() {
    let scratch = Scratch::new("leftover");
    let browser = scratch.0.join("state");
    let served = Served(vec![]);
    let _ = check_with(&served, &browser, now(), None);
    let old = browser.join("fetch-0123456789abcdef");
    let other = browser.join("fetch-mine");
    fs::create_dir(&old).unwrap();
    fs::create_dir(&other).unwrap();
    // Not yet old: kept, as another instance may be fetching into it.
    let _ = check_with(&served, &browser, now(), None);
    assert_eq!(
        names(&browser),
        ["cef", "fetch-0123456789abcdef", "fetch-mine", "lock"]
    );
    let later = SystemTime::now() + Duration::from_secs(3 * 3600);
    let _ = check_with(&served, &browser, later, None);
    assert_eq!(names(&browser), ["cef", "fetch-mine", "lock"]);
}

#[test]
fn a_newest_build_that_fails_does_not_hold_back_the_one_before() {
    let scratch = Scratch::new("fallback");
    let new = tarball(&scratch.0, NEW, |_| {});
    let old = tarball(&scratch.0, OLD, |_| {});
    let mut broken = new.clone();
    broken[0] ^= 1;
    let list = format!(
        "{}\n{}\n",
        line(NEW, &new, 13300, 15800),
        line(OLD, &old, 13300, 15800)
    );
    let served = Served(vec![
        (LIST.to_owned(), list.into_bytes()),
        (address(NEW), broken),
        (address(OLD), old),
    ]);
    let browser = scratch.0.join("state");
    let report = check_with(&served, &browser, now(), None).unwrap();
    assert_eq!(report.fetched.as_deref(), Some(OLD));
    let failed = report.failed.unwrap();
    assert!(failed.starts_with(&format!("CEF {NEW}: ")), "{failed}");
    assert!(failed.contains("SHA-256"), "{failed}");
    assert_eq!(report.behind, Some((NEW.to_owned(), 3)));
    // Nothing of the failed build is left.
    assert_eq!(names(&browser), ["cef", "lock"]);
    assert_eq!(names(&browser.join("cef")), [OLD]);
}

/// A stand-in `oso.app` in `dir` that holds CEF `version`, made by `just dist` if `dist`.
fn bundle(dir: &Path, version: &str, dist: bool) -> PathBuf {
    let app = dir.join("apps/oso.app");
    let resources = app.join("Contents/Resources");
    fs::create_dir_all(&resources).unwrap();
    fs::write(resources.join("cef-version"), format!("{version}\n")).unwrap();
    if dist {
        fs::write(resources.join("distribution"), "1\n").unwrap();
    }
    app
}

#[test]
fn a_distribution_only_reads_the_list_and_is_never_asked_to_install() {
    let scratch = Scratch::new("dist");
    let new = tarball(&scratch.0, NEW, |_| {});
    let old = tarball(&scratch.0, OLD, |_| {});
    let list = format!(
        "{}\n{}\n",
        line(NEW, &new, 13300, 15800),
        line(OLD, &old, 13300, 15800)
    );
    let browser = scratch.0.join("state/browser");
    // A build kept pending before, as by an install that was not a distribution.
    let both = Served(vec![
        (LIST.to_owned(), list.clone().into_bytes()),
        (address(NEW), new),
    ]);
    let report = check_with(&both, &browser, now(), None).unwrap();
    assert_eq!(report.fetched.as_deref(), Some(NEW));
    let app = bundle(&scratch.0, OLD, true);
    assert!(is_distribution(&app));
    // Made from a self-built CEF (ADR 0266): the report names its SHA-256.
    let sha = "0123456789abcdef".repeat(4);
    fs::write(
        app.join("Contents/Resources/cef-source"),
        format!("self {sha}\n"),
    )
    .unwrap();
    // Only the list is served: fetching a build would fail, and say so.
    let list_only = Served(vec![(LIST.to_owned(), list.into_bytes())]);
    let report = check_with(&list_only, &browser, now(), Some(&app)).unwrap();
    assert_eq!(
        report,
        Report {
            fetched: None,
            kept: Some(OLD.to_owned()),
            behind: Some((NEW.to_owned(), 3)),
            beyond: None,
            failed: None,
            broken_lines: 0,
            whole_app: true,
            self_built: Some(sha),
            self_not_fetched: None,
            self_expired: None,
            token_days: None,
        }
    );
    assert_eq!(names(&browser.join("cef")), [NEW]);
    // The pending build is never offered to it.
    assert_eq!(waiting(&browser, &app), None);
}

#[test]
fn an_install_that_is_not_a_distribution_fetches_and_is_asked_as_before() {
    let scratch = Scratch::new("not-dist");
    let new = tarball(&scratch.0, NEW, |_| {});
    let served = Served(vec![
        (
            LIST.to_owned(),
            format!("{}\n", line(NEW, &new, 13300, 15800)).into_bytes(),
        ),
        (address(NEW), new),
    ]);
    let browser = scratch.0.join("state/browser");
    let app = bundle(&scratch.0, OLD, false);
    assert!(!is_distribution(&app));
    let report = check_with(&served, &browser, now(), Some(&app)).unwrap();
    assert_eq!(report.fetched.as_deref(), Some(NEW));
    assert!(!report.whole_app);
    // The report goes by the build the bundle holds.
    assert_eq!(report.kept.as_deref(), Some(OLD));
    assert_eq!(waiting(&browser, &app).as_deref(), Some(NEW));
    // A link where the mark goes does not make a distribution.
    symlink("/dev/null", app.join("Contents/Resources/distribution")).unwrap();
    assert!(!is_distribution(&app));
}

#[path = "safety_tests.rs"]
mod safety;
