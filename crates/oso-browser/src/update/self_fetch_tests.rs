//! The tests of a dev install's check for the self-built CEF (ADR 0271), with stand-ins for
//! curl, GitHub and the keychain item, and tarballs made here with `/usr/bin/tar`.
//!
//! Must not depend on: the network or the person's keychain.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};

use oso_platform::keychain::{Item, Secret};

use super::Private;
use crate::update::repository::Get;
use crate::update::self_list::{self, SelfLine};
use crate::update::tests::{Files, Scratch, Served, address, line, now, self_line, tarball};
use crate::update::{LIST, Report, check_private};

const CDN: &str = "158.0.9+gabcdef0+chromium-158.0.8127.99";
const SELF: &str = "160.0.2+g958fac9+chromium-160.0.8195.7";
const REPO: &str = "owner/dists";
const TOKEN: &str = "github_pat_example_0123";
const INDEX: &str = "https://api.github.com/repos/owner/dists/contents/cef-self.txt";
const ASSET: &str = "https://api.github.com/repos/owner/dists/releases/assets/555";
const LOCATION: &str =
    "https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=abc&exp=1";

/// GitHub as the check sees it: the index's answer, and the tarball the asset leads to.
struct GitHub {
    index_headers: String,
    index: String,
    tarball: Vec<u8>,
    /// Each address asked, and whether the token went with it.
    asked: RefCell<Vec<(String, bool)>>,
}

impl GitHub {
    fn new(index: String, tarball: Vec<u8>) -> Self {
        Self {
            index_headers: "HTTP/2 200\r\n\r\n".to_owned(),
            index,
            tarball,
            asked: RefCell::new(Vec::new()),
        }
    }

    fn addresses(&self) -> Vec<(String, bool)> {
        self.asked.borrow().clone()
    }
}

impl Get for GitHub {
    fn get(
        &self,
        config: &Secret,
        limit: u64,
        _: u32,
        into: &Path,
        headers: &Path,
        _: &dyn Fn(u64),
    ) -> Result<(), String> {
        let config = std::str::from_utf8(config.expose()).unwrap();
        let address = config
            .lines()
            .find_map(|l| l.strip_prefix("url = \"")?.strip_suffix('"'))
            .unwrap()
            .to_owned();
        let token = config.contains(&format!("Authorization: Bearer {TOKEN}"));
        self.asked.borrow_mut().push((address.clone(), token));
        let (head, body): (&str, &[u8]) = match address.as_str() {
            INDEX => (&self.index_headers, self.index.as_bytes()),
            ASSET => (&format!("HTTP/2 302\r\nLocation: {LOCATION}\r\n\r\n"), b""),
            LOCATION => ("HTTP/2 200\r\n\r\n", &self.tarball),
            _ => return Err(format!("no such address {address}")),
        };
        fs::write(headers, head).unwrap();
        if !head.starts_with("HTTP/2 200") && !head.starts_with("HTTP/2 302") {
            return Err("the server answered with an error (curl 22)".to_owned());
        }
        if body.len() as u64 > limit {
            return Err("it was larger than expected".to_owned());
        }
        fs::write(into, body).unwrap();
        Ok(())
    }
}

/// A build of the CDN at [`CDN`] and the self-built one at [`SELF`], made in `dir`.
struct Builds {
    cdn: Vec<u8>,
    own: Vec<u8>,
}

impl Builds {
    fn new(dir: &Path) -> Self {
        Self {
            cdn: tarball(dir, CDN, |_| {}),
            own: tarball(dir, SELF, |_| {}),
        }
    }

    /// The CDN's list, naming [`CDN`], and its tarball served.
    fn served(&self) -> Served {
        let list = format!("{}\n", line(CDN, &self.cdn, 13300, 15800));
        let files: Files = vec![
            (LIST.to_owned(), list.into_bytes()),
            (address(CDN), self.cdn.clone()),
        ];
        Served(files)
    }

    /// The compiled lines: [`SELF`], last fetched on `expires`.
    fn lines(&self, expires: &str) -> Vec<SelfLine> {
        self_list::parse(&self_line(SELF, &self.own, expires)).unwrap()
    }

    /// `cef-self.txt` naming [`SELF`] as asset 555.
    fn index(&self) -> String {
        let sha = self_line(SELF, &self.own, "2026-12-20")
            .split(' ')
            .nth(6)
            .unwrap()
            .to_owned();
        format!(
            "oso-cef-self 1\nself {SELF} {} {sha} 555 2026-11-26\n",
            self.own.len()
        )
    }
}

/// The keychain item, as a stand-in that counts its reads.
struct Keychain {
    has: bool,
    reads: Cell<u32>,
}

impl Keychain {
    fn new(has: bool) -> Self {
        Self {
            has,
            reads: Cell::new(0),
        }
    }

    fn read(&self) -> Result<Option<Item>, String> {
        self.reads.set(self.reads.get() + 1);
        Ok(self.has.then(|| Item {
            account: REPO.to_owned(),
            secret: Secret::from(TOKEN.as_bytes().to_vec()),
        }))
    }
}

/// A check of `browser` with `served`, `github` and `keychain`, as `may_read` and `asked` say.
fn check(
    served: &Served,
    github: &GitHub,
    keychain: &Keychain,
    lines: &[SelfLine],
    (may_read, asked): (bool, bool),
    browser: &Path,
    app: Option<&Path>,
) -> Report {
    let item = || keychain.read();
    let private = Private {
        lines,
        get: github,
        item: &item,
        may_read,
        asked,
    };
    check_private(served, &private, browser, now(), app, &|_| {}).unwrap()
}

fn browser(scratch: &Scratch) -> PathBuf {
    scratch.0.join("state/browser")
}

#[test]
fn a_self_built_build_newer_than_the_cdn_s_is_fetched_from_the_private_repository() {
    let scratch = Scratch::new("self-fetch");
    let builds = Builds::new(&scratch.0);
    let github = GitHub::new(builds.index(), builds.own.clone());
    let keychain = Keychain::new(true);
    let lines = builds.lines("2026-12-20");
    let browser = browser(&scratch);
    let report = check(
        &builds.served(),
        &github,
        &keychain,
        &lines,
        (true, false),
        &browser,
        None,
    );
    assert_eq!(report.fetched.as_deref(), Some(SELF));
    assert_eq!(report.kept.as_deref(), Some(SELF));
    assert_eq!(
        (report.failed, report.self_not_fetched, report.behind),
        (None, None, None)
    );
    // The token went to the API alone; the CDN's build was not fetched.
    assert_eq!(
        github.addresses(),
        [
            (INDEX.to_owned(), true),
            (ASSET.to_owned(), true),
            (LOCATION.to_owned(), false)
        ]
    );
    let kept = browser.join("cef").join(SELF);
    assert_eq!(fs::read_to_string(kept.join("origin")).unwrap(), "self\n");
    assert_eq!(
        fs::read_to_string(kept.join("entry")).unwrap(),
        format!("{}\n", lines[0].line)
    );
    assert!(!browser.join("cef").join(CDN).exists());
    // With nothing newer, the next check reads no token.
    let again = check(
        &builds.served(),
        &github,
        &keychain,
        &lines,
        (true, false),
        &browser,
        None,
    );
    assert_eq!((again.fetched, keychain.reads.get()), (None, 1));
}

#[test]
fn a_daily_check_reads_the_token_only_when_it_may_and_says_why_not() {
    let scratch = Scratch::new("self-may");
    let builds = Builds::new(&scratch.0);
    let github = GitHub::new(builds.index(), builds.own.clone());
    let lines = builds.lines("2026-12-20");
    // Not signed with a Developer ID: no read, said, and the CDN's build fetched.
    let keychain = Keychain::new(true);
    let report = check(
        &builds.served(),
        &github,
        &keychain,
        &lines,
        (false, false),
        &browser(&scratch),
        None,
    );
    assert_eq!(keychain.reads.get(), 0);
    assert!(github.addresses().is_empty());
    assert!(
        report
            .self_not_fetched
            .unwrap()
            .contains("browser-update-check fetches it")
    );
    assert_eq!(report.fetched.as_deref(), Some(CDN));
    assert_eq!(
        report.behind.map(|(newest, _)| newest).as_deref(),
        Some(SELF)
    );

    // No item: said only when asked.
    for asked in [false, true] {
        let scratch = Scratch::new("self-none");
        let keychain = Keychain::new(false);
        let report = check(
            &builds.served(),
            &github,
            &keychain,
            &lines,
            (true, asked),
            &browser(&scratch),
            None,
        );
        assert_eq!(keychain.reads.get(), 1);
        assert_eq!(report.fetched.as_deref(), Some(CDN));
        assert_eq!(
            report
                .self_not_fetched
                .is_some_and(|why| why.contains("dist-install.sh token")),
            asked
        );
    }
}

#[test]
fn a_refused_token_a_missing_or_disagreeing_index_leaves_the_cdn_path() {
    let builds = Builds::new(&Scratch::new("self-refused").0);
    let lines = builds.lines("2026-12-20");
    let other_size = builds.index().replace(
        &format!(" {} ", builds.own.len()),
        &format!(" {} ", builds.own.len() + 1),
    );
    let cases = [
        (
            "HTTP/2 401\r\n\r\n",
            builds.index(),
            "GitHub refused the token",
        ),
        (
            "HTTP/2 404\r\n\r\n",
            builds.index(),
            "GitHub has no cef-self.txt",
        ),
        (
            "HTTP/2 200\r\n\r\n",
            "oso-cef-self 1\n".to_owned(),
            "is not published",
        ),
        (
            "HTTP/2 200\r\n\r\n",
            other_size,
            "is not the line compiled into oso",
        ),
        (
            "HTTP/2 200\r\n\r\n",
            "oso-cef-self 2\n".to_owned(),
            "does not begin with",
        ),
    ];
    for (head, index, why) in cases {
        let scratch = Scratch::new("self-refused");
        let mut github = GitHub::new(index, builds.own.clone());
        github.index_headers = head.to_owned();
        let report = check(
            &builds.served(),
            &github,
            &Keychain::new(true),
            &lines,
            (true, false),
            &browser(&scratch),
            None,
        );
        let said = report.self_not_fetched.unwrap();
        assert!(said.starts_with(&format!("CEF {SELF}, built by oso's maintainers")));
        assert!(said.contains(why), "{said}");
        assert_eq!(report.fetched.as_deref(), Some(CDN), "{why}");
        assert!(!browser(&scratch).join("cef").join(SELF).exists());
    }
}

#[test]
fn a_tarball_not_the_compiled_line_s_is_refused_and_the_cdn_s_fetched() {
    let scratch = Scratch::new("self-tampered");
    let builds = Builds::new(&scratch.0);
    let mut tampered = builds.own.clone();
    *tampered.last_mut().unwrap() ^= 1;
    let github = GitHub::new(builds.index(), tampered);
    let report = check(
        &builds.served(),
        &github,
        &Keychain::new(true),
        &builds.lines("2026-12-20"),
        (true, false),
        &browser(&scratch),
        None,
    );
    let failed = report.failed.unwrap();
    assert!(
        failed.contains("the tarball's SHA-256 is not the compiled line's"),
        "{failed}"
    );
    assert_eq!(report.fetched.as_deref(), Some(CDN));
    assert!(!browser(&scratch).join("cef").join(SELF).exists());
}

#[test]
fn an_expired_line_or_a_cdn_build_as_new_is_not_fetched_and_reads_no_token() {
    let scratch = Scratch::new("self-expired");
    let builds = Builds::new(&scratch.0);
    let github = GitHub::new(builds.index(), builds.own.clone());
    let keychain = Keychain::new(true);
    // now() is 2026-11-28.
    let report = check(
        &builds.served(),
        &github,
        &keychain,
        &builds.lines("2026-11-27"),
        (true, true),
        &browser(&scratch),
        None,
    );
    assert_eq!((keychain.reads.get(), report.behind), (0, None));
    assert_eq!(report.fetched.as_deref(), Some(CDN));

    // The CDN has the same version: its build wins.
    let scratch = Scratch::new("self-tie");
    let cdn_self = tarball(&scratch.0, SELF, |f| fs::write(f.join("cdn"), "").unwrap());
    let list = format!("{}\n", line(SELF, &cdn_self, 13300, 15800));
    let served = Served(vec![
        (LIST.to_owned(), list.into_bytes()),
        (address(SELF), cdn_self),
    ]);
    let report = check(
        &served,
        &github,
        &keychain,
        &builds.lines("2026-12-20"),
        (true, true),
        &browser(&scratch),
        None,
    );
    assert_eq!(keychain.reads.get(), 0);
    assert_eq!(report.fetched.as_deref(), Some(SELF));
    assert!(
        !browser(&scratch)
            .join("cef")
            .join(SELF)
            .join("origin")
            .exists()
    );
}

#[test]
fn a_kept_self_built_build_no_compiled_line_gives_is_replaced() {
    let scratch = Scratch::new("self-renewed");
    let builds = Builds::new(&scratch.0);
    let browser = browser(&scratch);
    let github = GitHub::new(builds.index(), builds.own.clone());
    let lines = builds.lines("2026-12-20");
    let first = check(
        &builds.served(),
        &github,
        &Keychain::new(true),
        &lines,
        (true, false),
        &browser,
        None,
    );
    assert_eq!(first.fetched.as_deref(), Some(SELF));
    // A rebuild from a commit whose line was renewed: another tarball of the same version.
    let renewed = tarball(&scratch.0.join("renewed"), SELF, |f| {
        fs::write(f.join("renewed"), "").unwrap();
    });
    let renewed_lines = self_list::parse(&self_line(SELF, &renewed, "2026-12-24")).unwrap();
    let sha = &renewed_lines[0].sha256;
    let index = format!(
        "oso-cef-self 1\nself {SELF} {} {sha} 555 2026-11-27\n",
        renewed.len()
    );
    let github = GitHub::new(index, renewed.clone());
    let report = check(
        &builds.served(),
        &github,
        &Keychain::new(true),
        &renewed_lines,
        (true, false),
        &browser,
        None,
    );
    assert_eq!(report.fetched.as_deref(), Some(SELF));
    let kept = browser.join("cef").join(SELF);
    let name = format!("cef_binary_{SELF}_macosarm64_minimal.tar.bz2");
    assert_eq!(fs::read(kept.join(name)).unwrap(), renewed);
    // A commit with no line for it: the kept build goes, and the CDN's is newest.
    let report = check(
        &builds.served(),
        &github,
        &Keychain::new(true),
        &[],
        (true, false),
        &browser,
        None,
    );
    assert!(!kept.exists());
    assert_eq!(report.kept.as_deref(), Some(CDN));
}

#[test]
fn an_expired_line_for_the_build_held_keeps_it_and_says_so() {
    let scratch = Scratch::new("self-held");
    let builds = Builds::new(&scratch.0);
    let lines = builds.lines("2026-11-26");
    let app = scratch.0.join("apps/oso.app");
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(
        app.join("Contents/Resources/cef-version"),
        format!("{SELF}\n"),
    )
    .unwrap();
    fs::write(
        app.join("Contents/Resources/cef-source"),
        format!("self {}\n", lines[0].sha256),
    )
    .unwrap();
    let github = GitHub::new(builds.index(), builds.own.clone());
    let report = check(
        &builds.served(),
        &github,
        &Keychain::new(true),
        &lines,
        (true, false),
        &browser(&scratch),
        Some(&app),
    );
    assert_eq!(report.self_expired, Some((SELF.to_owned(), 2)));
    assert_eq!(report.kept.as_deref(), Some(SELF));
    assert_eq!(report.behind, None);
}

#[test]
fn the_token_s_last_days_are_said() {
    let scratch = Scratch::new("self-days");
    let builds = Builds::new(&scratch.0);
    let mut github = GitHub::new(builds.index(), builds.own.clone());
    github.index_headers =
        "HTTP/2 200\r\ngithub-authentication-token-expiration: 2026-12-08 08:00:00 UTC\r\n\r\n"
            .to_owned();
    let report = check(
        &builds.served(),
        &github,
        &Keychain::new(true),
        &builds.lines("2026-12-20"),
        (true, false),
        &browser(&scratch),
        None,
    );
    assert_eq!(report.token_days, Some(10));
    assert_eq!(report.fetched.as_deref(), Some(SELF));
}
