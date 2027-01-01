//! The Android devices that the person made (ADR 0380): the IDs that the emulator lists, and what each
//! one's own settings say of its name, its system and the size of its screen.
//!
//! Must not depend on: processes; the list is given, and nothing is written.

use std::io::Read;
use std::path::{Component, Path, PathBuf};

use oso_device::limits::MAX_SIDE;
use oso_platform::file_meta::open_regular_here;

use super::sdk::Places;
use crate::app::device::which::AvdId;
use crate::git::printable;

/// The most devices taken of a list, and the most bytes of a device's settings.
const MAX_DEVICES: usize = 256;
const MAX_SETTINGS: u64 = 64 << 10;
/// The most characters shown of a name.
const MAX_NAME: usize = 60;

/// What the versions of Android are called whose number is not the API's less 20.
const NAMES: [(u32, &str); 5] = [(28, "9"), (29, "10"), (30, "11"), (31, "12"), (32, "12L")];

/// The IDs in what the emulator `wrote`, one a line. Lines of its log are none.
pub(super) fn ids(wrote: &[u8]) -> Vec<AvdId> {
    let text = String::from_utf8_lossy(wrote);
    let ids = text.lines().filter_map(|line| AvdId::parse(line.trim()));
    ids.take(MAX_DEVICES).collect()
}

/// Where the devices' settings are: where the emulator looks.
pub(super) fn folder(places: &Places) -> Option<PathBuf> {
    (places.path("ANDROID_AVD_HOME"))
        .or_else(|| Some(places.path("ANDROID_USER_HOME")?.join("avd")))
        .or_else(|| Some(places.path("ANDROID_EMULATOR_HOME")?.join("avd")))
        .or_else(|| Some(places.home.as_ref()?.join(".android/avd")))
}

/// What a device's settings say: its name, its system and its screen's width and height.
type Said = (String, String, Option<(u32, u32)>);

/// The settings of `id`, if they can be read.
fn settings(folder: Option<&Path>, id: &AvdId) -> Option<String> {
    let its = folder?.join(format!("{}.avd", id.as_str()));
    read(&its.join("config.ini"))
}

/// The value of `key` in them, without what is around it.
fn value<'a>(settings: Option<&'a str>, key: &str) -> Option<&'a str> {
    let mut pairs = settings?.lines().filter_map(|line| line.split_once('='));
    pairs.find_map(|(name, value)| (name.trim() == key).then(|| value.trim()))
}

/// The angles of the hinge of a device that folds, in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Folds {
    pub(super) closed: u16,
    pub(super) half: Option<u16>,
    pub(super) open: u16,
}

/// How the emulator numbers closed, half open and open.
const CLOSED: &str = "1";
const HALF: &str = "2";
const OPEN: &str = "3";

/// How `id` folds by its settings: with one hinge, closed and open. None if it does not.
pub(super) fn folds(folder: Option<&Path>, id: &AvdId) -> Option<Folds> {
    let settings = settings(folder, id);
    let of = |key: &str| value(settings.as_deref(), key);
    if of("hw.sensor.hinge.count") != Some("1") {
        return None;
    }
    let postures = of("hw.sensor.posture_list")?.split(',').map(str::trim);
    let angles = of("hw.sensor.hinge_angles_posture_definitions")?.split(',');
    let of_each: Vec<(&str, (u16, u16))> = (postures.zip(angles))
        .filter_map(|(posture, angles)| Some((posture, range(angles)?)))
        .collect();
    let range = |posture: &str| {
        let its = of_each.iter().find(|(of, _)| *of == posture);
        its.map(|(_, range)| *range)
    };
    Some(Folds {
        closed: range(CLOSED)?.0,
        half: range(HALF).map(|(from, to)| from.midpoint(to)),
        open: range(OPEN)?.1,
    })
}

/// Whether Android follows a fold of `id`, as the emulator itself decides it: by `fold` in the name of its kind, and
/// by what its image in the SDK at `sdk` can. Any other foldable's Android is told only by an emulator with a window.
pub(super) fn follows(folder: Option<&Path>, id: &AvdId, sdk: &Path) -> bool {
    let settings = settings(folder, id);
    let of = |key: &str| value(settings.as_deref(), key);
    if !of("hw.device.name").is_some_and(|name| name.contains("fold")) {
        return false;
    }
    let Some(image) = of("image.sysdir.1").map(Path::new) else {
        return false;
    };
    // Inside the SDK alone, whatever the settings say.
    if !(image.components()).all(|part| matches!(part, Component::Normal(_))) {
        return false;
    }
    let features = read(&sdk.join(image).join("advancedFeatures.ini"));
    value(features.as_deref(), "SupportPixelFold") == Some("on")
}

/// The first and the last angle of a posture, as `30-150`. A third number, its usual one, may follow.
fn range(text: &str) -> Option<(u16, u16)> {
    let mut angles = text.trim().split('-').map(|angle| {
        let angle: u16 = angle.trim().parse().ok()?;
        (angle <= 360).then_some(angle)
    });
    let (from, to) = (angles.next()??, angles.next()??);
    (from <= to).then_some((from, to))
}

/// What the settings of `id` say, cleaned: its ID and `Android` where they do not say. A size that no
/// picture could have is none.
pub(super) fn said(folder: Option<&Path>, id: &AvdId) -> Said {
    let settings = settings(folder, id);
    let of = |key: &str| value(settings.as_deref(), key).map(str::to_owned);
    let name = of("avd.ini.displayname").filter(|name| !name.is_empty());
    let name = name.unwrap_or_else(|| id.as_str().to_owned());
    let image = of("image.sysdir.1");
    let level = image.as_deref().and_then(level);
    let system = level.map_or_else(|| "Android".into(), system);
    let side = |key: &str| side(&of(key)?);
    let size = side("hw.lcd.width").zip(side("hw.lcd.height"));
    (printable(&name, MAX_NAME), system, size)
}

/// A side of a screen, in plain digits.
fn side(text: &str) -> Option<u32> {
    let digits = text.bytes().all(|byte| byte.is_ascii_digit());
    let side = text.parse().ok().filter(|_| digits)?;
    (1..=MAX_SIDE).contains(&side).then_some(side)
}

fn read(path: &Path) -> Option<String> {
    let (file, metadata) = open_regular_here(path).ok()??;
    let mut text = Vec::new();
    (metadata.len() <= MAX_SETTINGS).then_some(())?;
    file.take(MAX_SETTINGS).read_to_end(&mut text).ok()?;
    Some(String::from_utf8_lossy(&text).into_owned())
}

/// The API level that an image's path names: 36 of `system-images/android-36.1/google_apis/arm64-v8a/`.
fn level(image: &str) -> Option<u32> {
    let version = image
        .split('/')
        .find_map(|part| part.strip_prefix("android-"))?;
    version.split('.').next()?.parse().ok()
}

fn system(level: u32) -> String {
    let name = NAMES.iter().find(|(of, _)| *of == level);
    match (name, level) {
        (Some((_, name)), _) => format!("Android {name}"),
        // Android 13 to 16, and what comes, as far as it goes on so.
        (None, 33..=99) => format!("Android {}", level - 20),
        _ => format!("Android, API {level}"),
    }
}
