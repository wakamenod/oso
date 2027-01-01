//! Tests of which emulator's device folds, by its own settings, and of the run of the helper that folds it.
//!
//! Must not depend on: an SDK, a real emulator or the helper itself.

use super::super::super::which::{Folded, Udid};
use super::*;

/// What the settings of one of the Pixel Fold's kind say besides.
const PIXEL: &str = "hw.device.name=pixel_fold\nimage.sysdir.1=system-images/android-36/a/b/\n";

/// What the settings of a foldable say of its hinge.
const HINGE: &str = "hw.sensor.hinge.count=1\nhw.sensor.posture_list=1, 2, 3\n\
                     hw.sensor.hinge_angles_posture_definitions=0-30, 30-150, 150-180\n";

#[test]
fn a_device_folds_by_what_its_own_settings_say_of_one_hinge() {
    let dir = std::env::temp_dir().join(format!("oso-folds-{}", std::process::id()));
    fs::create_dir_all(dir.join("Pixel_9.avd")).unwrap();
    let folds = |settings: &str| {
        fs::write(dir.join("Pixel_9.avd/config.ini"), settings).unwrap();
        let folds = avds::folds(Some(&dir), &avd("Pixel_9"))?;
        Some((folds.closed, folds.half, folds.open))
    };
    assert_eq!(folds(HINGE), Some((0, Some(90), 180)));
    // A third number is a posture's usual angle, and half open may be none.
    let more = HINGE.replace("30-150,", "30-150-100,");
    assert_eq!(folds(&more), Some((0, Some(90), 180)));
    let (list, angles) = ("=1, 2, 3", "=0-30, 30-150, 150-180");
    let two = HINGE
        .replace(list, "=1, 3")
        .replace(angles, "=0-30, 150-170");
    assert_eq!(folds(&two), Some((0, None, 170)));
    for none in [
        "",
        &HINGE.replace("count=1", "count=2"),
        &HINGE.replace(list, "=2, 3"),
        &HINGE.replace(angles, "=0-30"),
        &HINGE.replace("150-180", "150-999"),
        &HINGE.replace("0-30,", "30-0,"),
        &HINGE.replace("0-30,", "-30,"),
    ] {
        assert_eq!(folds(none), None, "{none}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn android_follows_a_fold_only_of_the_pixel_folds_kind_whose_image_can() {
    let dir = std::env::temp_dir().join(format!("oso-follows-{}", std::process::id()));
    let image = dir.join("sdk/system-images/android-36/a/b");
    fs::create_dir_all(dir.join("Pixel_9.avd")).unwrap();
    fs::create_dir_all(&image).unwrap();
    let follows = |settings: &str| {
        fs::write(dir.join("Pixel_9.avd/config.ini"), settings).unwrap();
        avds::follows(Some(&dir), &avd("Pixel_9"), &dir.join("sdk"))
    };
    let features = image.join("advancedFeatures.ini");
    assert!(!follows(PIXEL), "the image has no list");
    for (list, can) in [
        ("GLDMA = on\n", false),
        ("SupportPixelFold = off\n", false),
        ("GLDMA = on\nSupportPixelFold = on\n", true),
    ] {
        fs::write(&features, list).unwrap();
        assert_eq!(follows(PIXEL), can, "{list}");
    }
    for (name, can) in [
        ("pixel_9_pro_fold", true),
        // The emulator looks for `fold` in small letters.
        ("7.6in Foldable", false),
        ("pixel_9", false),
    ] {
        assert_eq!(follows(&PIXEL.replace("pixel_fold", name)), can, "{name}");
    }
    let path = "system-images/android-36/a/b/";
    for out in [
        "../sdk/system-images/android-36/a/b/",
        image.to_str().unwrap(),
        "system-images/android-35/a/b/",
    ] {
        assert!(!follows(&PIXEL.replace(path, out)), "{out}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_fold_is_the_helpers_by_the_devices_angles_and_says_how_it_is_then() {
    let mut fake = Fake::new("fold");
    let folds = |fake: &mut Fake, half| {
        let (id, sdk) = (pixel(), None);
        fake.send(Job::Fold { id, half, sdk });
        match fake.told() {
            Told::Folded(id, folded) if id == pixel() => folded,
            other => panic!("{other:?}"),
        }
    };
    fake.does("fold", "exit 5");
    let none = folds(&mut fake, false);
    assert_eq!(none, Ok(None), "its settings name no hinge");
    assert!(!fake.helped().contains("emulator fold"));
    let settings = fake.dir.join("user/avd/Pixel_9.avd");
    fs::create_dir_all(&settings).unwrap();
    fs::write(settings.join("config.ini"), HINGE).unwrap();
    assert_eq!(folds(&mut fake, false), Err(UNTOLD.into()), "no Pixel Fold");
    fs::write(settings.join("config.ini"), format!("{HINGE}{PIXEL}")).unwrap();
    assert_eq!(folds(&mut fake, false), Err(UNTOLD.into()), "no such image");
    assert!(!fake.helped().contains("emulator fold"));
    let image = fake.dir.join("sdk/system-images/android-36/a/b");
    fs::create_dir_all(&image).unwrap();
    fs::write(
        image.join("advancedFeatures.ini"),
        "SupportPixelFold = on\n",
    )
    .unwrap();
    for (does, half, folded) in [
        ("echo 0", false, Ok(Some(Folded::Closed))),
        ("echo 1", false, Ok(Some(Folded::Open))),
        ("echo 0", true, Ok(Some(Folded::Half))),
        ("echo 2", false, Err("the device helper did not say how")),
        ("exit 3", false, Err("the emulator is not on")),
        ("exit 4", false, Err("its hinge did not follow in time")),
        ("exit 5", true, Err("the emulator refused")),
        ("exit 6", false, Err("oso cannot reach it")),
    ] {
        fake.does("fold", does);
        assert_eq!(
            folds(&mut fake, half),
            folded.map_err(str::to_owned),
            "{does}"
        );
    }
    let calls = fake.helped();
    assert_eq!(calls.matches("emulator fold Pixel_9 0 180\n").count(), 6);
    assert_eq!(calls.matches("emulator fold Pixel_9 90\n").count(), 2);
    // An iPhone does not.
    let phone = DeviceId::Simulator(Udid::parse("0A1B2C3D-0000-4000-8000-00000000000A").unwrap());
    let (id, half, sdk) = (phone, false, None);
    fake.send(Job::Fold { id, half, sdk });
    assert!(matches!(fake.told(), Told::Folded(_, Ok(None))));
}
