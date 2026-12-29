//! Tests on commands in the form that Xcode and its compiler write.
//!
//! Must not depend on: Xcode, or files.

use super::*;

const DATA: &str = "/private/tmp/data";
const FOLDERS: fn() -> Folders<'static> = || Folders {
    data: Path::new(DATA),
    products: Path::new("/private/tmp/data/Build/Products/Debug"),
    own: Path::new("/private/tmp/own"),
};

/// An app with a package, which is linked into a part, then a framework, and a widget with both. Last are
/// the two small links that Xcode adds to each app.
const LOG: &str = r"
SwiftDriver Kit normal arm64
    cd /p/Kit
    builtin-SwiftDriver -- /X/swiftc -module-name Kit -enable-batch-mode @/tmp/data/Kit.SwiftFileList -c -incremental -j18 -dependency-scan-serialize-diagnostics-path /tmp/data/I/scan.dia -module-cache-path /tmp/data/M -Xcc -I/tmp/data/I

Ld /tmp/data/Build/Products/Debug/Kit.o normal
    cd /p/Kit
    /X/clang -r -filelist /tmp/data/I/Kit.LinkFileList -o /tmp/data/Build/Products/Debug/Kit.o

Ld /tmp/data/Build/Products/Debug/PackageFrameworks/Kit.framework/Versions/A/Kit normal
    cd /p/Kit
    /X/swiftc -emit-library @/tmp/data/I/Kit-product.LinkFileList -Xlinker @rpath/Kit -Xlinker -dependency_info -Xlinker /tmp/data/I/Kit.dat -o /tmp/data/Build/Products/Debug/PackageFrameworks/Kit.framework/Versions/A/Kit

Ld /tmp/data/Build/Products/Debug/W.appex/Contents/MacOS/W.debug.dylib normal
    cd /p
    /X/clang -dynamiclib -filelist /tmp/data/I/W.LinkFileList -o /tmp/data/Build/Products/Debug/W.appex/Contents/MacOS/W.debug.dylib

Ld /tmp/data/Build/Products/Debug/My\ App.app/Contents/MacOS/My\ App.debug.dylib normal
    cd /p
    /X/clang -dynamiclib -filelist /tmp/data/I/My\ App.LinkFileList -Xlinker -object_path_lto -Xlinker /tmp/data/I/lto.o -Xlinker @loader_path /tmp/data/Build/Products/Debug/PackageFrameworks/Kit.framework/Versions/A/Kit -o /tmp/data/Build/Products/Debug/My\ App.app/Contents/MacOS/My\ App.debug.dylib

Ld /tmp/data/Build/Products/Debug/My\ App.app/Contents/MacOS/__preview.dylib normal
    cd /p
    /X/clang -dynamiclib -Xlinker -install_name -Xlinker @rpath/My\ App.debug.dylib -o /tmp/data/Build/Products/Debug/My\ App.app/Contents/MacOS/__preview.dylib

Ld /tmp/data/Build/Products/Debug/My\ App.app/Contents/MacOS/My\ App normal
    cd /p
    /X/clang -rdynamic -Xlinker -filelist -Xlinker /tmp/data/I/My\ App-ExecutorLinkFileList-normal-arm64.txt /tmp/data/Build/Products/Debug/My\ App.app/Contents/MacOS/My\ App.debug.dylib -o /tmp/data/Build/Products/Debug/My\ App.app/Contents/MacOS/My\ App
";
const LIBRARY: &str =
    "/private/tmp/data/Build/Products/Debug/My App.app/Contents/MacOS/My App.debug.dylib";

fn steps(log: &str) -> Steps {
    let mut steps = Steps::default();
    steps.take(log.as_bytes());
    steps
}

/// The lists of files of [`LOG`].
fn lists(path: &Path) -> Option<String> {
    let list = match path.file_name()?.to_str()? {
        "Kit.LinkFileList" => "/tmp/data/I/Bird.o\n/tmp/data/I/Egg.o\n",
        "Kit-product.LinkFileList" => "/tmp/data/Build/Products/Debug/Kit.o",
        "W.LinkFileList" => "/tmp/data/I/W.o\n/tmp/data/I/Card.o\n",
        "My App.LinkFileList" => "/tmp/data/I/Card.o\n/tmp/data/I/Main.o\n",
        "My App-ExecutorLinkFileList-normal-arm64.txt" => "/X/lib/libPreviewsJITStubExecutor.a\n",
        _ => return None,
    };
    Some(list.to_owned())
}

fn planned(log: &str, object: &str) -> Option<Plan> {
    links(
        &steps(log),
        Path::new(object),
        Path::new(LIBRARY),
        FOLDERS(),
        &lists,
    )
}

#[test]
fn the_compiler_is_asked_for_each_files_command() {
    let steps = steps(LOG);
    let asked = asks(&steps, "Kit", FOLDERS()).unwrap();
    assert_eq!(
        (asked.program.as_str(), asked.dir.as_path()),
        ("swiftc", Path::new("/p/Kit"))
    );
    let want = "-module-name Kit @/tmp/data/Kit.SwiftFileList -c -j18 -dependency-scan-serialize-diagnostics-path /private/tmp/own/I/scan.dia \
                -module-cache-path /tmp/data/M -Xcc -I/tmp/data/I -disable-batch-mode -driver-print-jobs";
    assert_eq!(asked.args.join(" "), want);
    assert_eq!(asks(&steps, "Other", FOLDERS()), None);
    for list in ["@/etc/list", "@/tmp/data/../x", "@list"] {
        let log = LOG.replace("@/tmp/data/Kit.SwiftFileList", list);
        assert_eq!(asks(&self::steps(&log), "Kit", FOLDERS()), None, "{list}");
    }
}

#[test]
fn nothing_is_asked_that_may_write_into_the_build() {
    let scan = "-dependency-scan-serialize-diagnostics-path /tmp/data/I/scan.dia";
    for new in [
        "",
        "-dependency-scan-serialize-diagnostics-path /tmp/elsewhere/scan.dia",
        &format!("{scan} {scan}"),
        &format!("{scan} -new-path /tmp/data/I/new"),
        &format!("{scan} -new-path /private/tmp/data/I/new"),
        &format!("{scan} -new=/tmp/data/I/new"),
        &format!("{scan} -Xcc -MF -Xcc /tmp/data/I/new"),
        &format!("{scan} /tmp/data/../data/new"),
    ] {
        let log = LOG.replace(scan, new);
        assert_ne!(log, LOG);
        assert_eq!(asks(&steps(&log), "Kit", FOLDERS()), None, "{new}");
    }
}

const JOBS: &str = "/X/swift-frontend -frontend -c -primary-file '/tmp/p/My Card.swift' /tmp/p/Main.swift \
    -emit-dependencies-path /tmp/data/I/Card.d -serialize-diagnostics-path /tmp/data/I/Card.dia -module-name A \
    -emit-localized-strings -emit-localized-strings-path /tmp/data/I \
    -load-resolved-plugin '/X/a.dylib#/X/b#C' -index-store-path /tmp/data/Index -index-system-modules -o /tmp/data/I/Card.o \
    -index-unit-output-path /Card.o\n\
    /X/swift-frontend -frontend -c /tmp/p/My\\ Card.swift -primary-file /tmp/p/Main.swift -o /tmp/data/I/Main.o\n";

fn compiled(said: &str) -> Option<(Step, PathBuf)> {
    let file = Path::new("/private/tmp/p/My Card.swift");
    compile(said, Path::new("/p"), file, FOLDERS())
}

#[test]
fn one_file_is_compiled_and_writes_beside_the_build() {
    let (step, object) = compiled(JOBS).unwrap();
    assert_eq!(object, Path::new("/tmp/data/I/Card.o"));
    assert_eq!(step.program, "swift-frontend");
    let want = [
        "-frontend",
        "-c",
        "-primary-file",
        "/tmp/p/My Card.swift",
        "/tmp/p/Main.swift",
        "-emit-dependencies-path",
        "/private/tmp/own/I/Card.d",
        "-serialize-diagnostics-path",
        "/private/tmp/own/I/Card.dia",
        "-module-name",
        "A",
        "-emit-localized-strings",
        "-emit-localized-strings-path",
        "/private/tmp/own/I",
        "-load-resolved-plugin",
        "/X/a.dylib#/X/b#C",
        "-o",
        "/private/tmp/own/I/Card.o",
    ];
    assert_eq!(step.args, want);
}

#[test]
fn a_compile_that_is_not_surely_known_is_left_to_xcode() {
    assert!(compiled(&JOBS.replace("My Card", "Other")).is_none());
    assert!(
        compiled(&format!("{JOBS}{JOBS}")).is_none(),
        "two of one file"
    );
    for (old, new) in [
        ("swift-frontend -frontend -c", "sh -frontend -c"),
        ("-frontend -c -primary", "-frontend -interpret -primary"),
        ("/tmp/data/I/Card.o", "/tmp/elsewhere/Card.o"),
        ("/tmp/data/I/Card.d ", "/tmp/data/../Card.d "),
        ("-module-name A", "-emit-module"),
        (
            "-module-name A",
            "-supplementary-output-file-map /tmp/data/m",
        ),
        ("-module-name A", "-o /tmp/data/I/2.o"),
        ("-module-name A", "-new-path /tmp/data/I/new"),
        ("-module-name A", "-new=/tmp/data/I/new"),
        ("-module-name A", "$(rm)"),
    ] {
        let said = JOBS.replacen(old, new, 1);
        assert_ne!(said, JOBS);
        assert!(compiled(&said).is_none(), "{new}");
    }
}

#[test]
fn a_file_of_the_app_goes_into_its_library_alone() {
    let plan = planned(LOG, "/tmp/data/I/Card.o").unwrap();
    let new = "/private/tmp/own/Build/Products/Debug/My App.app/Contents/MacOS/My App.debug.dylib";
    let library = LIBRARY.strip_prefix("/private").unwrap();
    assert_eq!(plan.libraries, [(library.into(), new.into())]);
    let [link] = plan.links.as_slice() else {
        panic!("{plan:?}")
    };
    let (list, files) = link.list.clone().unwrap();
    assert_eq!(list, Path::new("/private/tmp/own/I/My App.LinkFileList"));
    assert_eq!(files, "/private/tmp/own/I/Card.o\n/tmp/data/I/Main.o\n");
    assert_eq!(link.step.after("-filelist"), list.to_str());
    assert_eq!(link.step.after("-o"), Some(new));
    let args = link.step.args.join(" ");
    assert!(
        args.contains("-object_path_lto -Xlinker /private/tmp/own/I/lto.o -Xlinker @loader_path"),
        "{args}"
    );
    // What it only reads stays the build's.
    assert!(args.contains(
        " /tmp/data/Build/Products/Debug/PackageFrameworks/Kit.framework/Versions/A/Kit "
    ));
}

#[test]
fn a_file_of_a_package_goes_into_its_framework() {
    let plan = planned(LOG, "/private/tmp/data/I/Bird.o").unwrap();
    let [part, framework] = plan.links.as_slice() else {
        panic!("{plan:?}")
    };
    assert_eq!(
        part.list.as_ref().unwrap().1,
        "/private/tmp/own/I/Bird.o\n/tmp/data/I/Egg.o\n"
    );
    let own = "/private/tmp/own/Build/Products/Debug";
    assert_eq!(part.step.after("-o"), Some(format!("{own}/Kit.o").as_str()));
    let (list, files) = framework.list.clone().unwrap();
    assert_eq!(files, format!("{own}/Kit.o\n"));
    let args = &framework.step.args;
    assert!(args.contains(&format!("@{}", list.display())));
    assert!(
        args.contains(&"@rpath/Kit".into()) && args.contains(&"/private/tmp/own/I/Kit.dat".into())
    );
    let inside = "PackageFrameworks/Kit.framework/Versions/A/Kit";
    let library = format!("/tmp/data/Build/Products/Debug/{inside}");
    assert_eq!(
        plan.libraries,
        [(library.into(), format!("{own}/{inside}").into())]
    );
}

/// The app's own library is linked again too, so a picture would come: of the old code in the other.
#[test]
fn changed_code_in_a_library_that_is_not_replaced_is_left_to_xcode() {
    let list = "-filelist /tmp/data/I/My\\ App.LinkFileList";
    let with = |output: &str, list: &str| {
        let other = format!(
            "\nLd {output} normal\n    cd /tmp/app\n    /X/clang -dynamiclib {list} -o {output}\n"
        );
        planned(&format!("{LOG}{other}"), "/tmp/data/I/Card.o")
    };
    let planned_with = |output: &str| with(output, list);
    let products = "/tmp/data/Build/Products/Debug";
    for output in [
        "libKit.dylib",
        "Own.framework/Versions/A/Own",
        "My\\ App.app/Contents/Frameworks/libKit.dylib",
    ] {
        assert_eq!(
            planned_with(&format!("{products}/{output}")),
            None,
            "{output}"
        );
    }
    // However the changed file is named, and if it is not known.
    let output = format!("{products}/libKit.dylib");
    for list in [
        "-Xlinker -filelist -Xlinker /tmp/data/I/My\\ App.LinkFileList",
        "@/tmp/data/I/My\\ App.LinkFileList",
        "/tmp/data/I/Card.o",
        "-filelist /tmp/data/I/Unread.LinkFileList",
        "-filelist /tmp/elsewhere/My\\ App.LinkFileList",
    ] {
        assert_eq!(with(&output, list), None, "{list}");
    }
    assert!(with(&output, "/tmp/data/I/Main.o").is_some());
    for output in [
        "W.appex/Contents/MacOS/W.debug.dylib",
        "My\\ App.app/Contents/PlugIns/W.appex/Contents/MacOS/W",
        "My\\ App.app/Contents/XPCServices/S.xpc/Contents/MacOS/S",
        "Tests.xctest/Contents/MacOS/Tests",
        "Other.app/Contents/MacOS/Other.debug.dylib",
    ] {
        let plan = planned_with(&format!("{products}/{output}")).unwrap();
        assert_eq!(plan.libraries.len(), 1, "{output}");
    }
}

#[test]
fn a_link_that_is_not_surely_known_is_left_to_xcode() {
    assert!(
        planned(LOG, "/tmp/data/I/None.o").is_none(),
        "in no library"
    );
    assert!(
        planned(LOG, "/tmp/data/I/W.o").is_none(),
        "in a widget alone"
    );
    for (old, new) in [
        ("-Xlinker -object_path_lto", "-Xlinker -map"),
        ("/tmp/data/I/lto.o", "/tmp/lto.o"),
        ("@loader_path", "-new_path -Xlinker /tmp/data/I/new"),
        (
            "-filelist /tmp/data/I/My\\ App",
            "-filelist /tmp/x/My\\ App",
        ),
        ("I/My\\ App.LinkFileList", "I/Unreadable"),
        (
            "-dynamiclib -filelist /tmp/data/I/My\\ App",
            "-dynamiclib /tmp/data/I/My\\ App",
        ),
    ] {
        let log = LOG.replace(old, new);
        assert_ne!(log, LOG);
        assert!(planned(&log, "/tmp/data/I/Card.o").is_none(), "{new}");
    }
}
