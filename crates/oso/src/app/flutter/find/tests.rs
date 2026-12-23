//! Tests of the SDK finder: each place in its order, the project's link and what makes it bad,
//! a worktree's main repository, a pin with no link and an SDK with no Dart SDK, on made-up SDKs
//! in a scratch directory. Nothing is run, and no place of the person's is looked at.
//!
//! Must not depend on: the editor or a server; these look at files only.

use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

type Find = fn(&Places<'_>, &mut Vec<String>) -> Result<Program, String>;

/// A scratch directory with a home, a project and nothing on `PATH`.
struct Scratch {
    dir: PathBuf,
    sdk: Option<String>,
    from: Option<PathBuf>,
    main: Option<PathBuf>,
    cache: Option<OsString>,
    path: Vec<(&'static str, PathBuf)>,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-sdk-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("proj")).unwrap();
        fs::create_dir_all(dir.join("home/fvm/versions")).unwrap();
        for made in ["", "proj", "home", "home/fvm", "home/fvm/versions"] {
            mode(&dir.join(made), 0o755);
        }
        Self {
            dir,
            sdk: None,
            from: None,
            main: None,
            cache: None,
            path: Vec::new(),
        }
    }

    fn at(&self, relative: &str) -> PathBuf {
        self.dir.join(relative)
    }

    /// A Flutter SDK at `relative`, whose Dart program it gives.
    fn flutter(&self, relative: &str) -> PathBuf {
        let sdk = self.at(relative);
        make_dir(&sdk.join("packages/flutter_tools"));
        program(&sdk.join("bin/flutter"));
        program(&sdk.join("bin/dart"));
        program(&sdk.join("bin/cache/dart-sdk/bin/dart"))
    }

    /// The link `directory/.fvm/flutter_sdk` to `target`.
    fn link(&self, directory: &str, target: &Path) {
        let fvm = self.at(directory).join(".fvm");
        make_dir(&fvm);
        symlink(target, fvm.join("flutter_sdk")).unwrap();
    }

    fn find(&self) -> (Result<Program, String>, Vec<String>) {
        self.find_by(dart)
    }

    fn find_by(&self, find: Find) -> (Result<Program, String>, Vec<String>) {
        let mut passed = Vec::new();
        let on_path = |name: &str| {
            let found = self.path.iter().find(|(known, _)| *known == name);
            found.map(|(_, path)| path.clone())
        };
        let root = self.at("proj");
        let found = find(
            &Places {
                sdk: self.sdk.as_deref(),
                from: self.from.as_deref(),
                root: &root,
                main: self.main.as_deref(),
                home: Some(self.at("home")),
                cache: self.cache.clone(),
                on_path: &on_path,
            },
            &mut passed,
        );
        (found, passed)
    }

    /// The program found, with nothing said or passed over.
    fn found(&self) -> PathBuf {
        let (found, passed) = self.find();
        let found = found.unwrap();
        assert_eq!((found.said, passed), (None, Vec::new()));
        found.executable.path().to_owned()
    }

    fn refused(&self) -> String {
        self.find().0.unwrap_err()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// `path` and what leads to it, each only this user's to change whatever the umask.
fn make_dir(path: &Path) {
    if !path.is_dir() {
        make_dir(path.parent().unwrap());
        fs::create_dir(path).unwrap();
        mode(path, 0o755);
    }
}

fn program(path: &Path) -> PathBuf {
    make_dir(path.parent().unwrap());
    fs::write(path, "#!/bin/sh\nexit 1\n").unwrap();
    mode(path, 0o755);
    path.to_owned()
}

/// Every place has an SDK; each is found once those before it have none.
#[test]
fn each_place_is_looked_at_in_its_order() {
    let mut s = Scratch::new("order");
    let named = s.flutter("home/named");
    let linked = s.flutter("home/fvm/versions/1.0.0");
    let on_path = s.flutter("opt/flutter");
    let default = s.flutter("home/fvm/versions/2.0.0");
    let plain = program(&s.at("opt/dart/bin/dart"));
    make_dir(&s.at("opt/dart/lib/core"));
    s.sdk = Some("~/named".into());
    s.link("proj", &s.at("home/fvm/versions/1.0.0"));
    // As an installer links it.
    make_dir(&s.at("bin"));
    symlink(s.at("opt/flutter/bin/flutter"), s.at("bin/flutter")).unwrap();
    symlink(&plain, s.at("bin/dart")).unwrap();
    s.path = vec![("flutter", s.at("bin/flutter")), ("dart", s.at("bin/dart"))];
    symlink(s.at("home/fvm/versions/2.0.0"), s.at("home/fvm/default")).unwrap();

    assert_eq!(s.found(), named);
    s.sdk = None;
    assert_eq!(s.found(), linked);
    fs::remove_dir_all(s.at("proj/.fvm")).unwrap();
    assert_eq!(s.found(), on_path);
    s.path.remove(0);
    assert_eq!(s.found(), plain);
    s.path.clear();
    assert_eq!(s.found(), default);
    fs::remove_file(s.at("home/fvm/default")).unwrap();
    assert!(
        s.refused().starts_with("no Flutter or Dart SDK"),
        "{}",
        s.refused()
    );
}

/// `[flutter] sdk` decides alone: one that is not there is said, and nothing else is tried.
#[test]
fn a_named_sdk_that_is_not_there_gives_none() {
    let mut s = Scratch::new("named");
    s.flutter("home/fvm/versions/1.0.0");
    s.link("proj", &s.at("home/fvm/versions/1.0.0"));
    s.sdk = Some("~/gone".into());
    assert_eq!(s.refused(), "[flutter] sdk: no directory at ~/gone");
}

/// The version manager's directory is `$FVM_CACHE_PATH` when that is set, and not `~/fvm`.
#[test]
fn the_cache_path_replaces_the_one_in_the_home() {
    let mut s = Scratch::new("cache");
    let linked = s.flutter("kept/versions/1.0.0");
    s.link("proj", &s.at("kept/versions/1.0.0"));
    assert!(s.refused().contains("does not lead to an SDK under"));
    s.cache = Some(s.at("kept").into());
    assert_eq!(s.found(), linked);
    s.flutter("home/fvm/versions/1.0.0");
    fs::remove_dir_all(s.at("proj/.fvm")).unwrap();
    s.link("proj", &s.at("home/fvm/versions/1.0.0"));
    assert!(s.refused().contains("does not lead to an SDK under"));
}

/// The nearest link from the file's package up is the one, and never one below the package.
#[test]
fn the_link_is_the_package_s_or_the_nearest_above_it() {
    let mut s = Scratch::new("package");
    let root = s.flutter("home/fvm/versions/1.0.0");
    let package = s.flutter("home/fvm/versions/2.0.0");
    s.link("proj", &s.at("home/fvm/versions/1.0.0"));
    make_dir(&s.at("proj/apps/one/lib/src"));
    fs::write(s.at("proj/apps/one/pubspec.yaml"), "").unwrap();
    s.from = Some(s.at("proj/apps/one/lib/src"));
    // Below the package: not looked at.
    s.link("proj/apps/one/lib", &s.at("nowhere"));
    assert_eq!(s.found(), root);
    s.link("proj/apps/one", &s.at("home/fvm/versions/2.0.0"));
    assert_eq!(s.found(), package);
    // A file outside the root, as through a link, has the root's.
    s.from = Some(s.at("elsewhere"));
    assert_eq!(s.found(), root);
}

/// A link that leads anywhere but under `versions` gives no SDK, though `PATH` has one.
#[test]
fn a_link_that_leads_elsewhere_gives_no_sdk() {
    let mut s = Scratch::new("elsewhere");
    s.flutter("opt/flutter");
    s.path = vec![("flutter", s.at("opt/flutter/bin/flutter"))];
    s.flutter("proj/evil");
    s.flutter("home/fvm/versions-of-mine/1.0.0");
    // A link on the way that leads out of `versions`.
    symlink(s.at("opt/flutter"), s.at("home/fvm/versions/out")).unwrap();
    for target in [
        s.at("opt/flutter"),
        s.at("proj/evil"),
        s.at("home/fvm/versions-of-mine/1.0.0"),
        s.at("home/fvm/versions/out"),
        s.at("home/fvm/versions/../../../proj/evil"),
        s.at("home/fvm/versions"),
    ] {
        s.link("proj", &target);
        let why = s.refused();
        assert!(
            why.contains("proj/.fvm/flutter_sdk is not used: it does not lead to an SDK under"),
            "{}: {why}",
            target.display()
        );
        fs::remove_dir_all(s.at("proj/.fvm")).unwrap();
    }
    s.link("proj", &s.at("home/fvm/versions/gone"));
    assert!(s.refused().ends_with("it leads nowhere"), "{}", s.refused());
}

/// A `versions` in the project is the project's to fill, so nothing in it is used.
#[test]
fn a_versions_directory_in_the_project_is_refused() {
    let mut s = Scratch::new("inside");
    s.flutter("proj/fvm/versions/1.0.0");
    s.link("proj", &s.at("proj/fvm/versions/1.0.0"));
    symlink(s.at("proj/fvm/versions/1.0.0"), s.at("proj/fvm/default")).unwrap();
    s.cache = Some(s.at("proj/fvm").into());
    assert!(
        s.refused().ends_with("proj/fvm is in the project"),
        "{}",
        s.refused()
    );
    // Nor its default.
    fs::remove_dir_all(s.at("proj/.fvm")).unwrap();
    assert!(s.refused().starts_with("no Flutter or Dart SDK"));
}

/// What others can change is refused: the SDK, a directory on the way to it, one a link on the
/// way passes, and the program itself.
#[test]
fn an_sdk_others_can_change_is_refused() {
    let s = Scratch::new("writable");
    let dart = s.flutter("home/fvm/versions/1.0.0");
    s.link("proj", &s.at("home/fvm/versions/1.0.0"));
    for (path, looser) in [
        (s.at("home/fvm/versions/1.0.0"), 0o777),
        (s.at("home/fvm/versions/1.0.0"), 0o775),
        (s.at("home/fvm/versions"), 0o777),
        (s.at("home/fvm"), 0o775),
        (s.at("proj/.fvm"), 0o777),
        (s.at("home/fvm/versions/1.0.0/bin/cache"), 0o777),
        (dart.clone(), 0o777),
    ] {
        mode(&path, looser);
        let why = s.refused();
        assert!(why.contains("others can change what"), "{path:?}: {why}");
        mode(&path, 0o755);
        assert_eq!(s.found(), dart);
    }
    // Through a directory of links that others can change.
    make_dir(&s.at("links"));
    symlink(s.at("home/fvm/versions/1.0.0"), s.at("links/sdk")).unwrap();
    fs::remove_dir_all(s.at("proj/.fvm")).unwrap();
    s.link("proj", &s.at("links/sdk"));
    assert_eq!(s.found(), dart);
    mode(&s.at("links"), 0o777);
    assert!(s.refused().contains("others can change what it leads to"));
}

/// Another user's is refused: root's, as no test can make a third user's. `judge` is asked
/// itself, as no `versions` of a test's can hold one.
#[test]
fn what_another_user_owns_is_refused() {
    let hosts = Path::new("/etc/hosts");
    if privacy::is_this_users(&fs::metadata(hosts).unwrap()) {
        return; // Run as root.
    }
    assert_eq!(
        judge(hosts, "it").unwrap_err(),
        "another user owns what it leads to"
    );
}

/// A worktree with no link has the main repository's, at the same place; its own comes first.
#[test]
fn a_worktree_has_its_main_repository_s_link() {
    let mut s = Scratch::new("worktree");
    let main = s.flutter("home/fvm/versions/1.0.0");
    let own = s.flutter("home/fvm/versions/2.0.0");
    make_dir(&s.at("proj/app/lib"));
    fs::write(s.at("proj/app/pubspec.yaml"), "").unwrap();
    s.from = Some(s.at("proj/app/lib"));
    s.link("main/app", &s.at("home/fvm/versions/1.0.0"));
    assert!(s.refused().starts_with("no Flutter or Dart SDK"));
    s.main = Some(s.at("main"));
    assert_eq!(s.found(), main);
    s.link("proj", &s.at("home/fvm/versions/2.0.0"));
    assert_eq!(s.found(), own);
}

/// A pin is seen by its name alone: with no link it is said, with what is used until there is one.
#[test]
fn a_pin_with_no_link_says_to_make_one() {
    let mut s = Scratch::new("pin");
    let on_path = s.flutter("opt/flutter");
    for pin in ["proj/.fvmrc", "proj/.fvm/fvm_config.json"] {
        make_dir(s.at(pin).parent().unwrap());
        // Not even readable.
        fs::write(s.at(pin), "").unwrap();
        mode(&s.at(pin), 0o000);
        s.path.clear();
        let why = s.refused();
        assert!(
            why.starts_with("no .fvm/flutter_sdk: run fvm use in a terminal; no Flutter"),
            "{why}"
        );
        s.path = vec![("flutter", s.at("opt/flutter/bin/flutter"))];
        let found = s.find().0.unwrap();
        assert_eq!(found.executable.path(), on_path);
        assert_eq!(
            found.said.unwrap(),
            format!(
                "no .fvm/flutter_sdk: run fvm use in a terminal; until then, the SDK is {}",
                s.at("opt/flutter").display()
            )
        );
        fs::remove_file(s.at(pin)).unwrap();
    }
}

/// An SDK whose `flutter` never ran has no Dart SDK: its `bin/dart`, which would download one,
/// is not used, and no other SDK is either.
#[test]
fn an_sdk_with_no_dart_sdk_says_to_run_flutter_once() {
    let mut s = Scratch::new("no-dart");
    s.flutter("opt/flutter");
    s.path = vec![("flutter", s.at("opt/flutter/bin/flutter"))];
    s.flutter("home/fvm/versions/1.0.0");
    s.link("proj", &s.at("home/fvm/versions/1.0.0"));
    let new = s.at("home/fvm/versions/1.0.0");
    fs::remove_dir_all(new.join("bin/cache")).unwrap();
    assert!(
        s.refused().ends_with(&format!(
            "no Dart SDK in {} yet: run its flutter once in a terminal",
            new.display()
        )),
        "{}",
        s.refused()
    );
    // `dart` on `PATH` that is a Flutter SDK's script is that SDK's, never run itself.
    fs::remove_dir_all(s.at("proj/.fvm")).unwrap();
    s.path = vec![("dart", new.join("bin/dart"))];
    assert!(s.refused().starts_with("no Dart SDK in"), "{}", s.refused());
}

/// A version manager's script on `PATH` is in no SDK: it is passed over, and why is said.
#[test]
fn a_script_on_path_in_no_sdk_is_passed_over() {
    let mut s = Scratch::new("shim");
    let default = s.flutter("home/fvm/versions/1.0.0");
    symlink(s.at("home/fvm/versions/1.0.0"), s.at("home/fvm/default")).unwrap();
    s.path = vec![
        ("flutter", program(&s.at("shims/bin/flutter"))),
        ("dart", program(&s.at("shims/bin/dart"))),
    ];
    let (found, passed) = s.find();
    assert_eq!(found.unwrap().executable.path(), default);
    assert_eq!(passed.len(), 2, "{passed:?}");
    assert!(passed[0].ends_with("shims/bin/flutter is not used: it is in no Flutter or Dart SDK"));
}

/// `flutter` is the SDK's own script by the same places and the link's same checks, with the SDK
/// it is in.
#[test]
fn flutter_is_found_as_the_dart_is() {
    let mut s = Scratch::new("flutter");
    s.flutter("home/fvm/versions/1.0.0");
    let sdk = s.at("home/fvm/versions/1.0.0");
    s.link("proj", &sdk);
    let found = s.find_by(flutter).0.unwrap();
    assert_eq!(found.executable.path(), sdk.join("bin/flutter"));
    assert_eq!(found.sdk, sdk);
    // It needs no Dart SDK yet: the person's command may fetch it.
    fs::remove_dir_all(sdk.join("bin/cache")).unwrap();
    assert!(s.find_by(flutter).0.is_ok());
    mode(&sdk.join("bin/flutter"), 0o775);
    let refused = s.find_by(flutter).0.unwrap_err();
    assert!(
        refused.contains("others can change what its flutter leads to"),
        "{refused}"
    );
    fs::remove_dir_all(s.at("proj/.fvm")).unwrap();
    // A plain Dart SDK has none.
    let plain = program(&s.at("opt/dart/bin/dart"));
    make_dir(&s.at("opt/dart/lib/core"));
    s.path = vec![("dart", plain)];
    let refused = s.find_by(flutter).0.unwrap_err();
    assert!(refused.starts_with("no flutter in "), "{refused}");
}

#[test]
fn a_file_s_package_is_the_nearest_one_up_to_the_root() {
    let s = Scratch::new("own-package");
    let root = s.at("proj");
    make_dir(&root.join("packages/app/lib/src"));
    let package = |from: &str| package(&root.join(from), &root);
    assert_eq!(package("packages/app/lib/src"), None);
    // One above the root is not the project's.
    fs::write(s.at("pubspec.yaml"), "").unwrap();
    assert_eq!(package("packages/app/lib/src"), None);
    fs::write(root.join("pubspec.yaml"), "").unwrap();
    assert_eq!(package("packages/app/lib/src"), Some(PathBuf::new()));
    fs::write(root.join("packages/app/pubspec.yaml"), "").unwrap();
    assert_eq!(package("packages/app/lib/src"), Some("packages/app".into()));
    assert_eq!(package("packages"), Some(PathBuf::new()));
    assert_eq!(super::package(&s.at("home"), &root), None);
}
