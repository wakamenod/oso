//! Tests of which emulators are taken, with files of the tests' own in a folder of their own.
//!
//! Must not depend on: an emulator, or the person's folders.

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::time::Duration;

use super::*;

/// A home directory with the emulators' folder, which goes with this.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("oso-found-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(PARENT).join(FOLDER)).unwrap();
        let home = Self(home);
        fs::set_permissions(home.folder(), Permissions::from_mode(0o700)).unwrap();
        home
    }

    fn folder(&self) -> PathBuf {
        self.0.join(PARENT).join(FOLDER)
    }

    /// Writes the file `name`, for the person alone.
    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.folder().join(name);
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
        path
    }

    /// What is found, if every process is an emulator's that began long ago.
    fn ids(&self) -> Vec<String> {
        self.found(&|_| Some((SystemTime::UNIX_EPOCH, "qemu-system-aarch64".into())))
    }

    fn found(&self, look: Look<'_>) -> Vec<String> {
        let found = found(&self.0, look).unwrap();
        found.into_iter().map(|found| found.id).collect()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(id: &str) -> String {
    format!("port.serial=5554\navd.name=A phone\navd.id={id}\ngrpc.port=8554\ngrpc.token=ab+/c=\n")
}

#[test]
fn an_emulator_is_found_with_its_port_and_its_token_which_is_never_shown() {
    let home = Home::new("one");
    assert_eq!(home.ids(), [""; 0]);
    home.write("pid_71.ini", &text("Pixel_9"));
    home.write("pid_72.ini", &text("Fold.1"));
    let look = |_| {
        Some((
            SystemTime::UNIX_EPOCH,
            "qemu-system-aarch64-headless".into(),
        ))
    };
    let found = found(&home.0, &look).unwrap();
    let [fold, pixel] = &found[..] else {
        panic!("{found:?}")
    };
    assert_eq!((&*fold.id, &*pixel.id), ("Fold.1", "Pixel_9"));
    assert_eq!((pixel.port, pixel.process.id()), (8554, 71));
    assert_eq!(pixel.token, Token::of("ab+/c=").unwrap());
    assert!(!format!("{found:?}").contains("ab+/c="));
}

#[test]
fn a_file_that_cannot_be_trusted_is_none() {
    let home = Home::new("files");
    let path = home.write("pid_71.ini", &text("Pixel_9"));
    assert_eq!(home.ids(), ["Pixel_9"]);
    for mode in [0o620, 0o602] {
        fs::set_permissions(&path, Permissions::from_mode(mode)).unwrap();
        assert_eq!(home.ids(), [""; 0], "{mode:o}");
    }
    let elsewhere = home.0.join("elsewhere");
    fs::rename(&path, &elsewhere).unwrap();
    fs::set_permissions(&elsewhere, Permissions::from_mode(0o600)).unwrap();
    symlink(&elsewhere, &path).unwrap();
    assert_eq!(home.ids(), [""; 0], "a link");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(home.ids(), [""; 0], "a folder");
    fs::remove_dir(&path).unwrap();
    let long = "x".repeat(usize::try_from(MAX_FILE).unwrap());
    home.write("pid_71.ini", &(text("Pixel_9") + &long));
    assert_eq!(home.ids(), [""; 0], "a long one");
    for name in [
        "pid_.ini",
        "pid_+71.ini",
        "pid_71.ini.old",
        "71.ini",
        "pid_7x.ini",
    ] {
        home.write(name, &text("Other"));
    }
    assert_eq!(home.ids(), [""; 0], "other names");
}

#[test]
fn a_folder_that_others_can_change_or_that_is_a_link_is_none() {
    let home = Home::new("folder");
    home.write("pid_71.ini", &text("Pixel_9"));
    let folder = home.folder();
    for mode in [0o720, 0o702] {
        fs::set_permissions(&folder, Permissions::from_mode(mode)).unwrap();
        assert_eq!(home.ids(), [""; 0], "{mode:o}");
    }
    fs::set_permissions(&folder, Permissions::from_mode(0o700)).unwrap();
    assert_eq!(home.ids(), ["Pixel_9"]);
    let moved = home.0.join("moved");
    fs::rename(&folder, &moved).unwrap();
    symlink(&moved, &folder).unwrap();
    assert_eq!(home.ids(), [""; 0]);
    // No home, no owner to compare with.
    assert!(found(&home.0.join("none"), &|_| None).is_err());
    assert_eq!(all(&home.0.join("none")), []);
}

#[test]
fn another_persons_file_is_none() {
    let home = Home::new("owner");
    let path = home.write("pid_71.ini", &text("Pixel_9"));
    let metadata = fs::metadata(path).unwrap();
    assert!(is_own(&metadata, metadata.uid()));
    assert!(!is_own(&metadata, metadata.uid() + 1));
}

#[test]
fn a_process_that_is_not_the_files_is_none() {
    let home = Home::new("process");
    home.write("pid_71.ini", &text("Pixel_9"));
    let long_ago = SystemTime::UNIX_EPOCH;
    let later = SystemTime::now() + Duration::from_secs(60);
    let of = |at: SystemTime, name: &str| home.found(&|_| Some((at, name.into())));
    assert_eq!(of(long_ago, "qemu-system-x86_64"), ["Pixel_9"]);
    assert_eq!(of(later, "qemu-system-x86_64"), [""; 0], "it began after");
    assert_eq!(of(long_ago, "zsh"), [""; 0]);
    assert_eq!(home.found(&|_| None), [""; 0], "it is gone");
    // This test's own process is none.
    home.write(&format!("pid_{}.ini", std::process::id()), &text("Mine"));
    assert_eq!(all(&home.0), []);
}

#[test]
fn a_file_that_does_not_say_all_of_it_is_none() {
    let process = Carried::new(71, SystemTime::UNIX_EPOCH);
    assert!(said(&text("Pixel_9"), process).is_some());
    for (from, to) in [
        ("grpc.token=ab+/c=", "grpc.token="),
        ("grpc.token=ab+/c=", "grpc.token=a\"b"),
        ("grpc.token=ab+/c=", "grpc.tokens=ab"),
        ("grpc.port=8554", "grpc.port=0"),
        ("grpc.port=8554", "grpc.port=85540"),
        ("grpc.port=8554", ""),
        ("avd.id=Pixel_9", "avd.id=-wipe-data"),
        ("avd.id=Pixel_9", "avd.id=Pixel 9"),
        ("avd.id=Pixel_9", "avd.id="),
    ] {
        let bent = text("Pixel_9").replace(from, to);
        assert_eq!(said(&bent, process), None, "{to}");
    }
}
