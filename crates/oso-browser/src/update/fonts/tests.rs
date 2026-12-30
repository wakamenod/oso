//! The tests of a theme's font fetched from a stand-in repository into a scratch folder.
//!
//! Must not depend on: the network, the keychain or the person's fonts folder.

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use oso_platform::keychain::Secret;
use oso_platform::signature;

use super::packages::Font;
use super::*;
use crate::fetching::{Ended, TAR, hex, run};
use crate::update::list::Version;

const REPO: &str = "owner/dists";
const TOKEN: &str = "github_pat_example_0123";
const LOCATION: &str =
    "https://release-assets.githubusercontent.com/github-production-release-asset/7?sig=abc&exp=1";

/// A scratch home: `browser/`, a fonts folder, and the archive the stand-in server has.
pub(super) struct Home {
    root: PathBuf,
    pub(super) browser: PathBuf,
    pub(super) folder: PathBuf,
}

impl Home {
    pub(super) fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "oso-font-{name}-{}-{}",
            std::process::id(),
            crate::fetching::random_name().unwrap()
        ));
        fs::create_dir_all(&root).unwrap();
        let browser = root.join("browser");
        Store::open(&browser).unwrap();
        let folder = root.join("Fonts");
        Self {
            root,
            browser,
            folder,
        }
    }

    pub(super) fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// The names in the fonts folder, sorted.
    pub(super) fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(&self.folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// Whether `browser/` holds no record and no work directory.
    pub(super) fn is_clean(&self) -> bool {
        fs::read_dir(&self.browser).unwrap().all(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            !name.starts_with("font-install") && !name.starts_with("fetch-")
        })
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = remove_tree(&self.root);
    }
}

pub(super) const FILES: [&str; 4] = ["T-Bold.otf", "T-BoldItalic.otf", "T-Italic.otf", "T.otf"];

/// What the stand-in font `file` holds.
pub(super) fn bytes_of(file: &str) -> Vec<u8> {
    file.repeat(1000).into_bytes()
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn sum(path: &Path) -> String {
    hex(&signature::file_sha256(path).unwrap())
}

/// The unpacked package `T` in `home`, and what oso has compiled in about its fonts.
pub(super) fn unpacked(home: &Home) -> (PathBuf, Package) {
    let root = home.path("made/T");
    fs::create_dir_all(root.join("licenses/icons")).unwrap();
    fs::write(root.join("README.txt"), "made of\n").unwrap();
    fs::write(root.join("licenses/OFL.txt"), "the licence\n").unwrap();
    fs::write(root.join("licenses/icons/MIT.txt"), "another\n").unwrap();
    let fonts = FILES.map(|file| {
        let path = root.join(file);
        fs::write(&path, bytes_of(file)).unwrap();
        Font {
            file,
            size: fs::metadata(&path).unwrap().len(),
            sha256: leak(sum(&path)),
        }
    });
    let package = Package {
        family: "T Mono Square",
        folder: "T",
        asset: 77,
        size: 0,
        sha256: "",
        fonts,
    };
    (root, package)
}

/// Packs `home`'s `made/T` as the published archives are.
fn pack(home: &Home, package: &mut Package) -> PathBuf {
    let archive = home.path("t.tar.xz");
    let args: Vec<OsString> = vec![
        "-cJf".into(),
        archive.clone().into(),
        "-C".into(),
        home.path("made").into(),
        "T".into(),
    ];
    let ended = run(
        TAR,
        &args,
        &home.root,
        &home.root,
        1 << 30,
        Duration::from_secs(60),
    );
    assert_eq!(ended, Ok(Ended::Exited(0)));
    package.size = fs::metadata(&archive).unwrap().len();
    package.sha256 = leak(sum(&archive));
    archive
}

/// GitHub as an install sees it.
struct GitHub {
    archive: PathBuf,
    location: &'static str,
    /// Each address asked, and whether the token went with it.
    asked: RefCell<Vec<(String, bool)>>,
}

impl Get for GitHub {
    fn get(
        &self,
        config: &Secret,
        limit: u64,
        _seconds: u32,
        into: &Path,
        headers: &Path,
        grew: &dyn Fn(u64),
    ) -> Result<(), String> {
        let config = std::str::from_utf8(config.expose()).unwrap();
        let address = config
            .lines()
            .find_map(|l| l.strip_prefix("url = \"")?.strip_suffix('"'))
            .unwrap()
            .to_owned();
        let token = config.contains(TOKEN);
        self.asked.borrow_mut().push((address.clone(), token));
        if address == format!("https://api.github.com/repos/{REPO}/releases/assets/77") {
            let answer = format!("HTTP/2 302\r\nLocation: {}\r\n\r\n", self.location);
            fs::write(headers, answer).unwrap();
            fs::write(into, b"").unwrap();
            return Ok(());
        }
        assert_eq!(address, LOCATION);
        fs::write(headers, "HTTP/2 200\r\n\r\n").unwrap();
        let bytes = fs::read(&self.archive).unwrap();
        assert!(bytes.len() as u64 <= limit);
        grew(bytes.len() as u64);
        fs::write(into, bytes).unwrap();
        Ok(())
    }
}

fn item() -> Result<Option<Item>, String> {
    Ok(Some(Item {
        account: REPO.to_owned(),
        secret: Secret::from(TOKEN.as_bytes().to_vec()),
    }))
}

fn install(home: &Home, package: &Package, archive: &Path) -> Result<Installed, FontError> {
    let github = GitHub {
        archive: archive.to_path_buf(),
        location: LOCATION,
        asked: RefCell::default(),
    };
    install_from(&github, &item, &|| false, home, package)
}

fn install_from(
    get: &dyn Get,
    item: &dyn Fn() -> Result<Option<Item>, String>,
    stop: &dyn Fn() -> bool,
    home: &Home,
    package: &Package,
) -> Result<Installed, FontError> {
    let source = Source { get, item, stop };
    fetch_with(
        &source,
        &home.browser,
        &home.folder,
        package,
        SystemTime::now(),
        &|_| {},
    )
}

/// Why an install failed.
fn why(result: Result<Installed, FontError>) -> String {
    result.unwrap_err().to_string()
}

#[test]
fn a_font_is_fetched_checked_and_placed_with_its_licences_kept() {
    let home = Home::new("whole");
    let (_, mut package) = unpacked(&home);
    let archive = pack(&home, &mut package);
    let github = GitHub {
        archive,
        location: LOCATION,
        asked: RefCell::default(),
    };
    let told = RefCell::new(Vec::new());
    let source = Source {
        get: &github,
        item: &item,
        stop: &|| false,
    };
    let done = fetch_with(
        &source,
        &home.browser,
        &home.folder,
        &package,
        SystemTime::now(),
        &|progress| told.borrow_mut().push(progress),
    )
    .unwrap();
    assert_eq!(home.names(), FILES);
    for file in FILES {
        let path = home.folder.join(file);
        assert_eq!(fs::read(&path).unwrap(), bytes_of(file));
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o133, 0, "{mode:o}");
    }
    let mode = fs::metadata(&home.folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700, "a new fonts folder is private");
    assert_eq!(done.texts, home.browser.join("fonts/T"));
    let licence = fs::read_to_string(done.texts.join("licenses/icons/MIT.txt")).unwrap();
    assert_eq!(licence, "another\n");
    // The token went to the API alone.
    let api = format!("https://api.github.com/repos/{REPO}/releases/assets/77");
    assert_eq!(
        *github.asked.borrow(),
        [(api, true), (LOCATION.to_owned(), false)]
    );
    let font = Build::Font("T Mono Square".to_owned());
    let size = package.size;
    let verifying = |step| Progress::Verifying {
        build: font.clone(),
        step,
        of: 2,
    };
    assert_eq!(
        *told.borrow(),
        [
            Progress::Downloading {
                build: font.clone(),
                received: size,
                size
            },
            verifying(1),
            verifying(2)
        ]
    );
    assert!(home.is_clean());
    // Once more: all four are there, so the install changes nothing.
    let archive = home.path("t.tar.xz");
    install(&home, &package, &archive).unwrap();
    assert_eq!(home.names(), FILES);
}

#[test]
fn an_archive_that_differs_is_refused_before_it_is_opened() {
    let home = Home::new("sums");
    let (_, mut package) = unpacked(&home);
    let archive = pack(&home, &mut package);
    let mut bytes = fs::read(&archive).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(&archive, &bytes).unwrap();
    let said = why(install(&home, &package, &archive));
    assert!(said.contains("the archive's SHA-256 is not"), "{said}");
    bytes.pop();
    fs::write(&archive, &bytes).unwrap();
    let said = why(install(&home, &package, &archive));
    assert!(said.contains("the archive holds"), "{said}");
    assert_eq!(home.names(), Vec::<String>::new());
    assert!(home.is_clean());
}

/// Packs what `change` made of the package's directory, and says why the install refuses it.
fn refused(name: &str, change: &dyn Fn(&Path)) -> String {
    let home = Home::new(name);
    let (root, mut package) = unpacked(&home);
    change(&root);
    let archive = pack(&home, &mut package);
    let said = why(install(&home, &package, &archive));
    assert_eq!(home.names(), Vec::<String>::new(), "{name}");
    assert!(home.is_clean(), "{name}");
    said
}

#[test]
fn an_archive_with_anything_but_the_fonts_and_texts_is_refused() {
    let unexpected = "the archive holds something unexpected";
    let link = |to: &'static str, at: &'static str| {
        move |root: &Path| std::os::unix::fs::symlink(to, root.join(at)).unwrap()
    };
    for (name, change) in [
        (
            "script",
            &(|root: &Path| fs::write(root.join("run.sh"), "x").unwrap()) as &dyn Fn(&Path),
        ),
        ("font", &|root| {
            fs::write(root.join("Other.otf"), "x").unwrap()
        }),
        ("link", &link("/etc/hosts", "licenses/hosts.txt")),
        ("links", &link("README.txt", "Other.txt")),
        ("program", &|root| {
            fs::write(root.join("licenses/run.sh"), "x").unwrap();
        }),
        ("named-twice", &|root| {
            fs::hard_link(root.join("README.txt"), root.join("licenses/again.txt")).unwrap();
        }),
    ] {
        let said = refused(name, change);
        assert!(said.contains(unexpected), "{name}: {said}");
    }
    let said = refused("fewer", &|root| {
        fs::remove_file(root.join(FILES[1])).unwrap()
    });
    assert!(said.contains("the four fonts"), "{said}");
    let said = refused("no-licence", &|root| {
        remove_tree(&root.join("licenses")).unwrap();
    });
    assert!(said.contains("README and licences"), "{said}");
    let said = refused("other-bytes", &|root| {
        let mut bytes = bytes_of(FILES[2]);
        bytes[0] ^= 1;
        fs::write(root.join(FILES[2]), bytes).unwrap();
    });
    assert!(said.contains("T-Italic.otf's SHA-256 is not"), "{said}");
    let said = refused("other-size", &|root| {
        fs::write(root.join(FILES[2]), "x").unwrap();
    });
    assert!(said.contains("T-Italic.otf holds 1 bytes"), "{said}");
}

#[test]
fn a_redirect_elsewhere_is_not_followed_and_no_item_fetches_nothing() {
    let home = Home::new("route");
    let (_, mut package) = unpacked(&home);
    let archive = pack(&home, &mut package);
    let github = GitHub {
        archive,
        location: "https://example.com/7?sig=abc",
        asked: RefCell::default(),
    };
    let said = why(install_from(&github, &item, &|| false, &home, &package));
    assert!(said.contains("somewhere other than"), "{said}");
    assert_eq!(github.asked.borrow().len(), 1);
    let none = || Ok(None);
    let said = why(install_from(&github, &none, &|| false, &home, &package));
    assert!(said.contains("the keychain has no item"), "{said}");
    let refusal = || Err("the keychain did not let oso read it".to_owned());
    let said = why(install_from(&github, &refusal, &|| false, &home, &package));
    assert!(said.contains("did not let oso read it"), "{said}");
    assert_eq!(github.asked.borrow().len(), 1);
    assert!(home.is_clean());
}

#[test]
fn a_taken_name_stops_the_install_before_anything_is_fetched() {
    let home = Home::new("taken");
    let (_, mut package) = unpacked(&home);
    let archive = pack(&home, &mut package);
    fs::create_dir(&home.folder).unwrap();
    fs::write(home.folder.join(FILES[3]), "the person's").unwrap();
    let github = GitHub {
        archive,
        location: LOCATION,
        asked: RefCell::default(),
    };
    let said = why(install_from(&github, &item, &|| false, &home, &package));
    assert!(said.contains("T.otf is there already"), "{said}");
    assert_eq!(github.asked.borrow().len(), 0);
    assert_eq!(home.names(), [FILES[3]]);
    let theirs = fs::read_to_string(home.folder.join(FILES[3])).unwrap();
    assert_eq!(theirs, "the person's");
}

#[test]
fn a_stop_says_so_and_leaves_nothing() {
    let home = Home::new("stop");
    let (_, mut package) = unpacked(&home);
    let archive = pack(&home, &mut package);
    let github = GitHub {
        archive,
        location: LOCATION,
        asked: RefCell::default(),
    };
    // Before anything, then before the first copy.
    for calls in [0, 1] {
        stopped_after(calls, &github, &home, &package);
    }
}

/// The person stops an install after `calls` looks at whether to go on.
fn stopped_after(calls: u32, github: &GitHub, home: &Home, package: &Package) {
    let asked = Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > calls
    };
    let ended = install_from(github, &item, &stop, home, package);
    assert!(matches!(ended, Err(FontError::Stopped)), "{ended:?}");
    let left = home.folder.exists().then(|| home.names());
    assert_eq!(left.unwrap_or_default(), Vec::<String>::new());
    assert_eq!(github.asked.borrow().is_empty(), calls == 0);
    assert!(home.is_clean());
}

#[test]
fn another_oso_s_lock_is_respected() {
    let home = Home::new("busy");
    let (_, mut package) = unpacked(&home);
    let archive = pack(&home, &mut package);
    let store = Store::open(&home.browser).unwrap();
    let held = store.lock().unwrap().unwrap();
    let ended = install(&home, &package, &archive);
    assert!(matches!(ended, Err(FontError::Busy)), "{ended:?}");
    drop(held);
    install(&home, &package, &archive).unwrap();
}

#[test]
fn the_packages_are_well_formed() {
    let hex = |sum: &str| sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
    let mut files = Vec::new();
    let mut assets = Vec::new();
    for package in PACKAGES {
        assert!(
            hex(package.sha256) && package.size > 1_000_000,
            "{package:?}"
        );
        assert!(package.installed_size() > package.size);
        assert!(font_package(package.family).is_some_and(|p| p.asset == package.asset));
        assets.push(package.asset);
        for font in &package.fonts {
            assert!(hex(font.sha256) && font.file.starts_with(package.folder));
            files.push(font.file);
        }
    }
    assert_eq!((assets.len(), files.len()), (7, 28));
    files.sort_unstable();
    files.dedup();
    assets.sort_unstable();
    assets.dedup();
    assert_eq!((assets.len(), files.len()), (7, 28));
    assert!(font_package("Menlo").is_none());
    // A font's directory under `browser/` is never taken for a CEF build.
    assert!(Version::parse("fonts").is_none());
}
