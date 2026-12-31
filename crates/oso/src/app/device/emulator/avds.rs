//! The Android devices that the person made (ADR 0380): the IDs that the emulator lists, and what each
//! one's own settings say of its name, its system and the size of its screen.
//!
//! Must not depend on: processes; the list is given, and nothing is written.

use std::io::Read;
use std::path::{Path, PathBuf};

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

/// What the settings of `id` say, cleaned: its ID and `Android` where they do not say. A size that no
/// picture could have is none.
pub(super) fn said(folder: Option<&Path>, id: &AvdId) -> Said {
    let settings = folder.and_then(|folder| {
        read(
            &folder
                .join(format!("{}.avd", id.as_str()))
                .join("config.ini"),
        )
    });
    let of = |key: &str| {
        let lines = settings.iter().flat_map(|text| text.lines());
        let mut pairs = lines.filter_map(|line| line.split_once('='));
        pairs.find_map(|(name, value)| (name.trim() == key).then(|| value.trim().to_owned()))
    };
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
