//! Drawing a SwiftUI preview from the built app (ADR 0360, steps 6 and 7): oso's drawing program, compiled
//! once for each Xcode, takes the place of the app's own in a copy, which draws one picture and ends. A copy
//! for the iPhone is drawn in oso's own simulator, by `phone`.
//!
//! Must not depend on: the editor or the UI thread. It runs on the drawing's thread.
//!
//! - The app's own start code does not run. The preview's code does, with the person's rights.
//! - The copy has an ID of its own, so that its settings are not the real app's, and an empty home
//!   folder. macOS still keeps settings in the person's `~/Library/Preferences`, under that ID.
//! - **It is signed for this Mac alone,** with the identity [`AD_HOC`], which names none: no
//!   keychain is asked. There is no setting for another.
//! - **It has no entitlements.** So the preview of an app that is sandboxed itself draws outside its
//!   sandbox.
//! - **Nothing is written through a link that leaves the copy:** `codesign` writes into it too. An app
//!   with such a link is refused before anything is changed, and links inside it stay.
//! - The built app itself is only read.
//! - **The last two drawing programs are kept,** for the Mac and the iPhone each, each locked while oso compiles it or takes a copy.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use super::again::Rebuilt;
use super::build::{Failed, Handle, Tool, arch, run};
use super::build_dir::BuildDir;
use super::copy::PROGRAM;
use super::phone::Phone;
use super::picture::{Kind, On};
use super::quick::plain;
use super::shelf::{Shelf, Taken};
use crate::app::servers::hash_of;
use crate::git::{TrustedRoot, printable};
use crate::sessions::record::replace_file;

/// `codesign`'s word for a signature with no identity.
const AD_HOC: &str = "-";
/// How long a drawing has. Longer in oso's own tests, as a program that was just
/// written takes long to start under load.
const LIMIT: Duration = Duration::from_secs(if cfg!(test) { 120 } else { 10 });
/// The same in the simulator, where each picture waits until the system has drawn its glass.
const IN_SIMULATOR: Duration = Duration::from_secs(if cfg!(test) { 120 } else { 15 });
/// What follows the app's ID in the copy's.
const OWN_ID: &str = ".oso-preview";
/// What stands before each library that the drawing program loads before the app's.
const FIRST: &str = "-OsoFirst";
/// The compiled drawing programs: that of the person's Xcode, and the one before.
const PROGRAMS: Shelf = Shelf {
    directory: "previews/program",
    most: 2,
    kept: None,
};
/// The iPhone's, which is another, and its shelf.
const IPHONES: &str = include_str!("draw-iphone.swift");
const IPHONES_PROGRAMS: Shelf = Shelf {
    directory: "previews/program-iphone",
    ..PROGRAMS
};
/// How often one that another oso has is asked for.
const POLL: Duration = Duration::from_millis(50);
/// The apps of one build that are looked at.
const MAX_APPS: usize = 8;
/// The most files and folders of an app, and the most folders in each other.
const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 32;
/// The most bytes read of what a tool says, and the most characters told.
const MAX_READ: usize = 64 * 1024;
const MAX_SAID: usize = 400;
/// What the drawing program ends with when the app has no such function.
pub(super) const NOT_THERE: i32 = 4;

const NO_APP: &str = "The build gave no app.";
/// The one the iPhone's program is compiled with.
const IPHONES_SDK: &str = "iphonesimulator";
const LINKED: &str =
    "The built app has links that lead out of it: oso does not change a copy of it.";
const NOT_IN_THE_APP: &str =
    "The built app does not hold this preview: is its file in the scheme's app?";

/// What stands before the orientation that an iPad's drawing has, as in `draw-iphone.swift`.
const ORIENTED: &str = "-OsoOrientation";
/// An app's numbers for the iPhone and the iPad in its `UIDeviceFamily`.
const FAMILIES: (u8, u8) = (1, 2);
const NOT_FOR_THE_IPAD: &str = "The app is not for the iPad.";
const FOR_THE_IPAD_ALONE: &str = "The app is for the iPad alone: in the list, m picks one.";

/// Apple's tools, and where the drawing programs are kept.
pub(super) struct Tools {
    pub(super) xcrun: Tool,
    pub(super) state: PathBuf,
}

/// What is drawn.
pub(super) struct Picture<'a> {
    /// The preview's function in the built code.
    pub(super) function: &'a str,
    /// How many pixels a point has.
    pub(super) scale: u8,
    /// The file it is written to, which is not there yet. Its other kinds go beside it.
    pub(super) to: &'a Path,
    /// What was built again since the whole build: it is drawn from the app that is for alone.
    pub(super) again: Option<&'a Rebuilt>,
    /// The simulator that draws it, which is on, if the app was built for the iPhone.
    pub(super) phone: Option<&'a Phone>,
    /// In landscape, if that is an iPad.
    pub(super) wide: bool,
}

/// Who asks, and how it is stopped.
#[derive(Clone, Copy)]
pub(super) struct Run<'a> {
    pub(super) trust: &'a TrustedRoot,
    pub(super) handle: &'a Handle,
}

impl Run<'_> {
    /// Runs `args` with `tool` in `dir`: its exit code, and the last it wrote.
    fn tool(
        self,
        tool: &Tool,
        dir: &Path,
        args: &[OsString],
    ) -> Result<(Option<i32>, String), Failed> {
        let mut said = Vec::new();
        let code = run(tool, args, (dir, self.trust), self.handle, &mut |piece| {
            said.extend_from_slice(piece);
            let over = said.len().saturating_sub(MAX_READ);
            said.drain(..over);
        })?;
        Ok((code, String::from_utf8_lossy(&said).into_owned()))
    }

    /// What one of Apple's tools that must do well wrote.
    fn apple(self, tools: &Tools, dir: &Path, args: &[OsString]) -> Result<String, Failed> {
        let (code, said) = self.tool(&tools.xcrun, dir, args)?;
        if code == Some(0) {
            return Ok(said);
        }
        let named = |word: &&OsString| !["--sdk", IPHONES_SDK].iter().any(|own| *word == own);
        let name = (args.iter().find(named)).map(|name| name.to_string_lossy().into_owned());
        Err(because(format!(
            "{} failed: {}",
            name.unwrap_or_default(),
            last_line(&said)
        )))
    }
}

/// Draws `picture` from the app that was built in `place`.
pub(super) fn draw(
    tools: &Tools,
    place: &BuildDir,
    picture: &Picture<'_>,
    by: Run<'_>,
) -> Result<(), Failed> {
    let program = program(tools, place, by)?;
    let apps = apps(place);
    if apps.is_empty() {
        return Err(Failed::Scheme(NO_APP.into()));
    }
    let is_for =
        |app: &App| (picture.again).is_none_or(|again| plain(&again.app) == plain(&app.code()));
    for app in apps.into_iter().filter(is_for) {
        let drew = draw_from(&app, &program, tools, (place.path(), picture), by);
        // It is there whole or not at all. A crash or a hang after it costs only its other kinds.
        let is_there = fs::symlink_metadata(picture.to).is_ok_and(|found| found.is_file());
        if is_there && !matches!(drew, Err(Failed::Stopped)) {
            return Ok(());
        }
        let (code, said) = drew?;
        match code {
            Some(0) => return Err(because("The drawing gave no picture.")),
            // Another app of the scheme may have it.
            Some(NOT_THERE) => {}
            _ => {
                return Err(because(format!(
                    "The preview was not drawn: {}",
                    last_line(&said)
                )));
            }
        }
    }
    Err(Failed::Scheme(NOT_IN_THE_APP.into()))
}

/// A copy in `place` of the drawing program for the person's Xcode, which is compiled if there is
/// none yet.
fn program(tools: &Tools, place: &BuildDir, by: Run<'_>) -> Result<PathBuf, Failed> {
    let failed = |e: io::Error| because(format!("oso's drawing program could not be written: {e}"));
    let version = by.apple(tools, place.path(), &words(["swiftc", "--version"]))?;
    let (shelf, text) = match place.on {
        On::Mac => (PROGRAMS, PROGRAM),
        On::IPhone => (IPHONES_PROGRAMS, IPHONES),
    };
    let name = hash_of(&format!("{version}\n{text}"));
    let taken = take_program(&shelf, &tools.state, &name, by)?;
    let there = taken.dir.path().join("draw");
    let compiles = !there.is_file();
    if compiles {
        compile(tools, (place.on, text), (&taken, &there), by)?;
    }
    let own = place.path().join("draw");
    match fs::remove_file(&own) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(failed(e)),
        _ => fs::copy(&there, &own).map_err(failed)?,
    };
    drop(taken);
    if compiles {
        shelf.sweep(&tools.state, SystemTime::now());
    }
    Ok(own)
}

/// The folder of the drawing program `name`, once no other oso has it: one that compiles it takes some
/// seconds.
fn take_program(shelf: &Shelf, state: &Path, name: &str, by: Run<'_>) -> Result<Taken, Failed> {
    loop {
        match shelf.take(state, name, Duration::ZERO) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            taken => {
                return taken.map_err(|e| {
                    because(format!(
                        "oso's folder for its drawing program could not be made: {e}"
                    ))
                });
            }
        }
        if by.handle.stopped() || by.trust.revoked() {
            return Err(Failed::Stopped);
        }
        thread::sleep(POLL);
    }
}

/// Compiles the drawing program `text` for `on` in `taken`, to the file `there`.
fn compile(
    tools: &Tools,
    (on, text): (On, &str),
    (taken, there): (&Taken, &Path),
    by: Run<'_>,
) -> Result<(), Failed> {
    let failed = |e: io::Error| because(format!("oso's drawing program could not be written: {e}"));
    let own = &taken.dir;
    replace_file(own, "draw.swift", "part", text).map_err(failed)?;
    // Where an app keeps its libraries.
    let (mut args, rpath) = match on {
        On::Mac => (words([]), "@executable_path/../Frameworks"),
        On::IPhone => (words(["--sdk", IPHONES_SDK]), "@executable_path/Frameworks"),
    };
    args.extend(words(["swiftc", "-swift-version", "5", "-O"]));
    if on == On::IPhone {
        let target = format!("{}-apple-ios16.4-simulator", arch());
        args.extend(["-target".into(), target.into()]);
    }
    args.extend(words(["-module-cache-path", "modules"]));
    args.extend(words(["-Xlinker", "-rpath", "-Xlinker", rpath]));
    // Under another name until it is whole.
    args.extend(words(["-o", "draw.part", "draw.swift"]));
    by.apple(tools, own.path(), &args)?;
    // Some hundred MB that only the compiler reads.
    let _ = fs::remove_dir_all(own.path().join("modules"));
    fs::rename(own.path().join("draw.part"), there).map_err(failed)
}

/// An app that was built, and the name of its program, whose code is in a library beside it.
#[derive(Debug, PartialEq, Eq)]
struct App {
    path: PathBuf,
    program: String,
    on: On,
}

/// Where an app has its `Info.plist` and its code: an iPhone's has no folders for them.
const fn places(on: On) -> (&'static str, &'static str) {
    match on {
        On::Mac => ("Contents", "Contents/MacOS"),
        On::IPhone => ("", ""),
    }
}

impl App {
    fn library(&self) -> String {
        format!("{}.debug.dylib", self.program)
    }

    /// The whole path of that library.
    fn code(&self) -> PathBuf {
        self.path.join(places(self.on).1).join(self.library())
    }
}

/// The apps built in `place` that oso can draw from, in order.
fn apps(place: &BuildDir) -> Vec<App> {
    let (products, on) = (place.products(), place.on);
    let names = |dir: &Path| {
        let entries = fs::read_dir(dir).into_iter().flatten().flatten();
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort_unstable();
        names
    };
    (names(&products).into_iter())
        .filter(|name| name.ends_with(".app"))
        .filter_map(|name| {
            let path = products.join(name);
            let library = names(&path.join(places(on).1));
            let program = library
                .iter()
                .find_map(|name| name.strip_suffix(".debug.dylib"))?;
            let program = program.to_owned();
            Some(App { path, program, on })
        })
        .take(MAX_APPS)
        .collect()
}

/// The library with the code of each app that was built in `place`.
pub(super) fn libraries(place: &BuildDir) -> Vec<PathBuf> {
    (apps(place).into_iter()).map(|app| app.code()).collect()
}

/// Makes the copy of `app` in `folder` and draws from it: the drawing's exit code, and what it said.
fn draw_from(
    app: &App,
    program: &Path,
    tools: &Tools,
    (folder, picture): (&Path, &Picture<'_>),
    by: Run<'_>,
) -> Result<(Option<i32>, String), Failed> {
    let failed = |e: io::Error| because(format!("The app could not be copied: {e}"));
    let (copy, home) = (folder.join("drawn/App.app"), folder.join("home"));
    for old in [&folder.join("drawn"), &home] {
        match fs::remove_dir_all(old) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(failed(e)),
            _ => fs::create_dir(old).map_err(failed)?,
        }
    }
    copy_app(app, &copy, &|| by.handle.stopped()).map_err(failed)?;
    if by.handle.stopped() {
        return Err(Failed::Stopped);
    }
    if !stays_inside(&copy) || !is_own(&copy, app.on) {
        return Err(because(LINKED));
    }
    let code = copy.join(places(app.on).1);
    let own = code.join(&app.program);
    // Not over the old one's bytes, which may be the built app's.
    fs::remove_file(&own)
        .and_then(|()| fs::copy(program, &own))
        .map_err(failed)?;
    let frameworks = match picture.again {
        Some(again) => put_libraries(app, &code, again).map_err(failed)?,
        None => Vec::new(),
    };

    let contents = copy.join(places(app.on).0);
    if let Some(phone) = picture.phone {
        suits(&contents, phone.is_ipad(), tools, by)?;
    }
    let (id, language) = give_id(&contents, tools, by)?;
    by.apple(tools, folder, &signing(&copy))?;

    let mut args: Vec<OsString> = vec![code.join(app.library()).into(), picture.function.into()];
    args.extend([picture.to.into(), picture.scale.to_string().into()]);
    args.extend(Kind::OTHERS.map(|kind| kind.file(picture.to).into()));
    args.extend((frameworks.into_iter()).flat_map(|new| [FIRST.into(), new.into()]));
    args.extend(["-AppleLanguages".into(), format!("({language})").into()]);
    if let Some(phone) = picture.phone {
        if phone.is_ipad() {
            let orientation = if picture.wide {
                "landscape"
            } else {
                "portrait"
            };
            args.extend(words([ORIENTED, orientation]));
        }
        return phone.draw((&copy, &id), args, (folder, IN_SIMULATOR), by);
    }
    let tool = Tool::at(&own, &home, LIMIT).map_err(because)?;
    by.tool(&tool, folder, &args)
}

/// Puts what was built again for `app` in its copy, whose code is in `code`. Returns the frameworks: the
/// app would load the build's own, by its full path.
///
/// # Errors
///
/// Also if one is neither: the app might load the build's own.
fn put_libraries<'a>(app: &App, code: &Path, again: &'a Rebuilt) -> io::Result<Vec<&'a Path>> {
    let mut frameworks = Vec::new();
    for (old, new) in &again.libraries {
        if plain(old) == plain(&app.code()) {
            let there = code.join(app.library());
            fs::remove_file(&there)?;
            fs::copy(new, there)?;
        } else if (new.ancestors()).any(|path| path.extension().is_some_and(|e| e == "framework")) {
            frameworks.push(new.as_path());
        } else {
            return Err(io::Error::other("it may load a library that is not new"));
        }
    }
    Ok(frameworks)
}

/// Whether every link in the app at `copy` leads to something in it. Any doubt says no.
fn stays_inside(copy: &Path) -> bool {
    let Ok(root) = fs::canonicalize(copy) else {
        return false;
    };
    let mut left = vec![root.clone()];
    while let Some(dir) = left.pop() {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        for entry in entries {
            let Ok((path, kind)) = entry.and_then(|entry| Ok((entry.path(), entry.file_type()?)))
            else {
                return false;
            };
            if kind.is_dir() {
                left.push(path);
            } else if kind.is_symlink()
                && !fs::canonicalize(path).is_ok_and(|end| end.starts_with(&root))
            {
                return false;
            }
        }
    }
    true
}

/// Whether what is changed in the app at `copy` is at its place, and not through a link that
/// stays inside.
fn is_own(copy: &Path, on: On) -> bool {
    let (contents, code) = places(on);
    let kind = |name| fs::symlink_metadata(copy.join(name)).map(|found| found.file_type());
    let is_dir = |name| kind(name).is_ok_and(|kind| kind.is_dir());
    let plist = fs::symlink_metadata(copy.join(contents).join("Info.plist"));
    is_dir(contents) && is_dir(code) && plist.is_ok_and(|found| found.is_file())
}

/// Whether the app with `contents` is one for the iPad, or for the iPhone. An iPad would show an iPhone's app in a
/// window as small as an iPhone's. One that does not say is drawn.
fn suits(contents: &Path, ipad: bool, tools: &Tools, by: Run<'_>) -> Result<(), Failed> {
    let extract = [
        "plutil",
        "-extract",
        "UIDeviceFamily",
        "json",
        "-o",
        "-",
        "Info.plist",
    ];
    let (_, said) = by.tool(&tools.xcrun, contents, &words(extract))?;
    let Ok(families) = serde_json::from_str::<Vec<u8>>(&said) else {
        return Ok(());
    };
    let (wanted, why) = match ipad {
        true => (FAMILIES.1, NOT_FOR_THE_IPAD),
        false => (FAMILIES.0, FOR_THE_IPAD_ALONE),
    };
    match families.contains(&wanted) {
        true => Ok(()),
        false => Err(because(why)),
    }
}

/// Gives the app with `contents` an ID of its own, and says it and the app's development language.
fn give_id(contents: &Path, tools: &Tools, by: Run<'_>) -> Result<(String, String), Failed> {
    let extract = |key| words(["plutil", "-extract", key, "raw", "-n", "Info.plist"]);
    let id = by.apple(tools, contents, &extract("CFBundleIdentifier"))?;
    let id = id.trim();
    if !is_plain(id) {
        let id = printable(id, 60);
        return Err(because(format!(
            "The app has a bundle ID oso does not use: {id}"
        )));
    }
    let own = format!("{id}{OWN_ID}");
    let replace = [
        "plutil",
        "-replace",
        "CFBundleIdentifier",
        "-string",
        &own,
        "Info.plist",
    ];
    by.apple(tools, contents, &words(replace))?;
    // An app need not name one.
    let (code, said) = by.tool(
        &tools.xcrun,
        contents,
        &extract("CFBundleDevelopmentRegion"),
    )?;
    let named = Some(said.trim()).filter(|name| code == Some(0) && is_plain(name));
    Ok((own, named.unwrap_or("en").to_owned()))
}

/// Whether `name` has nothing in it that a tool would read as something else.
fn is_plain(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
    !name.is_empty() && name.len() <= 200 && !name.starts_with('-') && name.bytes().all(plain)
}

/// How the app at `copy` is signed: for this Mac alone, with no identity.
fn signing(copy: &Path) -> Vec<OsString> {
    let mut args = words(["codesign", "--force", "--deep", "--sign", AD_HOC]);
    args.push(copy.into());
    args
}

/// Copies `app` to `to`, without its extensions and a watch's app, which are other programs. A link stays
/// a link, and nothing is followed.
fn copy_app(app: &App, to: &Path, stop: &dyn Fn() -> bool) -> io::Result<()> {
    let mut left = MAX_ENTRIES;
    copy_tree(&app.path, to, (0, &mut left), stop)?;
    let others: &[&str] = match app.on {
        On::Mac => &["PlugIns"],
        On::IPhone => &["PlugIns", "Extensions", "Watch"],
    };
    for other in others {
        match fs::remove_dir_all(to.join(places(app.on).0).join(other)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

fn copy_tree(
    from: &Path,
    to: &Path,
    (depth, left): (usize, &mut usize),
    stop: &dyn Fn() -> bool,
) -> io::Result<()> {
    if depth > MAX_DEPTH {
        return Err(io::Error::other("its folders are too deep"));
    }
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        if stop() {
            return Ok(());
        }
        let entry = entry?;
        *left = (left.checked_sub(1)).ok_or_else(|| io::Error::other("it has too many files"))?;
        let (kind, its) = (entry.file_type()?, to.join(entry.file_name()));
        if kind.is_dir() {
            copy_tree(&entry.path(), &its, (depth + 1, &mut *left), stop)?;
        } else if kind.is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(entry.path())?, its)?;
        } else if kind.is_file() {
            // The file system shares the bytes until one of the two changes.
            fs::copy(entry.path(), its)?;
        }
    }
    Ok(())
}

fn words<const N: usize>(words: [&str; N]) -> Vec<OsString> {
    words.map(OsString::from).into()
}

/// The last line of what a program said, without oso's own mark.
pub(super) fn last_line(said: &str) -> String {
    let line = said
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty());
    let line = line.unwrap_or("it said nothing");
    printable(line.strip_prefix("oso: ").unwrap_or(line), MAX_SAID)
}

fn because(why: impl Into<String>) -> Failed {
    Failed::Because(why.into())
}

#[cfg(test)]
mod tests;
