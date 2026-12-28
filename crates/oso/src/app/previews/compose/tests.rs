//! Tests of a drawing with a shell script in the place of `android`, in a scratch project.
//!
//! Must not depend on: a real `android`, Gradle or Java, or oso's own state directory.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::super::picture::NO_PICTURE;
use super::*;
use crate::saver::tests::Scratch;

const CARD: &str = "a.CardKt.Card";

/// How long a test waits for a program to end, which takes long under load.
const PATIENCE: Duration = Duration::from_secs(60);

/// A project with one module, `app`, and a script that `android` is.
struct Project {
    scratch: Scratch,
    tool: Tool,
    place: Place,
    handle: Handle,
}

impl Project {
    /// `script` finds its folder for pictures in `$out`.
    fn new(name: &str, script: &str, limit: Duration) -> Self {
        let scratch = Scratch::new(&format!("preview-{name}"));
        let made = |path: &str| fs::create_dir_all(scratch.path().join(path)).unwrap();
        made("proj/app/src");
        made("state");
        fs::set_permissions(
            scratch.path().join("state"),
            fs::Permissions::from_mode(0o700),
        )
        .unwrap();
        for file in [
            "proj/settings.gradle.kts",
            "proj/app/build.gradle",
            "proj/app/src/Card.kt",
        ] {
            scratch.file(file, b"");
        }
        let start = "said=\"$*\"; dir=$(pwd)\nwhile [ $# -gt 0 ]; do [ \"$1\" = --output ] && out=$2; shift; done\n";
        let script = scratch.file("android.sh", format!("{start}{script}").as_bytes());
        let tool = Tool::fake(&script, &scratch.path().join("state"), limit);
        Self {
            scratch,
            tool,
            place: Place::default(),
            handle: Handle::default(),
        }
    }

    fn job(&self, previews: &[(&str, Own)]) -> Job {
        let root = self.scratch.path().join("proj");
        Job {
            file: root.join("app/src/Card.kt"),
            trust: TrustedRoot::for_tests(root),
            function: CARD.to_owned(),
            previews: (previews.iter())
                .map(|(name, own)| (((*name).to_owned(), 0), own.clone()))
                .collect(),
        }
    }

    fn draw(&self, job: &Job) -> (Ended, Option<Arc<Folder>>) {
        let mut folder = None;
        let drew = draw(job, &self.tool, &self.place, &self.handle, &mut folder);
        (drew.unwrap_or_else(|failed| failed), folder)
    }
}

/// A script's words for the picture `id` of [`CARD`].
fn result(id: &str) -> String {
    format!(
        "{{\\\"methodFqn\\\": \\\"{CARD}\\\", \\\"previewId\\\": \\\"{id}\\\", \\\"imagePath\\\": \\\"$out/{id}.png\\\"}}"
    )
}

#[test]
fn a_drawing_that_panicked_is_a_failed_one_and_the_next_is_drawn() {
    let script = format!(
        "echo \"{{\\\"success\\\": true, \\\"results\\\": [{}]}}\"\n",
        result(CARD)
    );
    let project = Project::new("compose-fell", &script, LIMIT);
    let fell = fallen_too(|_| {
        let _turn = project.place.turn();
        panic!("a test's")
    });
    assert_eq!(fell, (Ended::Failed(NO_PICTURE.into()), None));
    let (drew, folder) = project.draw(&project.job(&[("Card", Own::Bare)]));
    let picture = folder.unwrap().0.join(format!("{CARD}.png"));
    let drawn = vec![(("Card".into(), 0), Drawn::Picture(picture))];
    assert_eq!(drew, Ended::Drew(drawn, Vec::new()));
}

fn failed(drew: &Ended) -> &str {
    match drew {
        Ended::Failed(why) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_stand_in_that_cannot_run_is_never_replaced_by_the_persons_android() {
    for bad in ["", "android", "/nowhere/android"] {
        let error = android(Some(bad.into()), Path::new("/")).unwrap_err();
        // From the path itself, before any search of `PATH`.
        assert!(
            error.to_string().contains(&format!("{bad} is not an")),
            "{error}"
        );
    }
}

#[test]
fn each_preview_gets_its_own_picture_and_android_plain_arguments() {
    let ids = [format!("{CARD}_Dark_0b45108c"), CARD.to_owned()];
    // GNU's `stat` first: it knows `-f` too, for something else, and writes before it fails.
    let script = format!(
        "echo \"$dir $said\" > ../said\nstat -c %a \"$out\" >> ../said 2>/dev/null || stat -f %Lp \"$out\" >> ../said\necho 'Build log'\necho \"{{\\\"success\\\": true, \\\"results\\\": [{}, {}]}}\"\n",
        result(&ids[0]),
        result(&ids[1])
    );
    let project = Project::new("draws", &script, LIMIT);
    let job = project.job(&[
        ("Card", Own::Bare),
        ("Dark", Own::Name("Dark".into())),
        ("Card2", Own::Unnamed),
    ]);
    let (drew, folder) = project.draw(&job);
    let folder = folder.unwrap();
    let picture = |id: &str| Drawn::Picture(folder.0.join(format!("{id}.png")));
    assert_eq!(
        drew,
        Ended::Drew(
            vec![
                (("Card".into(), 0), picture(CARD)),
                (("Dark".into(), 0), picture(&ids[0])),
                (("Card2".into(), 0), Drawn::Failed(WHICH.into())),
            ],
            Vec::new()
        )
    );
    let own = project.place.pictures.directory(None).unwrap();
    let said = fs::read_to_string(project.scratch.path().join("said")).unwrap();
    let wanted = format!(
        "{} --no-metrics preview render --daemon --format json --fqn {CARD} --output {} :app -- \
         -Dorg.gradle.daemon.registry.base={} -Dorg.gradle.daemon.idletimeout=600000 \
         -Pandroid.builder.sdkDownload=false\n700\n",
        project.scratch.path().join("proj").display(),
        folder.0.display(),
        own.path().join("gradle").display(),
    );
    assert_eq!(said, wanted);
    assert_eq!(folder.0.parent(), Some(own.path()));
    // The next one has a folder of its own, and oso's goes at its exit.
    let (_, next) = project.draw(&job);
    assert_ne!(next.unwrap().0, folder.0);
    assert_eq!(project.place.groups().len(), 2);
    project.place.remove();
    assert!(!own.path().exists());
}

/// As `android` answered on 2026-12-28 for `@Preview(name = "Light") @PreviewLightDark`: the two of
/// one name are one picture. One it does not know has a reason of its own.
#[test]
fn an_annotations_previews_get_the_pictures_of_their_names() {
    let ids = [
        format!("{CARD}_Dark_d19fbf1f"),
        format!("{CARD}_Light_b29dc7a7"),
    ];
    let script = format!(
        "echo \"{{\\\"success\\\": true, \\\"results\\\": [{}, {}]}}\"\n",
        result(&ids[0]),
        result(&ids[1])
    );
    let project = Project::new("light-dark", &script, LIMIT);
    let named = |name: &str| Own::Name(name.into());
    let job = project.job(&[
        ("Light", named("Light")),
        ("Card · Light", named("Light")),
        ("Card · Dark", named("Dark")),
        ("Card · Tablet", named("Tablet")),
    ]);
    let (drew, folder) = project.draw(&job);
    let folder = folder.unwrap();
    let picture = |id: &str| Drawn::Picture(folder.0.join(format!("{id}.png")));
    assert_eq!(
        drew,
        Ended::Drew(
            vec![
                (("Light".into(), 0), picture(&ids[1])),
                (("Card · Light".into(), 0), picture(&ids[1])),
                (("Card · Dark".into(), 0), picture(&ids[0])),
                (("Card · Tablet".into(), 0), Drawn::Failed(NOT_GIVEN.into())),
            ],
            Vec::new()
        )
    );
}

/// What no preview of the job accounts for comes beside them, sorted by name.
#[test]
fn the_pictures_of_a_librarys_annotation_come_beside_the_known_ones() {
    let ids = ["", "_Light_b29dc7a7", "_Dark_d19fbf1f"].map(|id| format!("{CARD}{id}"));
    let script = format!(
        "echo \"{{\\\"success\\\": true, \\\"results\\\": [{}, {}, {}]}}\"\n",
        result(&ids[0]),
        result(&ids[1]),
        result(&ids[2])
    );
    let project = Project::new("library", &script, LIMIT);
    let (drew, folder) = project.draw(&project.job(&[("Card", Own::Bare)]));
    let folder = folder.unwrap();
    let picture = |id: &str| Drawn::Picture(folder.0.join(format!("{id}.png")));
    let own = vec![(("Card".into(), 0), picture(CARD))];
    let rest = vec![
        (Some("Dark".into()), picture(&ids[2])),
        (Some("Light".into()), picture(&ids[1])),
    ];
    assert_eq!(drew, Ended::Drew(own, rest));
    // None of them is known before, as with no `@Preview` beside the annotation.
    let (drew, _) = project.draw(&project.job(&[]));
    assert!(matches!(&drew, Ended::Drew(own, rest) if own.is_empty() && rest.len() == 3));
    // And an answer of another function gives none.
    let other = script.replace(CARD, "a.CardKt.Other");
    let project = Project::new("library-none", &other, LIMIT);
    let (drew, _) = project.draw(&project.job(&[]));
    assert_eq!(failed(&drew), NO_PICTURE);
}

#[test]
fn a_drawing_that_fails_says_why() {
    let wrong = "echo '* What went wrong:'; echo 'No Java found.'; exit 1\n";
    let project = Project::new("fails", wrong, LIMIT);
    let job = project.job(&[("Card", Own::Bare)]);
    assert_eq!(failed(&project.draw(&job).0), "No Java found.");
    // More than oso reads ends it.
    let endless = Project::new("endless", "yes 'a long line of words'\n", LIMIT);
    let job = endless.job(&[("Card", Own::Bare)]);
    assert!(failed(&endless.draw(&job).0).contains("more than oso reads"));
    let slow = Project::new("slow", "sleep 300\n", Duration::from_millis(200));
    let job = slow.job(&[("Card", Own::Bare)]);
    let begun = Instant::now();
    assert!(failed(&slow.draw(&job).0).contains("was ended"));
    assert!(begun.elapsed() < Duration::from_secs(100));
}

#[test]
fn a_stop_ends_it_and_what_is_not_trusted_never_starts() {
    let project = Project::new("stops", "touch ../started; sleep 300\n", LIMIT);
    let job = project.job(&[("Card", Own::Bare)]);
    let started = project.scratch.path().join("started");
    thread::scope(|scope| {
        let drawing = scope.spawn(|| project.draw(&job).0);
        while !started.exists() {
            thread::sleep(POLL);
        }
        project.handle.stop();
        assert_eq!(drawing.join().unwrap(), Ended::Stopped);
    });
    fs::remove_file(&started).unwrap();
    assert_eq!(project.draw(&job).0, Ended::Stopped, "before it began");
    let other = Project::new("untrusted", "touch ../started\n", LIMIT);
    let job = other.job(&[("Card", Own::Bare)]);
    job.trust.revoke();
    assert!(failed(&other.draw(&job).0).contains("no longer trusted"));
    for project in [&project, &other] {
        assert!(!project.scratch.path().join("started").exists());
    }
}

/// A drawing leaves a renderer in its group. A Gradle leads one of its own and has a log. Both end,
/// and a renderer and a Gradle that oso did not start stay.
#[test]
fn what_a_drawing_left_waiting_ends_and_nothing_else() {
    use super::super::waiting;
    use oso_platform::process::start_time;

    // At once: Linux tells its start up to a second too early, and that of `android` as much.
    let leaves =
        "sleep 300 > /dev/null 2>&1 &\necho $! > ../renderer; echo '{\"success\": true}'\n";
    let project = Project::new("waits", leaves, LIMIT);
    let sleeper = || {
        process::spawn(&Spawn {
            executable: &Executable::from_path("sleep", None).unwrap(),
            args: &["300".into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: true,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap()
    };
    let gone = |child: &mut Child| {
        let until = Instant::now() + PATIENCE;
        while child.try_wait().unwrap().is_none() && Instant::now() < until {
            thread::sleep(POLL);
        }
        child.try_wait().unwrap().is_some()
    };
    let job = project.job(&[("Card", Own::Bare)]);
    let _ = project.draw(&job);
    let renderer = fs::read_to_string(project.scratch.path().join("renderer")).unwrap();
    let renderer: u32 = renderer.trim().parse().unwrap();
    assert!(
        start_time(renderer).unwrap().is_some(),
        "it goes on waiting"
    );

    let home = project.scratch.path().join("home");
    fs::create_dir_all(home.join("preview")).unwrap();
    let names = |pid: u32| fs::write(home.join("preview/daemon.info"), format!("pid={pid}\n"));
    let mut others = sleeper();
    names(others.id()).unwrap();
    let mut gradle = sleeper();
    // As Gradle's own start takes a while.
    thread::sleep(Duration::from_millis(50));
    let version = project.place.register().unwrap().join("8.11.1");
    fs::create_dir(&version).unwrap();
    fs::write(version.join(format!("daemon-{}.out.log", gradle.id())), "").unwrap();
    // It is reaped as it ends, as the system does with one whose parent has gone.
    thread::scope(|scope| {
        let ended = scope.spawn(|| gone(&mut gradle));
        waiting::end_all(&project.place, Some(&home));
        assert!(ended.join().unwrap());
    });
    assert!(others.try_wait().unwrap().is_none(), "not one of oso's");
    assert!(start_time(renderer).unwrap().is_some(), "not the one named");

    names(renderer).unwrap();
    waiting::end_all(&project.place, Some(&home));
    let until = Instant::now() + PATIENCE;
    while start_time(renderer).unwrap().is_some() && Instant::now() < until {
        thread::sleep(POLL);
    }
    assert!(start_time(renderer).unwrap().is_none());
    assert!(others.try_wait().unwrap().is_none());
    others.kill().unwrap();
    others.wait().unwrap();
}

#[test]
fn the_module_is_the_nearest_and_none_is_taken_from_outside_the_project() {
    let project = Project::new("modules", "", LIMIT);
    let root = project.scratch.path().join("proj");
    let file = root.join("app/src/Card.kt");
    assert_eq!(module_of(&file, &root), Ok((root.clone(), ":app".into())));
    // The project's root is below the build: the build is not the person's word.
    assert_eq!(module_of(&file, &root.join("app")), Err(NO_BUILD));
    fs::remove_file(root.join("app/build.gradle")).unwrap();
    assert_eq!(module_of(&file, &root), Err(NO_MODULE));
    let no_program = Tool {
        program: Err(NO_PROGRAM.into()),
        ..Tool::fake(Path::new("none"), project.scratch.path(), LIMIT)
    };
    let job = project.job(&[("Card", Own::Bare)]);
    let drew = draw(
        &job,
        &no_program,
        &project.place,
        &project.handle,
        &mut None,
    );
    assert_eq!(drew, Err(Ended::Failed(NO_PROGRAM.into())));
}
