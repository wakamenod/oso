//! Finding the Flutter or Dart SDK of a file's package (ADR 0343, Which SDK), and the package
//! itself, on the thread that
//! starts a program of it, after the trust check: `[flutter] sdk`; then the link the version
//! manager makes at `.fvm/flutter_sdk`, in the package's directory or one above it up to the
//! root, or at the same place in a worktree's main repository; then the SDK that `flutter` or
//! `dart` on `PATH` is in; then the version manager's default. The first there decides, and one
//! that cannot be used gives no SDK, with why.
//!
//! Must not depend on: the UI thread or the editor; this follows links and reads metadata, and
//! runs nothing and reads no file's contents.
//!
//! The link is in the project and leads outside it, so it counts only when it leads to a
//! directory under the version manager's `versions`, this user's, that no one else can change,
//! nor anything on the way to it (ADR 0108's check). The version manager is never run, and what
//! version the project asks for is never read.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use oso_platform::privacy::{self, Writers};
use oso_platform::process::Executable;

use crate::config::expand;

/// The version manager's link to the project's SDK.
const LINK: &str = ".fvm/flutter_sdk";
/// The files that say the project asks for a version, looked at by name only.
const PINS: [&str; 2] = [".fvmrc", ".fvm/fvm_config.json"];
/// What is said of a pin with no link.
const NO_LINK: &str = "no .fvm/flutter_sdk: run fvm use in a terminal";
/// The Dart SDK inside a Flutter SDK, whose program is the real one and downloads nothing.
const DART_SDK: &str = "bin/cache/dart-sdk";

/// Where an SDK is looked for.
pub(in crate::app) struct Places<'a> {
    /// `[flutter] sdk`, as written.
    pub(in crate::app) sdk: Option<&'a str>,
    /// The directory of the file visited.
    pub(in crate::app) from: Option<&'a Path>,
    pub(in crate::app) root: &'a Path,
    /// The main repository of the worktree at `root`, once checked and trusted.
    pub(in crate::app) main: Option<&'a Path>,
    pub(in crate::app) home: Option<PathBuf>,
    /// `$FVM_CACHE_PATH`.
    pub(in crate::app) cache: Option<OsString>,
    /// A program on `PATH`, the project and the current directory left out.
    pub(in crate::app) on_path: &'a dyn Fn(&str) -> Option<PathBuf>,
}

/// The program found, the SDK it is in, and what the person is told of how, if anything.
#[derive(Debug)]
pub(in crate::app) struct Program {
    pub(in crate::app) executable: Executable,
    pub(in crate::app) sdk: PathBuf,
    pub(in crate::app) said: Option<String>,
}

/// An SDK, by its directory.
#[derive(Debug, PartialEq, Eq)]
enum Sdk {
    Flutter(PathBuf),
    /// A plain Dart SDK, with no Flutter.
    Dart(PathBuf),
}

impl Sdk {
    fn directory(&self) -> &Path {
        match self {
            Self::Flutter(directory) | Self::Dart(directory) => directory,
        }
    }

    /// Its own Dart program, never a Flutter SDK's `bin/dart`, a script that downloads the real
    /// one when it is not there.
    fn dart(&self) -> Result<PathBuf, String> {
        let program = match self {
            Self::Flutter(directory) => directory.join(DART_SDK),
            Self::Dart(directory) => directory.clone(),
        }
        .join("bin")
        .join(if cfg!(windows) { "dart.exe" } else { "dart" });
        if fs::metadata(&program).is_ok_and(|metadata| metadata.is_file()) {
            return Ok(program);
        }
        Err(format!(
            "no Dart SDK in {} yet: run its flutter once in a terminal",
            self.directory().display()
        ))
    }

    /// Its `flutter`, a script, which downloads the SDK's own Dart when it is not there: only the
    /// person's command runs it.
    fn flutter(&self) -> Result<PathBuf, String> {
        let program = self.directory().join("bin/flutter");
        let is_file = || fs::metadata(&program).is_ok_and(|metadata| metadata.is_file());
        if matches!(self, Self::Flutter(_)) && is_file() {
            return Ok(program);
        }
        Err(format!("no flutter in {}", self.directory().display()))
    }
}

/// Which program of an SDK is wanted.
type Wanted = fn(&Sdk) -> Result<PathBuf, String>;

/// The Dart program of the SDK `places` lead to, or why there is none, for a person. What was
/// passed over on the way says why in `passed`.
pub(in crate::app) fn dart(
    places: &Places<'_>,
    passed: &mut Vec<String>,
) -> Result<Program, String> {
    program(places, passed, Sdk::dart)
}

/// The `flutter` of the SDK `places` lead to, as [`dart`] finds its Dart program.
pub(in crate::app) fn flutter(
    places: &Places<'_>,
    passed: &mut Vec<String>,
) -> Result<Program, String> {
    program(places, passed, Sdk::flutter)
}

/// The directory of the package that a file in `from` is in, under `root`: the nearest one with a
/// `pubspec.yaml`, if there is one.
pub(in crate::app) fn package(from: &Path, root: &Path) -> Option<PathBuf> {
    let inside = from.strip_prefix(root).ok()?;
    (inside.ancestors())
        .find(|directory| is_package(&root.join(directory)))
        .map(Path::to_owned)
}

fn is_package(directory: &Path) -> bool {
    fs::symlink_metadata(directory.join("pubspec.yaml")).is_ok()
}

fn program(
    places: &Places<'_>,
    passed: &mut Vec<String>,
    wanted: Wanted,
) -> Result<Program, String> {
    let found = |sdk: &Sdk, program: PathBuf, said| {
        Ok(Program {
            executable: Executable::absolute(program).map_err(|error| error.to_string())?,
            sdk: sdk.directory().to_owned(),
            said,
        })
    };
    if let Some(written) = places.sdk {
        let sdk = expand(written, places.home.as_deref())
            .filter(|directory| directory.is_dir())
            .ok_or_else(|| format!("[flutter] sdk: no directory at {written}"))?;
        let sdk = Sdk::Flutter(sdk);
        return found(&sdk, wanted(&sdk)?, None);
    }
    let above = above(places);
    if let Some(link) = link(places, &above) {
        if cfg!(unix) {
            let (sdk, program) = linked(&link, places, wanted)
                .map_err(|why| format!("{} is not used: {why}", link.display()))?;
            return found(&sdk, program, None);
        }
        // No owner or access list is read on Windows (ADR 0138, Windows).
        passed.push(format!(
            "{} is not used: a link in the project is not followed on this system yet",
            link.display()
        ));
    }
    let pinned = cfg!(unix)
        && above.iter().any(|directory| {
            PINS.iter()
                .any(|pin| fs::symlink_metadata(places.root.join(directory).join(pin)).is_ok())
        });
    let Some(sdk) = on_path(places, passed).or_else(|| default(places)) else {
        let nowhere = "no Flutter or Dart SDK (looked for .fvm/flutter_sdk, flutter and dart on \
                       PATH, and fvm's default); [flutter] sdk names one";
        return Err(if pinned {
            format!("{NO_LINK}; {nowhere}")
        } else {
            nowhere.into()
        });
    };
    let said = pinned.then(|| {
        format!(
            "{NO_LINK}; until then, the SDK is {}",
            sdk.directory().display()
        )
    });
    found(&sdk, wanted(&sdk)?, said)
}

/// The directories an SDK's link may be in, from the root: the package's, the nearest one with a
/// `pubspec.yaml` at the file's or above it, then each above that, and the root last. Only the
/// root for a file in no package.
fn above(places: &Places<'_>) -> Vec<PathBuf> {
    let from = (places.from)
        .and_then(|from| from.strip_prefix(places.root).ok())
        .unwrap_or(Path::new(""));
    let mut above: Vec<PathBuf> = from
        .ancestors()
        .skip_while(|directory| !is_package(&places.root.join(directory)))
        .map(Path::to_owned)
        .collect();
    if above.is_empty() {
        above.push(PathBuf::new());
    }
    above
}

/// The first link there, wherever it leads: in the project, then at the same places in the main
/// repository, as the link is not committed.
fn link(places: &Places<'_>, above: &[PathBuf]) -> Option<PathBuf> {
    std::iter::once(places.root)
        .chain(places.main)
        .flat_map(|base| above.iter().map(move |directory| base.join(directory)))
        .map(|directory| directory.join(LINK))
        .find(|link| fs::symlink_metadata(link).is_ok())
}

/// The SDK `link` leads to and the program wanted of it, if both may be used; else why not, for a
/// person.
fn linked(link: &Path, places: &Places<'_>, wanted: Wanted) -> Result<(Sdk, PathBuf), String> {
    let versions = cache(places)?.join("versions");
    let elsewhere = || {
        format!(
            "it does not lead to an SDK under {}; [flutter] sdk names one kept elsewhere",
            versions.display()
        )
    };
    let target = fs::canonicalize(link).map_err(|_| "it leads nowhere".to_owned())?;
    let real = fs::canonicalize(&versions).map_err(|_| elsewhere())?;
    if target == real || !target.starts_with(&real) {
        return Err(elsewhere());
    }
    // Through the links, so that each directory on the way is judged.
    let directory = judge(link, "it")?;
    if !directory.is_dir() {
        return Err("it does not lead to a directory".into());
    }
    let sdk = Sdk::Flutter(target);
    let program = wanted(&sdk)?;
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    if !judge(&program, &format!("its {name}"))?.is_file() {
        return Err(format!("its {name} is not a regular file"));
    }
    Ok((sdk, program))
}

/// The metadata of what is at `path`, links followed, if it is this user's and no one else can
/// change it or the way to it; else why not, of `what`.
fn judge(path: &Path, what: &str) -> Result<fs::Metadata, String> {
    let judged = privacy::who_can_change(path).map_err(|_| format!("{what} cannot be read"))?;
    if !privacy::is_this_users(&judged.metadata) {
        return Err(format!("another user owns what {what} leads to"));
    }
    if judged.file != Writers::Nobody || judged.way != Writers::Nobody {
        return Err(format!(
            "others can change what {what} leads to, or the way to it"
        ));
    }
    Ok(judged.metadata)
}

/// The version manager's directory: `$FVM_CACHE_PATH`, else `~/fvm`, never one in the project.
fn cache(places: &Places<'_>) -> Result<PathBuf, String> {
    let cache = (places.cache.as_ref())
        .map(PathBuf::from)
        .filter(|cache| cache.is_absolute())
        .or_else(|| places.home.as_ref().map(|home| home.join("fvm")))
        .ok_or_else(|| "there is no home directory to find ~/fvm in".to_owned())?;
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let within = std::iter::once(places.root)
        .chain(places.main)
        .any(|base| real(&cache).starts_with(real(base)));
    if within {
        return Err(format!("{} is in the project", cache.display()));
    }
    Ok(cache)
}

/// The SDK `flutter` on `PATH` is in, else the one `dart` is in. A script that is in none, such as
/// a version manager's, is passed over: it could install one.
fn on_path(places: &Places<'_>, passed: &mut Vec<String>) -> Option<Sdk> {
    let names = if cfg!(windows) {
        // Looked at, never run.
        ["flutter.bat", "dart.exe"]
    } else {
        ["flutter", "dart"]
    };
    for name in names {
        let Some(path) = (places.on_path)(name) else {
            continue;
        };
        let sdk = fs::canonicalize(&path).ok().and_then(|real| sdk_of(&real));
        if sdk.is_some() {
            return sdk;
        }
        passed.push(format!(
            "{} is not used: it is in no Flutter or Dart SDK",
            path.display()
        ));
    }
    None
}

/// The SDK the program at `real`, its links followed, is in: `<sdk>/bin/<program>`, with what
/// only such an SDK has beside its `bin`.
fn sdk_of(real: &Path) -> Option<Sdk> {
    let bin = real.parent().filter(|bin| bin.ends_with("bin"))?;
    let directory = bin.parent()?;
    if directory.join("packages/flutter_tools").is_dir() {
        return Some(Sdk::Flutter(directory.to_owned()));
    }
    // Flutter's own Dart SDK is one too.
    let dart = real.file_stem().is_some_and(|name| name == "dart");
    (dart && directory.join("lib/core").is_dir()).then(|| Sdk::Dart(directory.to_owned()))
}

/// The version manager's default SDK, the person's own choice, if there is one.
fn default(places: &Places<'_>) -> Option<Sdk> {
    let default = cache(places).ok()?.join("default");
    let real = fs::canonicalize(default).ok()?;
    real.is_dir().then_some(Sdk::Flutter(real))
}

#[cfg(all(test, unix))]
mod tests;
