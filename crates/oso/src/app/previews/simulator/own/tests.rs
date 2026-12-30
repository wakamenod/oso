//! Tests of oso's own simulator's life, against a script that keeps its simulators as files in the
//! set it is given.
//!
//! Must not depend on: Xcode or a real simulator.

use std::fs;
use std::path::PathBuf;

use super::*;

/// A device is a file in the set, named by its UDID, that holds its state. `gone` beside the script
/// says that its system is, and `none` that there is no system. The one ending in B is an iPhone 17e, and
/// the one in C an iPad.
pub(in crate::app::previews) const SIMCTL: &str = r#"
here=$(dirname "$0"); echo "$3 $4" >> "$here/log"
case "$1 $3" in "--set "*) cd "$2" || exit 9; shift 2 ;; "list runtimes") ;; *) exit 9 ;; esac
case "$1 $3" in
"list runtimes") [ -e "$here/none" ] && { echo '{"runtimes":[]}'; exit; }
    echo '{"runtimes":[{"platform":"iOS","name":"iOS 26.5","identifier":"R","supportedDeviceTypes":[{"name":"iPhone 17","identifier":"K"},{"name":"iPhone 17e","identifier":"E"},{"name":"iPad (A16)","identifier":"P"}]}]}' ;;
"list devices") can=true; [ -e "$here/gone" ] && can=false; comma=
    printf '{"devices":{"R":['
    for of in *; do [ -f "$of" ] || continue
        case $of in *B) kind=E ;; *C) kind=P ;; *) kind=K ;; esac
        printf '%s{"udid":"%s","name":"%s","state":"%s","isAvailable":%s,"deviceTypeIdentifier":"%s"}' "$comma" "$of" "$(cat "$here/$of")" "$(cat "$of")" $can $kind; comma=,
    done; echo ']}}' ;;
create*) rm -f "$here/gone"; of=0A1B2C3D-0000-4000-8000-00000000000A; [ "$3" = E ] && of=${of%A}B; [ "$3" = P ] && of=${of%A}C
    echo "$2" > "$here/$of"; echo Shutdown > $of; echo $of ;;
boot*) [ "$1" = bootstatus ] && { [ "$(cat "$2")" = Booted ]; exit; }; [ -e "$here/boots-not" ] && { mv "$here/boots-not" "$here/asked-to"; exec sleep 300; }; [ "$(cat "$2")" = Booted ] && { echo "already on" >&2; exit 1; }; echo Booted > "$2" ;;
shutdown*) [ "$(cat "$2")" = Booted ] || { echo "already off" >&2; exit 1; }; echo Shutdown > "$2" ;;
delete*) rm "$2" ;;
ui*) [ -e "$here/sizes-not" ] && { echo "no such size" >&2; exit 1; }; echo "$4" > "$here/text" ;;
install*) rm -rf "$here/installed"; cp -R "$3" "$here/installed" ;;
launch*) [ "$(cat "$4")" = Booted ] || { echo "it is off" >&2; exit 1; }
    echo "$*" > "$here/launched-with"; echo "$5 $6 ${10} ${11} ${12}" > "$here/launched"; for said; do :; done; cp "$here/says" "$said" 2>/dev/null
    [ -e "$here/hangs" ] && exec sleep 300; [ -e "$here/draws-not" ] || echo "$7 $9" > "$8"; [ -e "$here/changes" ] && : > "${11}.moving"; : ;;
esac
"#;

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-own-simulator-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("simctl"), SIMCTL).unwrap();
        Self(dir)
    }

    fn state(&self) -> PathBuf {
        self.0.join("state")
    }

    fn simctl(&self) -> Simctl {
        Simctl::fake(&self.0.join("simctl"), Duration::from_secs(60))
    }

    fn take(&self) -> Result<Own, Not> {
        Own::take(&self.state(), self.simctl())
    }

    fn existing(&self) -> Result<Option<Own>, Not> {
        Own::existing(&self.state(), self.simctl())
    }

    /// The states of what is in the set.
    fn devices(&self) -> Vec<String> {
        let set = fs::read_dir(self.state().join(FOLDER).join(SET)).unwrap();
        set.map(|of| fs::read_to_string(of.unwrap().path()).unwrap())
            .collect()
    }

    fn log(&self) -> String {
        fs::read_to_string(self.0.join("log")).unwrap_or_default()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn made(own: &Own) -> Udid {
    let handle = Handle::default();
    let Needs::New(model) = own.needs(None, &handle).unwrap() else {
        panic!("it is made")
    };
    assert_eq!((&*model.name, &*model.system), ("iPhone 17", "iOS 26.5"));
    assert!(
        question(&model).starts_with("Make a simulator for previews, iPhone 17 with iOS 26.5? ")
    );
    own.make((&model, false), &handle).unwrap()
}

#[test]
fn it_is_made_once_and_found_again() {
    let (place, handle) = (Place::new("again"), Handle::default());
    let own = place.take().unwrap();
    let udid = made(&own);
    own.set().start(&udid, &handle).unwrap();
    own.set().wait(&udid, &handle).unwrap();
    // On already, which is as good.
    own.set().start(&udid, &handle).unwrap();
    own.set().wait(&udid, &handle).unwrap();
    assert_eq!(place.devices(), ["Booted\n"]);
    own.shut_down(&handle).unwrap();
    assert_eq!(place.devices(), ["Shutdown\n"]);
    drop(own);
    let own = place.take().unwrap();
    assert_eq!(own.needs(None, &handle), Ok(Needs::Made(udid)));
}

#[test]
fn another_oso_has_none_until_the_first_lets_go() {
    let place = Place::new("two");
    let first = place.take().unwrap();
    assert_eq!(place.existing().err(), Some(Not::InUse));
    assert_eq!(place.take().err(), Some(Not::InUse));
    let before = place.log();
    drop(first);
    assert!(place.existing().unwrap().is_some());
    assert_eq!(before, "", "the one that waited called nothing");
}

/// As a lock just dropped, of which a child that is starting still has a copy.
#[test]
fn a_lock_that_is_let_go_a_moment_later_is_waited_for() {
    let place = Place::new("moment");
    let first = place.take().unwrap();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            drop(first);
        });
        assert!(place.existing().unwrap().is_some());
    });
}

/// With no folder there was never one, and looking for it makes none and calls nothing.
#[test]
fn looking_for_one_that_was_never_made_leaves_nothing() {
    let place = Place::new("never");
    assert!(place.existing().unwrap().is_none());
    assert!(!place.state().exists());
    assert_eq!(place.log(), "");
}

/// The list for the person's choice too: with a set, each later start of oso would look in it.
#[test]
fn listing_the_models_makes_no_set() {
    let place = Place::new("lists");
    let listed = super::models(&place.state(), place.simctl()).unwrap();
    assert!(!listed.is_empty() && listed.iter().all(|(_, made)| !*made));
    assert!(!place.state().exists());
    assert_eq!(place.log().lines().count(), 1, "{}", place.log());
}

#[test]
fn one_that_was_left_on_is_shut_down_and_one_that_is_off_is_let_be() {
    let (place, handle) = (Place::new("left"), Handle::default());
    let own = place.take().unwrap();
    let udid = made(&own);
    own.set().start(&udid, &handle).unwrap();
    own.set().wait(&udid, &handle).unwrap();
    // As after a crash.
    drop(own);
    for _ in 0..2 {
        place
            .existing()
            .unwrap()
            .unwrap()
            .shut_down(&handle)
            .unwrap();
        assert_eq!(place.devices(), ["Shutdown\n"]);
    }
    assert_eq!(place.log().matches("shutdown").count(), 1);
}

#[test]
fn a_deletion_shuts_it_down_first_and_says_whether_there_was_one() {
    let (place, handle) = (Place::new("delete"), Handle::default());
    let own = place.take().unwrap();
    assert_eq!(own.delete(&handle), Ok(false));
    let udid = made(&own);
    own.set().start(&udid, &handle).unwrap();
    own.set().wait(&udid, &handle).unwrap();
    assert_eq!(own.delete(&handle), Ok(true));
    assert!(place.devices().is_empty());
    assert!(matches!(own.needs(None, &handle), Ok(Needs::New(_))));
}

#[test]
fn one_whose_system_is_gone_gives_way_to_a_new_one() {
    let (place, handle) = (Place::new("gone"), Handle::default());
    let own = place.take().unwrap();
    made(&own);
    fs::write(place.0.join("gone"), "").unwrap();
    let udid = made(&own);
    assert_eq!(own.needs(None, &handle), Ok(Needs::Made(udid)));
    assert_eq!(place.log().matches("delete").count(), 1);
    fs::write(place.0.join("none"), "").unwrap();
    own.delete(&handle).unwrap();
    assert_eq!(own.needs(None, &handle), Err(Not::NoSystem));
    let none = super::models(&place.state(), place.simctl());
    assert_eq!(none, Err(Not::NoSystem));
}

/// Without a pick it is the one used so far, and a model that is made is not made again.
#[test]
fn each_model_that_is_picked_has_one_of_its_own() {
    let (place, handle) = (Place::new("models"), Handle::default());
    let own = place.take().unwrap();
    let plain = made(&own);
    let listed = || super::models(&place.state(), place.simctl()).unwrap();
    // While this oso holds the lock.
    let all = listed();
    let named: Vec<_> = (all.iter())
        .map(|(model, made)| (&*model.name, *made))
        .collect();
    let want = [
        ("iPhone 17", true),
        ("iPhone 17e", false),
        ("iPad (A16)", false),
    ];
    assert_eq!(named, want);
    let mut known = vec![plain.clone()];
    for (picked, _) in &all[1..] {
        assert_eq!(
            own.needs(Some(picked), &handle),
            Ok(Needs::New(picked.clone()))
        );
        let other = own.make((picked, true), &handle).unwrap();
        assert!(!known.contains(&other));
        known.push(other.clone());
        assert_eq!(own.needs(Some(picked), &handle), Ok(Needs::Made(other)));
    }
    for picked in [None, Some(&all[0].0)] {
        assert_eq!(own.needs(picked, &handle), Ok(Needs::Made(plain.clone())));
    }
    assert!(listed().iter().all(|(_, made)| *made));
    assert_eq!(own.delete(&handle), Ok(true));
    assert!(place.devices().is_empty(), "all three");
}
