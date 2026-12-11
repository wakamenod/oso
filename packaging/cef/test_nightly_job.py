"""Tests for nightly/nightly.py: whole runs against a fake Host that plays every command, read
and clock. Nothing is built, fetched, pushed or notified; files go to a temporary folder.

Run: python3 -I -B -m unittest discover -s packaging/cef
"""

import datetime
import io
import os
import shutil
import sys
import tarfile
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "nightly"))
import ancestry  # noqa: E402
import nightly  # noqa: E402

LOCAL = datetime.timezone(datetime.timedelta(hours=9))
NIGHT = datetime.datetime(2026, 12, 20, 2, 0, tzinfo=LOCAL)
OWN = "160.0.2+g958fac9+chromium-160.0.8195.7"
HEAD = "1a2b3c4" + "d" * 33
DEPOT = "2e69d29" + "5" * 33
NEW = f"160.0.5+g{HEAD[:7]}+chromium-160.0.8195.20"
# A stand-in for API 15800's hash: the job only compares the two places that hold it.
DIGEST = "ab" * 20
LIST_URL = "https://raw.githubusercontent.com/owner/oso/cef-builds/cef-builds.txt"
SHA = "a" * 64


def cdn_line(version):
    address = "https://cef-builds.spotifycdn.com/" + f"cef_binary_{version}_macosarm64_minimal.tar.bz2".replace("+", "%2B")
    return f"cef {version} 13300 15800 {address} 1000 {'0' * 64} 2026-11-25T05:31:04Z 2026-11-30T13:06:40Z\n"


def self_line(version, expires="2027-01-10"):
    return (f"self {version} 13300 15800 cef_binary_{version}_macosarm64_minimal.tar.bz2 1000 "
            f"{SHA} 2026-12-11T05:17:54Z {expires}\n")


SELF_LIST = ("# CEF builds made by oso's maintainers.\n#\n" + nightly.FORMAT_LINE + "\n#\n"
             "# CEF branch 8195, commit 958fac9a; its record is self-built/x.md.\n" + self_line(OWN))


def make_tarball(path, version):
    root = f"cef_binary_{version}_macosarm64_minimal/"
    chromium = version.rsplit("+chromium-", 1)[1].split(".")
    files = {
        "include/cef_version.h": f'#define CEF_VERSION "{version}"\n' + "".join(
            f"#define CHROME_VERSION_{p} {v}\n" for p, v in zip(("MAJOR", "MINOR", "BUILD", "PATCH"), chromium)),
        "include/cef_api_versions.h": "#define CEF_API_VERSION_MIN CEF_API_VERSION_13300\n"
                                      "#define CEF_API_VERSION_LAST CEF_API_VERSION_15800\n",
        nightly.FRAMEWORK: "a library",
    }
    with tarfile.open(path, mode="w:bz2") as tar:
        for name, text in files.items():
            data = text.encode()
            info = tarfile.TarInfo(root + name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))


class FakeHost:
    def __init__(self, test):
        self.test = test
        self.clock = NIGHT
        self.calls = []
        self.notes = []
        self.slept = []
        self.pmset = "Now drawing from 'AC Power'\n"
        self.idle = 3600
        self.loadavg = (1.0, 18)
        self.failing = {}
        self.automate = [(0, "")]
        self.open_prs = ""
        self.taken = False
        self.fetches = {}

    def now(self):
        return self.clock

    def sleep(self, seconds):
        self.slept.append(seconds)
        self.clock += datetime.timedelta(seconds=seconds)

    def free(self, path):
        return 500 * nightly.GB

    def load(self):
        return self.loadavg

    def pid(self):
        return 4242

    def alive(self, pid):
        return pid == 777

    def notify(self, text):
        self.notes.append(text)

    def remove_tree(self, path):
        shutil.rmtree(path)

    def spawn(self, argv, env=None):
        self.calls.append(argv)

    def fetch(self, url):
        if url in self.fetches:
            return self.fetches[url]
        raise ancestry.AncestryError(f"offline: {url}")

    def run(self, argv, cwd=None, env=None, log=None, stdin=None):
        self.calls.append(argv)
        self.test.assertNotIn("CLAUDECODE", env or {})
        status, text = self.answer(list(argv), cwd)
        if log:
            with open(log, "a", encoding="utf-8") as f:
                f.write(text)
            return status, ""
        return status, text

    def answer(self, argv, cwd):
        name = os.path.basename(argv[0])
        for key, status in self.failing.items():
            if key in " ".join(argv):
                return status, f"{key} failed\n"
        if name == "pmset":
            return 0, self.pmset
        if name == "ioreg":
            return 0, f'  |   "HIDIdleTime" = {self.idle * 10**9}\n'
        if name == "git":
            return self.git(argv, cwd)
        if name == "gh":
            if argv[1:3] == ["pr", "list"]:
                return 0, self.open_prs
            if argv[1:3] == ["pr", "create"]:
                return 0, "https://github.com/owner/oso/pull/9\n"
        if name == "python3":
            script = os.path.basename(argv[1])
            if script == "automate-git.py":
                status, text = self.automate.pop(0) if len(self.automate) > 1 else self.automate[0]
                return status, text
            if script == "gclient_hook.py":
                return 0, ""
            if script == "make_distrib.py":
                out = next(a.split("=", 1)[1] for a in argv if a.startswith("--output-dir="))
                os.makedirs(out)
                make_tarball(os.path.join(out, f"cef_binary_{NEW}_macosarm64_minimal.tar.bz2"), NEW)
                return 0, ""
        if name in ("autoninja", "ceftests"):
            return 0, ""
        if name == "tar":
            # tarfile in place of the system's tar, which differs on Windows.
            with tarfile.open(argv[2], mode="r:bz2") as tar:
                if argv[1] == "-tjf":
                    return 0, "".join(m.name + ("/" if m.isdir() else "") + "\n" for m in tar)
                if argv[1] == "-xjf":
                    tar.extract(argv[5], path=argv[4])
                    return 0, ""
        if name == "lipo":
            return 0, "arm64\n"
        if name == "vtool":
            return 0, "Load command 9\n      cmd LC_BUILD_VERSION\n    minos 13.0\n      sdk 27.2\n"
        if name == "du":
            return 0, "1000\tout\n"
        if name == "sw_vers":
            return 0, "26.7.1\n" if argv[1] == "-productVersion" else "25G241\n"
        if name == "xcodebuild":
            if argv[1] == "-version":
                return 0, "Xcode 27.2\nBuild version 27B52\n"
            return 0, "Build Version: 27B47\nStatus: installed\n"
        if name == "xcrun":
            return 0, "27.2\n" if argv[1] == "--show-sdk-version" else "26B118\n"
        if name == "scutil":
            return 0, "Test Mac\n"
        self.test.fail(f"unexpected command {argv}")

    def git(self, argv, cwd):
        args = argv[1:]
        while args[0] == "-c":
            args = args[2:]
        sub = args[0]
        if sub in ("fetch", "checkout", "clean", "switch", "add", "commit", "push"):
            return 0, ""
        if sub == "remote":
            return 0, "https://github.com/owner/oso.git\n"
        if sub == "ls-remote":
            if args[2] == "https://github.com/chromiumembedded/cef.git":
                return 0, f"{HEAD}\trefs/heads/8195\n{'f' * 40}\trefs/heads/master\n"
            return 0, (f"{'9' * 40}\t{args[3]}\n" if self.taken else "")
        if sub == "rev-parse":
            if args[1].endswith("^{commit}"):
                return 0, DEPOT + "\n"
            return 0, (DEPOT if cwd.endswith("depot_tools") else HEAD) + "\n"
        if sub == "status":
            return 0, ""
        if sub == "show":
            return 0, "2026-12-19\n" if args[1] == "-s" else "# automate-git.py\n"
        if sub == "log":
            return 0, "1a2b3c4 Update to Chromium version 160.0.8195.20 `x`\n"
        self.test.fail(f"unexpected git {args}")


class JobTest(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="nightly-test.")
        self.addCleanup(shutil.rmtree, self.root)
        self.host = FakeHost(self)
        self.host.fetches = {
            LIST_URL: cdn_line("158.0.6+g23f1736+chromium-158.0.8127.89").encode(),
            f"{ancestry.DASH}/fetch_releases?channel=Stable&platform=Mac&num=1":
                b'[{"version": "160.0.8195.19", "hashes": {"chromium": "' + b"c" * 40 + b'"}}]',
            f"https://raw.githubusercontent.com/chromiumembedded/cef/{HEAD}/CHROMIUM_BUILD_COMPATIBILITY.txt":
                f"{{'chromium_checkout': 'refs/tags/160.0.8195.20', 'depot_tools_checkout': '{DEPOT[:7]}'}}".encode(),
        }
        files = {
            "oso/crates/oso-browser/src/loader.rs": "pub const API_VERSION: i32 = 15800;\n",
            "oso/crates/oso-browser/src/capi/api_versions.rs":
                f'pub const CEF_API_HASH_15800: &[u8; 41] = b"{DIGEST}\\0";\n',
            "oso/packaging/macos/browser-bundle.sh": f"list_url={LIST_URL}\n",
            "oso/packaging/cef/self-builds.txt": SELF_LIST,
            # As the first record, made by hand, writes its toolchain.
            f"oso/packaging/cef/self-built/{OWN}.md":
                "- Xcode 27.2 (27B52), macOS SDK 27.2 (26B118).\n- Metal Toolchain 27B47.\n",
            "src/cef/CHROMIUM_BUILD_COMPATIBILITY.txt":
                f"{{'chromium_checkout': 'refs/tags/160.0.8195.20', 'depot_tools_checkout': '{DEPOT[:7]}'}}",
            "src/cef/cef_api_versions.json": f'{{"hashes": {{"15800": {{"mac": "{DIGEST}"}}}}}}',
            f"src/chromium/src/{nightly.OUT}/args.gn":
                "is_official_build=true\nalternate_cdm_storage_id_key=\"secretish\"\ntarget_cpu=\"arm64\"\n",
            "nightly/config": "gh /opt/homebrew/bin/gh\n",
        }
        for path, text in files.items():
            full = os.path.join(self.root, path)
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "w", encoding="utf-8") as f:
                f.write(text)
        os.makedirs(os.path.join(self.root, "src", "chromium", "src", "cef"))
        os.makedirs(os.path.join(self.root, "src", "depot_tools"))

    def job(self, anytime=False):
        return nightly.Job(self.host, self.root, anytime=anytime)

    def status(self):
        with open(os.path.join(self.root, "nightly", "status"), encoding="utf-8") as f:
            return f.read()

    def clone_file(self, *parts):
        with open(os.path.join(self.root, "oso", "packaging", "cef", *parts), encoding="utf-8") as f:
            return f.read()

    def failures(self):
        path = os.path.join(self.root, "nightly", "failures")
        if not os.path.exists(path):
            return ""
        with open(path, encoding="utf-8") as f:
            return f.read()

    def gh_calls(self, verb):
        return [c for c in self.host.calls if os.path.basename(c[0]) == "gh" and c[2] == verb]

    def test_outside_the_window_does_nothing(self):
        self.host.clock = NIGHT.replace(hour=9)
        self.assertEqual(self.job().run(), 0)
        self.assertIn("skip missed window", self.status())
        self.assertFalse(os.path.exists(os.path.join(self.root, "nightly", "runs")))

    def test_by_hand_the_window_does_not_count(self):
        self.host.clock = NIGHT.replace(hour=9)
        self.host.idle = 0
        self.host.open_prs = "cef-self/x-20261219\nother\n"
        self.assertEqual(self.job(anytime=True).run(), 0)
        self.assertIn("wait", self.status())

    def test_skips(self):
        cases = [("pmset", "Now drawing from 'Battery Power'\n", "on battery"),
                 ("loadavg", (12.0, 18), "busy (load 12.0 on 18 cores)")]
        for attr, value, reason in cases:
            self.host = FakeHost(self)
            setattr(self.host, attr, value)
            self.job().run()
            self.assertIn(f"skip {reason}", self.status())

    def test_waits_while_the_machine_is_in_use(self):
        self.host.clock = NIGHT.replace(hour=4, minute=40)
        self.host.idle = 10
        self.job().run()
        self.assertEqual(self.host.slept, [nightly.WAIT_SECONDS])
        self.assertIn("skip machine in use", self.status())

    def test_a_live_lock_skips_and_a_stale_one_is_taken(self):
        lock = os.path.join(self.root, "nightly", "lock")
        os.makedirs(lock)
        with open(os.path.join(lock, "pid"), "w", encoding="ascii") as f:
            f.write("777\n")
        self.job().run()
        self.assertIn("another run holds the lock", self.status())
        with open(os.path.join(lock, "pid"), "w", encoding="ascii") as f:
            f.write("778\n")
        self.host.open_prs = "cef-self/x\n"
        self.job().run()
        self.assertIn("wait", self.status())
        self.assertFalse(os.path.exists(lock))

    def test_a_stale_check_is_told(self):
        with open(os.path.join(self.root, "nightly", "last-check"), "w", encoding="ascii") as f:
            f.write("2026-12-15T17:00:00Z\n")
        self.host.open_prs = "cef-self/x\n"
        self.job().run()
        self.assertEqual(self.host.notes, ["No check of CEF has run for 4 days."])

    def test_a_moved_pin_builds_and_opens_a_pull_request(self):
        self.assertEqual(self.job().run(), 0, self.status())
        self.assertIn("build the pin moved from 160.0.8195.7 to 160.0.8195.20: "
                      "https://github.com/owner/oso/pull/9", self.status())
        listing = self.clone_file("self-builds.txt")
        self.assertIn(f"self {NEW} 13300 15800 ", listing)
        self.assertNotIn(f"self {OWN}", listing)
        self.assertTrue(listing.startswith("# CEF builds made by oso's maintainers."))
        self.assertFalse(os.path.exists(os.path.join(self.root, "oso", "packaging", "cef", "self-built", f"{OWN}.md")))
        record = self.clone_file("self-built", f"{NEW}.md")
        for part in [f"commit\n  `{HEAD}` (committed 2026-12-19)", "tag `160.0.8195.20`",
                     f"`{DEPOT[:7]}`", "alternate_cdm_storage_id_key=<CEF's fixed value",
                     "Xcode 27.2 (27B52), macOS SDK 27.2 (26B118)", "Metal Toolchain 27B47",
                     "no earlier tarball here",
                     f"gives `{DIGEST}`", "**Not run**", "`minos` 13.0, SDK 27.2"]:
            self.assertIn(part, record)
        self.assertNotIn("secretish", record)
        self.assertNotIn("$", record.replace("${", ""))
        self.assertNotIn(self.root, record)
        create = self.gh_calls("create")[0]
        # 02:00 here is the 19th in UTC, the day BUILT names.
        self.assertIn(f"cef-self/{NEW.replace('+', '-')}-20261219", create)
        with open(create[create.index("--body-file") + 1], encoding="utf-8") as f:
            body = f.read()
        self.assertIn("Chromium 160.0.8195.7 to 160.0.8195.20", body)
        self.assertIn("`1a2b3c4` `Update to Chromium version 160.0.8195.20 'x'`", body)
        self.assertIn("Merge by hand", body)
        self.assertNotIn("toolchain changed", body)
        pushes = [c for c in self.host.calls if c[0] == "git" and "push" in c]
        self.assertEqual(len(pushes), 1)
        self.assertNotIn("--force", pushes[0])
        self.assertTrue(any(c[:2] == ["caffeinate", "-i"] for c in self.host.calls))
        self.assertTrue(os.path.exists(os.path.join(self.root, "dist", f"cef_binary_{NEW}_macosarm64_minimal.tar.bz2")))
        self.assertEqual(self.host.notes, [])

    def test_a_missing_metal_toolchain_asks_for_a_person(self):
        self.host.failing = {"-showComponent": 1}
        self.assertEqual(self.job().run(), 1)
        self.assertIn("xcodebuild -downloadComponent MetalToolchain", self.host.notes[0])
        self.assertEqual(self.failures(), "")
        self.assertFalse(any(os.path.basename(c[0]) == "python3" for c in self.host.calls))

    def test_a_changed_toolchain_is_named(self):
        with open(os.path.join(self.root, "oso", "packaging", "cef", "self-built", f"{OWN}.md"), "w",
                  encoding="utf-8") as f:
            f.write("- Xcode 27.1 (27A1), macOS SDK 27.1 (26A1).\n- Metal Toolchain 27B47.\n")
        self.job().run()
        with open(self.gh_calls("create")[0][-1], encoding="utf-8") as f:
            self.assertIn("the toolchain changed since the record of", f.read())

    def test_the_version_manager_stop_alone_is_accepted(self):
        self.host.automate = [(1, '-------- Running "python3 /x/version_manager.py -a" in "/x"...\nTraceback\n')]
        self.assertEqual(self.job().run(), 0, self.status())
        self.assertIn("stopped at its release maintainers' check",
                      self.clone_file("self-built", f"{NEW}.md"))

    def test_a_failed_fetch_is_tried_once_more(self):
        self.host.automate = [(1, '-------- Running "gclient sync" in "/x"...\n'), (0, "")]
        self.assertEqual(self.job().run(), 0, self.status())
        self.assertEqual(self.host.slept, [nightly.FETCH_RETRY_SECONDS])

    def test_failures_count_and_then_block(self):
        self.host.failing = {"autoninja": 1}
        self.assertEqual(self.job().run(), 1)
        self.assertEqual(self.failures(), "8195@160.0.8195.20 1\n")
        self.assertIn("compile failed", self.host.notes[0])
        self.job().run()
        self.assertEqual(self.failures(), "8195@160.0.8195.20 2\n")
        self.assertIn("stopped until it changes", self.host.notes[1])
        self.job().run()
        self.assertIn("blocked 2 builds of 8195@160.0.8195.20 failed", self.status())
        self.assertEqual(len(self.gh_calls("create")), 0)

    def test_a_branch_on_github_already_is_not_pushed(self):
        self.host.taken = True
        self.assertEqual(self.job().run(), 1)
        self.assertIn("on GitHub already", self.status())
        self.assertFalse(any(c[0] == "git" and "push" in c for c in self.host.calls))
        self.assertEqual(self.failures(), "")

    def test_a_record_naming_this_mac_is_not_proposed(self):
        args = os.path.join(self.root, "src", "chromium", "src", nightly.OUT, "args.gn")
        with open(args, "a", encoding="utf-8") as f:
            f.write(f'some_dir="{self.root}/x"\n')
        self.assertEqual(self.job().run(), 1)
        self.assertIn("names this Mac", self.status())
        self.assertEqual(len(self.gh_calls("create")), 0)

    def test_an_api_hash_other_than_osos_stops(self):
        with open(os.path.join(self.root, "src", "cef", "cef_api_versions.json"), "w", encoding="utf-8") as f:
            f.write('{"hashes": {"15800": {"mac": "' + "0" * 40 + '"}}}')
        self.assertEqual(self.job().run(), 1)
        self.assertIn("API 15800's hash", self.status())

    def test_low_disk_skips_without_a_failure(self):
        self.host.free = lambda path: 10 * nightly.GB
        self.assertEqual(self.job().run(), 0)
        self.assertIn("skip low disk: 10 GB free, 60 GB needed", self.status())
        self.assertEqual(self.failures(), "")

    def test_the_cdn_as_new_proposes_removal(self):
        self.host.fetches[LIST_URL] = cdn_line("160.0.4+gabcdef0+chromium-160.0.8195.20").encode()
        self.assertEqual(self.job().run(), 0, self.status())
        listing = self.clone_file("self-builds.txt")
        self.assertNotIn("self ", listing.replace("# self VERSION", ""))
        self.assertFalse(os.path.exists(os.path.join(self.root, "oso", "packaging", "cef", "self-built", f"{OWN}.md")))
        self.assertIn(f"cef-self-remove/{OWN.replace('+', '-')}", self.gh_calls("create")[0])
        self.assertFalse(any(os.path.basename(c[0]) == "autoninja" for c in self.host.calls))


    def test_run_folders_have_no_colons_and_old_ones_go(self):
        runs = os.path.join(self.root, "nightly", "runs")
        os.makedirs(os.path.join(runs, "20261101T170000Z"))
        os.makedirs(os.path.join(runs, "20261210T170000Z"))
        self.host.open_prs = "cef-self/x\n"
        self.job().run()
        self.assertEqual(sorted(os.listdir(runs)), ["20261210T170000Z", "20261219T170000Z"])


class PartsTest(unittest.TestCase):
    def test_window(self):
        self.assertTrue(nightly.in_window(NIGHT.replace(hour=1, minute=30)))
        self.assertFalse(nightly.in_window(NIGHT.replace(hour=5)))
        self.assertFalse(nightly.in_window(NIGHT.replace(hour=1, minute=29)))

    def test_version_manager_stop(self):
        self.assertTrue(nightly.version_manager_stop('-------- Running "a" in "x"\n-------- Running "py /c/tools/version_manager.py -a" in "y"...\n'))
        self.assertFalse(nightly.version_manager_stop('-------- Running "py /c/tools/version_manager.py -a" in "y"\n-------- Running "gclient sync" in "z"\n'))
        self.assertFalse(nightly.version_manager_stop("nothing ran\n"))

    def test_repo_slug(self):
        self.assertEqual(nightly.repo_slug("https://github.com/owner/oso.git"), "owner/oso")
        self.assertEqual(nightly.repo_slug("git@github.com:owner/oso"), "owner/oso")
        with self.assertRaises(nightly.JobError):
            nightly.repo_slug("https://example.com/owner/oso.git")

    def test_file_list_note(self):
        a = ["d/", "d/x", "d/y"]
        self.assertEqual(nightly.file_list_note(a, ["e/", "e/x", "e/y"]), "the same paths as the previous build's")
        self.assertEqual(nightly.file_list_note(a, ["e/x", "e/z"]), "paths added: y; removed: z")


if __name__ == "__main__":
    unittest.main()
