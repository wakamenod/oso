"""The nightly self-built CEF job (ADR 0267, decisions 1 to 4).

launch.sh runs it from the job's own clone of oso, at origin/main, in a clean environment:

    /usr/bin/python3 -I nightly.py run --root ~/cef-build [--anytime]

One run: skip unless the night allows it (decision 2), decide (trigger.py), and then nothing,
a pull request that removes the self line, or a build up to a pull request (decisions 3, 4).
It writes ROOT/nightly/status (one line), a folder of logs per run, and tells the author of
what needs a person with a macOS notification. `--anytime` is a run by hand: it skips the
start window and the idle wait, not the other checks.

Everything that touches the world goes through `Host`, which tests replace: commands, HTTPS
reads, the clock, sleeping, the disk, the load and the notification.
"""

import argparse
import datetime
import getpass
import hashlib
import importlib
import json
import os
import re
import shutil
import socket
import string
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
# -I leaves the script's folder off sys.path from Python 3.11; this clone is the job's own.
sys.path[:0] = [HERE, os.path.dirname(HERE)]

import ancestry  # noqa: E402
import trigger  # noqa: E402

cef_list = importlib.import_module("list")

GB = 10**9
WINDOW = (datetime.time(1, 30), datetime.time(5, 0))
IDLE_SECONDS = 15 * 60
WAIT_SECONDS = 15 * 60
FREE_INCREMENTAL = 60 * GB
FREE_FRESH = 200 * GB
OUT_MAX = 150 * GB
KEEP_DAYS = 30
STALE_DAYS = 3
FETCH_RETRY_SECONDS = 600
SMOKE_FILTER = "VersionTest.*:ParseURLTest.*:ValuesTest.*:CommandLineTest.*:StringTest.*"
OUT = "out/Release_GN_arm64"
FRAMEWORK = "Release/Chromium Embedded Framework.framework/Chromium Embedded Framework"
SECRET_ARG = "alternate_cdm_storage_id_key"
FORMAT_LINE = "# self VERSION API_MIN API_LAST FILE SIZE SHA256 BUILT EXPIRES"
BASE_PATH = "/usr/bin:/bin:/usr/sbin:/sbin"


class JobError(Exception):
    """Stops the run. `kind`: `build` counts as a failure of the target; `person` needs the
    author (notified each time); `skip` is a routine stop."""

    def __init__(self, message, kind="build"):
        super().__init__(message)
        self.kind = kind


class Host:
    """The world, for the real job."""

    def run(self, argv, cwd=None, env=None, log=None, stdin=None):
        """Runs `argv`; returns (status, output). With `log`, output goes to that file."""
        if log:
            with open(log, "ab") as out:
                done = subprocess.run(argv, cwd=cwd, env=env, stdout=out,
                                      stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
            return done.returncode, ""
        done = subprocess.run(argv, cwd=cwd, env=env, capture_output=True, text=True,
                              input=stdin, stdin=None if stdin is not None else subprocess.DEVNULL)
        return done.returncode, done.stdout + done.stderr

    def spawn(self, argv, env=None):
        subprocess.Popen(argv, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                         stderr=subprocess.DEVNULL)

    def fetch(self, url):
        return ancestry.curl_fetch(url)

    def now(self):
        return datetime.datetime.now().astimezone()

    def sleep(self, seconds):
        time.sleep(seconds)

    def free(self, path):
        return shutil.disk_usage(path).free

    def load(self):
        return os.getloadavg()[0], os.cpu_count() or 1

    def pid(self):
        return os.getpid()

    def alive(self, pid):
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return False
        except PermissionError:
            return True
        return True

    def notify(self, text):
        subprocess.run(
            ["/usr/bin/osascript", "-e", "on run argv", "-e",
             'display notification (item 1 of argv) with title "oso CEF nightly"',
             "-e", "end run", text],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            check=False,
        )

    def remove_tree(self, path):
        shutil.rmtree(path)


def utc(when):
    return when.astimezone(datetime.timezone.utc)


def stamp(when):
    return utc(when).strftime("%Y-%m-%dT%H:%M:%SZ")


# A run's folder: UTC time with no colons, which Windows refuses in a path.
RUN_NAME = "%Y%m%dT%H%M%SZ"


def run_name(when):
    return utc(when).strftime(RUN_NAME)


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def dashed(version):
    return version.replace("+", "-")


def in_window(moment):
    return WINDOW[0] <= moment.time() < WINDOW[1]


def on_ac(pmset):
    return "drawing from 'AC Power'" in pmset.splitlines()[0] if pmset else False


def idle_seconds(ioreg):
    m = re.search(r'"HIDIdleTime" = ([0-9]+)', ioreg)
    if not m:
        raise JobError("ioreg gave no HIDIdleTime", "person")
    return int(m.group(1)) // 10**9


def version_manager_stop(log_text):
    """Whether automate-git.py stopped at its release maintainers' check, and nothing else."""
    runs = re.findall(r'^-------- Running "(.*?)" in ', log_text, flags=re.MULTILINE)
    return bool(runs) and runs[-1].endswith("version_manager.py -a")


def args_gn(text):
    """args.gn with the one secret-shaped value left out, as the first record does."""
    lines = []
    for line in text.splitlines():
        if line.split("=", 1)[0].strip() == SECRET_ARG:
            line = f"{SECRET_ARG}=<CEF's fixed value, from cef/tools/gn_args.py>"
        lines.append(line)
    return "\n".join(lines)


def api_hash_of_bindings(text, api):
    m = re.search(rf'CEF_API_HASH_{api}: &\[u8; 41\] = b"([0-9a-f]{{40}})\\0";', text)
    if not m:
        raise JobError(f"oso's bindings hold no CEF_API_HASH_{api}", "person")
    return m.group(1)


def api_version_of(loader):
    m = re.search(r"^pub const API_VERSION: i32 = ([0-9]{5});$", loader, flags=re.MULTILINE)
    if not m:
        raise JobError("oso's loader names no API_VERSION", "person")
    return int(m.group(1))


def list_url_of(browser_bundle):
    m = re.search(r"^list_url=(https://raw\.githubusercontent\.com/[A-Za-z0-9._/-]+\.txt)$",
                  browser_bundle, flags=re.MULTILINE)
    if not m:
        raise JobError("browser-bundle.sh names no builds list", "person")
    return m.group(1)


def repo_slug(url):
    m = re.fullmatch(r"(?:https://github\.com/|git@github\.com:)([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+?)(?:\.git)?", url)
    if not m:
        raise JobError(f"the job's clone has an origin that is not on GitHub: {url}", "person")
    return m.group(1)


def self_list_header(text):
    """The comment lines of self-builds.txt up to its format line, which the job keeps."""
    lines = text.splitlines()
    if FORMAT_LINE not in lines:
        raise JobError("self-builds.txt has no format line", "person")
    return "\n".join(lines[: lines.index(FORMAT_LINE) + 1]) + "\n"


def file_list_note(new, old):
    """How the tarball's paths differ from the previous build's, first component dropped."""
    if old is None:
        return "no earlier tarball here to compare its paths with"
    strip = lambda paths: {p.split("/", 1)[1] for p in paths if p.split("/", 1)[1:] != [""]}  # noqa: E731
    a, b = strip(new), strip(old)
    if a == b:
        return "the same paths as the previous build's"
    added, removed = sorted(a - b)[:20], sorted(b - a)[:20]
    return (f"paths added: {', '.join(added) or 'none'}; removed: {', '.join(removed) or 'none'}")


class Job:
    def __init__(self, host, root, anytime=False):
        self.host = host
        self.root = root
        self.anytime = anytime
        self.state = os.path.join(root, "nightly")
        self.src = os.path.join(root, "src")
        self.chromium = os.path.join(self.src, "chromium", "src")
        self.clone = os.path.join(root, "oso")
        self.dist = os.path.join(root, "dist")
        self.tmp = os.path.join(root, "tmp")
        self.home = os.path.expanduser("~")
        self.started = None
        self.run_dir = None
        self.times = []

    # --- Environment and small helpers.

    def env(self, build=False):
        env = {
            "HOME": self.home,
            "USER": getpass.getuser(),
            "LOGNAME": getpass.getuser(),
            "LANG": "en_US.UTF-8",
            "TMPDIR": self.tmp,
            "PATH": BASE_PATH,
            "GIT_CONFIG_GLOBAL": "/dev/null",
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_TERMINAL_PROMPT": "0",
        }
        if build:
            env.update({
                "PATH": os.path.join(self.src, "depot_tools") + ":" + BASE_PATH,
                "DEPOT_TOOLS_UPDATE": "0",
                "DEPOT_TOOLS_METRICS": "0",
                "CEF_ARCHIVE_FORMAT": "tar.bz2",
                "GN_DEFINES": "is_official_build=true",
            })
        return env

    def out(self, argv, cwd=None, build=False, what=None, stdin=None):
        status, text = self.host.run(argv, cwd=cwd, env=self.env(build), stdin=stdin)
        if status != 0:
            raise JobError(f"{what or argv[0]} failed: {text.strip()[-300:]}")
        return text

    def git(self, cwd, *args, what=None):
        return self.out(["git", "-c", "core.hooksPath=/dev/null", *args], cwd=cwd,
                        what=what or f"git {args[0]}").strip()

    def config(self):
        path = os.path.join(self.state, "config")
        try:
            with open(path, encoding="ascii") as f:
                text = f.read()
        except OSError as e:
            raise JobError(f"no {path}: run just cef-nightly-install", "person") from e
        m = re.fullmatch(r"gh (/[A-Za-z0-9._/-]+)\n", text)
        if not m:
            raise JobError(f"{path} is not one line `gh /path/to/gh`", "person")
        return {"gh": m.group(1)}

    def read(self, *parts):
        with open(os.path.join(*parts), encoding="utf-8") as f:
            return f.read()

    def status(self, case, outcome):
        line = f"{stamp(self.host.now())} {case} {outcome}"
        with open(os.path.join(self.state, "status"), "w", encoding="utf-8") as f:
            f.write(line + "\n")
        if self.run_dir:
            with open(os.path.join(self.run_dir, "status"), "a", encoding="utf-8") as f:
                f.write(line + "\n")

    def failures(self):
        path = os.path.join(self.state, "failures")
        found = {}
        if os.path.exists(path):
            for line in self.read(path).splitlines():
                key, _, count = line.rpartition(" ")
                if key and count.isdigit():
                    found[key] = int(count)
        return found

    def set_failures(self, found):
        path = os.path.join(self.state, "failures")
        if not found:
            if os.path.exists(path):
                os.remove(path)
            return
        with open(path, "w", encoding="utf-8") as f:
            f.write("".join(f"{k} {v}\n" for k, v in sorted(found.items())))

    # --- Decision 2: whether tonight allows a run.

    def stale(self):
        path = os.path.join(self.state, "last-check")
        if not os.path.exists(path):
            return
        last = datetime.datetime.fromisoformat(self.read(path).strip().replace("Z", "+00:00"))
        days = (self.host.now() - last).days
        if days >= STALE_DAYS:
            self.host.notify(f"No check of CEF has run for {days} days.")

    def skip_reason(self):
        now = self.host.now()
        if not self.anytime and not in_window(now):
            return "missed window"
        status, pmset = self.host.run(["pmset", "-g", "ps"], env=self.env())
        if status != 0 or not on_ac(pmset):
            return "on battery"
        load, cores = self.host.load()
        if load > cores / 2:
            return f"busy (load {load:.1f} on {cores} cores)"
        if self.anytime:
            return None
        while True:
            status, ioreg = self.host.run(["ioreg", "-c", "IOHIDSystem", "-d", "4"], env=self.env())
            if status != 0:
                raise JobError("ioreg failed", "person")
            if idle_seconds(ioreg) >= IDLE_SECONDS:
                return None
            later = self.host.now() + datetime.timedelta(seconds=WAIT_SECONDS)
            if not in_window(later):
                return "machine in use"
            self.host.sleep(WAIT_SECONDS)

    def lock(self):
        path = os.path.join(self.state, "lock")
        try:
            os.mkdir(path)
        except FileExistsError:
            try:
                pid = int(self.read(path, "pid").strip())
            except (OSError, ValueError):
                pid = None
            if pid is not None and self.host.alive(pid):
                return False
            shutil.rmtree(path)
            os.mkdir(path)
            self.status("lock", f"taken over from a run that is gone (pid {pid})")
        with open(os.path.join(path, "pid"), "w", encoding="ascii") as f:
            f.write(f"{self.host.pid()}\n")
        return True

    def unlock(self):
        shutil.rmtree(os.path.join(self.state, "lock"), ignore_errors=True)

    # --- Decision 1: gather and decide.

    def selfs(self):
        text = self.read(self.clone, "packaging", "cef", "self-builds.txt")
        return cef_list.check_self_list(text), text

    def open_prs(self, gh, slug):
        status, text = self.host.run(
            [gh, "pr", "list", "--repo", slug, "--state", "open", "--json", "headRefName",
             "--jq", ".[].headRefName"], env=self.env())
        if status != 0:
            raise JobError(f"gh could not list the open pull requests: {text.strip()[-200:]}",
                           "person")
        return [b for b in text.split() if b.startswith(("cef-self/", "cef-self-remove/"))]

    def gather(self, gh, slug):
        api = api_version_of(self.read(self.clone, "crates", "oso-browser", "src", "loader.rs"))
        url = list_url_of(self.read(self.clone, "packaging", "macos", "browser-bundle.sh"))
        cdn = cef_list.newest_serving(self.host.fetch(url).decode("ascii"), api)
        stable = ancestry.chrome_stable(self.host.fetch)
        heads = self.out(["git", "ls-remote", "--heads", trigger.CEF_REPO],
                         what="git ls-remote of CEF")
        selfs, _ = self.selfs()
        return {
            "api": api,
            "stable": stable["version"],
            "stable_release": stable,
            "branches": trigger.gather_branches(self.host.fetch, heads),
            "cdn": cdn,
            "selfs": [s for s in selfs if int(s["api_min"]) <= api <= int(s["api_last"])],
            "open_prs": self.open_prs(gh, slug),
            "failures": self.failures(),
            "today": utc(self.host.now()).date(),
            "order": cef_list.version_key,
        }

    def decide(self, state):
        decision = trigger.decide(state)
        if decision["action"] == "check-cdn":
            try:
                result = ancestry.Check(self.host.fetch).run(state["stable_release"],
                                                              decision["chromium"])
                state["cdn_ancestry"] = result["passed"]
            except (ancestry.AncestryError, subprocess.CalledProcessError, ValueError) as e:
                raise JobError(f"the ancestry check of the CDN's build failed: {e}", "person")
            decision = trigger.decide(state)
        return decision

    # --- The whole run.

    def run(self):
        os.makedirs(self.state, exist_ok=True)
        os.makedirs(self.tmp, exist_ok=True)
        self.started = self.host.now()
        self.stale()
        try:
            reason = self.skip_reason()
        except JobError as e:
            return self.fail(e, None)
        if reason:
            self.status("skip", reason)
            return 0
        if not self.lock():
            self.status("skip", "another run holds the lock")
            return 0
        try:
            return self.locked()
        finally:
            self.unlock()

    def locked(self):
        target = None
        self.run_dir = os.path.join(self.state, "runs", run_name(self.started))
        os.makedirs(self.run_dir, exist_ok=True)
        try:
            gh = self.config()["gh"]
            self.git(self.clone, "fetch", "-q", "origin", "main")
            self.git(self.clone, "checkout", "-q", "--force", "--detach", "FETCH_HEAD")
            slug = repo_slug(self.git(self.clone, "remote", "get-url", "origin"))
            state = self.gather(gh, slug)
            decision = self.decide(state)
            with open(os.path.join(self.state, "last-check"), "w", encoding="ascii") as f:
                f.write(stamp(self.host.now()) + "\n")
            self.housekeeping(state)
            action = decision["action"]
            note = "; ".join(decision.get("notes", []))
            if action == "remove":
                url = self.propose_removal(gh, slug, decision["version"])
                self.status("remove", f"{decision['reason']}: {url}")
            elif action == "build":
                target = decision["target"]
                self.space()
                url = self.build(gh, slug, state, decision)
                found = self.failures()
                found.pop(trigger.target_key(target), None)
                self.set_failures(found)
                self.status("build", f"{decision['reason']}: {url}")
            else:
                self.status(action, decision["reason"] + (f" ({note})" if note else ""))
            return 0
        except (ancestry.AncestryError, trigger.TriggerError, cef_list.ListError) as e:
            return self.fail(JobError(str(e), "person"), target)
        except subprocess.CalledProcessError as e:
            return self.fail(JobError(f"a read failed: {e}", "person"), target)
        except JobError as e:
            return self.fail(e, target)

    def fail(self, error, target):
        if error.kind == "skip":
            self.status("skip", str(error))
            return 0
        message = str(error)
        if error.kind == "build" and target is not None:
            found = self.failures()
            key = trigger.target_key(target)
            found[key] = found.get(key, 0) + 1
            self.set_failures(found)
            if found[key] >= trigger.FAILURES_BLOCK:
                message = f"{found[key]} failures of {key}, stopped until it changes: {message}"
        self.status("failed", message)
        self.host.notify(f"The CEF nightly failed: {message[:180]}")
        return 1

    # --- Decision 3: disk and housekeeping.

    def space(self):
        fresh = not os.path.isdir(os.path.join(self.chromium, OUT))
        if not fresh:
            status, du = self.host.run(["du", "-sk", os.path.join(self.chromium, "out")],
                                       env=self.env())
            if status == 0 and int(du.split()[0]) * 1024 > OUT_MAX:
                self.host.remove_tree(os.path.join(self.chromium, "out"))
                self.status("clean", "the output directory passed 150 GB and was removed")
                fresh = True
        need = FREE_FRESH if fresh else FREE_INCREMENTAL
        free = self.host.free(self.root)
        if free < need:
            raise JobError(f"low disk: {free // GB} GB free, {need // GB} GB needed", "skip")

    def housekeeping(self, state):
        cutoff = utc(self.host.now()) - datetime.timedelta(days=KEEP_DAYS)
        runs = os.path.join(self.state, "runs")
        for name in os.listdir(runs):
            try:
                when = datetime.datetime.strptime(name, RUN_NAME).replace(
                    tzinfo=datetime.timezone.utc)
            except ValueError:
                continue
            if when < cutoff:
                shutil.rmtree(os.path.join(runs, name), ignore_errors=True)
        if not os.path.isdir(self.dist):
            return
        keep = {s["file"] for s in self.selfs()[0]}
        for name in os.listdir(self.dist):
            path = os.path.join(self.dist, name)
            modified = datetime.datetime.fromtimestamp(os.path.getmtime(path), datetime.timezone.utc)
            if name not in keep and modified < cutoff:
                os.remove(path)

    # --- Decision 3: the build.

    def phase(self, name, argv, cwd, accept=None):
        log = os.path.join(self.run_dir, f"{name}.log")
        start = self.host.now()
        status, _ = self.host.run(argv, cwd=cwd, env=self.env(build=True), log=log)
        took = int((self.host.now() - start).total_seconds())
        self.times.append(f"{name} {took // 3600}h{took % 3600 // 60:02d}m{took % 60:02d}s")
        if status != 0:
            text = self.read(log) if os.path.exists(log) else ""
            if accept and accept(text):
                return "accepted"
            raise JobError(f"{name} failed (exit {status}); its log is {log}")
        return "ok"

    def checked_out(self, path, commit, untracked=True):
        head = self.git(path, "rev-parse", "HEAD")
        if head != commit:
            raise JobError(f"{path} is at {head}, not {commit}")
        args = ["status", "--porcelain"] + ([] if untracked else ["--untracked-files=no"])
        if self.git(path, *args):
            raise JobError(f"{path} has local changes")

    def build(self, gh, slug, state, decision):
        target = decision["target"]
        status, metal = self.host.run(["xcodebuild", "-showComponent", "metalToolchain"], env=self.env())
        if status != 0 or not re.search(r"^Status: installed$", metal, flags=re.MULTILINE):
            raise JobError("the Metal Toolchain is not installed: xcodebuild -downloadComponent "
                           "MetalToolchain", "person")
        self.host.spawn(["caffeinate", "-i", "-s", "-w", str(self.host.pid())], env=self.env())
        cef = os.path.join(self.src, "cef")
        depot = os.path.join(self.src, "depot_tools")
        branch = str(target["branch"])
        # depot_tools at the pin, and CEF's own automate-git.py from the target commit.
        self.git(depot, "fetch", "-q", "origin")
        depot_commit = self.git(depot, "rev-parse", f"{target['depot_tools']}^{{commit}}")
        self.git(depot, "checkout", "-q", "--force", "--detach", depot_commit)
        self.checked_out(depot, depot_commit, untracked=False)
        self.git(cef, "fetch", "-q", "origin", f"+refs/heads/{branch}:refs/remotes/origin/{branch}")
        self.git(cef, "clean", "-q", "-ffdx")
        automate = os.path.join(self.run_dir, "automate-git.py")
        with open(automate, "w", encoding="utf-8") as f:
            f.write(self.git(cef, "show", f"{target['commit']}:tools/automate/automate-git.py") + "\n")
        sync_args = [f"--download-dir={self.src}", f"--branch={branch}",
                     f"--checkout={target['commit']}", "--no-build", "--no-distrib",
                     "--no-chromium-history", "--arm64-build", "--with-pgo-profiles",
                     "--no-depot-tools-update", "--force-update"]
        sync = ["python3", automate, *sync_args]
        stopped = False
        try:
            stopped = self.phase("fetch", sync, self.src, accept=version_manager_stop) == "accepted"
        except JobError:
            self.host.sleep(FETCH_RETRY_SECONDS)
            stopped = self.phase("fetch-2", sync, self.src, accept=version_manager_stop) == "accepted"
        self.checked_out(cef, target["commit"])
        self.checked_out(depot, depot_commit, untracked=False)
        if self.git(os.path.join(self.chromium, "cef"), "rev-parse", "HEAD") != target["commit"]:
            raise JobError("Chromium's src/cef is not the target commit")
        pins = trigger.compat(self.read(cef, "CHROMIUM_BUILD_COMPATIBILITY.txt"))
        if pins[0] != target["chromium"]:
            raise JobError(f"the checkout pins Chromium {pins[0]}, not {target['chromium']}")
        cef_tools = os.path.join(self.chromium, "cef", "tools")
        self.phase("gn", ["python3", os.path.join(cef_tools, "gclient_hook.py")],
                   os.path.join(self.chromium, "cef"))
        self.phase("compile", ["autoninja", "-C", OUT, "cefclient", "cefsimple", "ceftests"],
                   self.chromium)
        self.phase("smoke", [os.path.join(self.chromium, OUT, "ceftests.app", "Contents", "MacOS",
                                          "ceftests"), f"--gtest_filter={SMOKE_FILTER}"],
                   self.chromium)
        distrib = os.path.join(self.chromium, "cef", "binary_distrib")
        if os.path.isdir(distrib):
            self.host.remove_tree(distrib)
        self.phase("distrib", ["python3", "make_distrib.py", f"--output-dir={distrib}",
                               "--ninja-build", "--arm64-build", "--allow-partial", "--minimal",
                               "--no-docs", "--no-symbols"], cef_tools)
        ended = self.host.now()
        outputs = self.outputs(state, target, distrib, ended)
        outputs["started"], outputs["ended"] = self.started, ended
        outputs["version_manager"] = stopped
        outputs["automate_args"] = " ".join(a for a in sync_args if not a.startswith("--download-dir"))
        return self.propose_build(gh, slug, state, decision, outputs)

    def outputs(self, state, target, distrib, ended):
        found = [n for n in os.listdir(distrib) if re.fullmatch(r"cef_binary_.+_macosarm64_minimal\.tar\.bz2", n)]
        if len(found) != 1:
            raise JobError(f"make_distrib left {len(found)} minimal tarballs, not one")
        name = found[0]
        os.makedirs(self.dist, exist_ok=True)
        kept = os.path.join(self.dist, name)
        shutil.copyfile(os.path.join(distrib, name), kept)
        line = cef_list.self_line(kept, utc(ended))
        fields = cef_list.check_self_line(line)
        version = fields["version"]
        _, commit_short, chromium = trigger.self_parts(version)
        if not target["commit"].startswith(commit_short) or chromium != target["chromium"]:
            raise JobError(f"the tarball is {version}, not of {target['commit'][:7]} and {target['chromium']}")
        api = state["api"]
        if not int(fields["api_min"]) <= api <= int(fields["api_last"]):
            raise JobError(f"{version} serves API {fields['api_min']} to {fields['api_last']}, not {api}")
        versions = json.loads(self.read(self.src, "cef", "cef_api_versions.json"))
        built_hash = versions.get("hashes", {}).get(str(api), {}).get("mac")
        oso_hash = api_hash_of_bindings(
            self.read(self.clone, "crates", "oso-browser", "src", "capi", "api_versions.rs"), api)
        if built_hash != oso_hash:
            raise JobError(f"API {api}'s hash is {built_hash}, not oso's {oso_hash}")
        listing = self.out(["tar", "-tjf", kept], what="tar -t").splitlines()
        previous = None
        for s in state["selfs"]:
            old = os.path.join(self.dist, s["file"])
            if s["file"] != name and os.path.exists(old):
                previous = self.out(["tar", "-tjf", old], what="tar -t").splitlines()
        work = tempfile.mkdtemp(prefix="framework.", dir=self.tmp)
        try:
            member = f"cef_binary_{version}_macosarm64_minimal/{FRAMEWORK}"
            self.out(["tar", "-xjf", kept, "-C", work, member], what="tar -x")
            library = os.path.join(work, member)
            archs = self.out(["lipo", "-archs", library], what="lipo").strip()
            build = self.out(["vtool", "-show-build", library], what="vtool")
            minos = re.search(r"^\s*minos ([0-9.]+)$", build, flags=re.MULTILINE)
            sdk = re.search(r"^\s*sdk ([0-9.]+)$", build, flags=re.MULTILINE)
            framework_sha = sha256_of(library)
        finally:
            shutil.rmtree(work, ignore_errors=True)
        if archs != "arm64":
            raise JobError(f"the framework is {archs}, not arm64")
        return {
            "line": line, "fields": fields, "file": name, "path": kept,
            "entries": len(listing), "file_list": file_list_note(listing, previous),
            "framework_sha256": framework_sha, "archs": archs,
            "minos": minos.group(1) if minos else "unknown",
            "framework_sdk": sdk.group(1) if sdk else "unknown",
            "api_hash": built_hash,
            "args_gn": args_gn(self.read(self.chromium, OUT, "args.gn")),
            "toolchain": self.toolchain(),
            "commit_date": self.git(os.path.join(self.src, "cef"), "show", "-s", "--format=%cs",
                                    target["commit"]),
        }

    def toolchain(self):
        def first(argv, pattern=None):
            status, text = self.host.run(argv, env=self.env(build=True))
            if status != 0:
                return "unknown"
            if pattern:
                m = re.search(pattern, text, flags=re.MULTILINE)
                return m.group(1) if m else "unknown"
            return " ".join(text.split())
        siso = os.path.join(self.chromium, "third_party", "siso", "cipd", "siso")
        return {
            "macos": f"{first(['sw_vers', '-productVersion'])} ({first(['sw_vers', '-buildVersion'])})",
            "xcode": first(["xcodebuild", "-version"]).replace(" Build version ", " (") + ")",
            "sdk": f"{first(['xcrun', '--show-sdk-version'])} ({first(['xcrun', '--show-sdk-build-version'])})",
            "metal": first(["xcodebuild", "-showComponent", "metalToolchain"], r"^Build Version: (\S+)$"),
            "siso": first([siso, "version"]) if os.path.exists(siso) else "not found",
        }

    # --- Decision 4: the record, the body and the pull request.

    def ancestry_text(self, state, chromium):
        try:
            result = ancestry.Check(self.host.fetch).run(state["stable_release"], chromium)
        except (ancestry.AncestryError, subprocess.CalledProcessError, ValueError) as e:
            return f"**Not run**: the ancestry check stopped: {ancestry.inert(str(e), 200)}. Run it by hand before merging.", None
        return ancestry.markdown(result), result

    def record(self, state, decision, outputs, ancestry_md):
        target = decision["target"]
        fields = outputs["fields"]
        tool = outputs["toolchain"]
        renewal = ""
        if decision.get("renew"):
            renewal = ("\n- A renewal (ADR 0267, decision 6): the Chromium pin did not move "
                       "since the previous record.")
        version_manager = (
            " It then stopped at its release maintainers' check (`version_manager.py -a`), as "
            "`CEF_NEXT` has no API version on the branch yet; the job accepts that stop alone, "
            "by its log, and runs the steps after it." if outputs["version_manager"] else "")
        template = string.Template(self.read(HERE, "record.md.in"))
        return template.substitute(
            version=fields["version"], started=stamp(outputs["started"]),
            ended=stamp(outputs["ended"]), renewal=renewal, branch=target["branch"],
            commit=target["commit"], commit_short=target["commit"][:8],
            commit_date=outputs["commit_date"], chromium=target["chromium"],
            depot_tools=target["depot_tools"], automate_args=outputs["automate_args"],
            env_names=", ".join(f"`{k}`" for k in sorted(self.env(build=True))),
            version_manager=version_manager, smoke_filter=SMOKE_FILTER, smoke="passed",
            times=", ".join(self.times), args_gn=outputs["args_gn"], macos=tool["macos"],
            xcode=tool["xcode"], sdk=tool["sdk"], metal=tool["metal"], siso=tool["siso"],
            file=outputs["file"], size=fields["size"], sha256=fields["sha256"],
            entries=outputs["entries"], file_list=outputs["file_list"],
            framework_sha256=outputs["framework_sha256"], archs=outputs["archs"],
            minos=outputs["minos"], framework_sdk=outputs["framework_sdk"],
            api_min=fields["api_min"], api_last=fields["api_last"], api=state["api"],
            api_hash=outputs["api_hash"], ancestry=ancestry_md,
        )

    def body(self, state, decision, outputs, ancestry_md):
        target = decision["target"]
        own = max(state["selfs"], key=lambda s: state["order"](s["version"])) if state["selfs"] else None
        old_chromium = trigger.self_parts(own["version"])[2] if own else (
            state["cdn"].rsplit("+chromium-", 1)[1] if state["cdn"] else None)
        lines = [
            f"A CEF built by the nightly job (ADR 0267): {outputs['fields']['version']}.",
            "",
            f"Why: {decision['reason']}." + (" **A new major**: ADR 0206's checks in a dev bundle "
                                            "come before the merge." if decision.get("new_major") else ""),
        ]
        for note in decision.get("notes", []):
            lines.append(f"Note: {note}.")
        lines += ["", "## What moved", ""]
        if old_chromium and old_chromium != target["chromium"]:
            lines.append(f"- Chromium {old_chromium} to {target['chromium']}: "
                         f"{ancestry.CHROMIUM}/+log/refs/tags/{old_chromium}..refs/tags/{target['chromium']}")
            try:
                before = ancestry.tag_deps(self.host.fetch, old_chromium)
                after = ancestry.tag_deps(self.host.fetch, target["chromium"])
                for name in sorted(after):
                    if before.get(name) != after[name]:
                        lines.append(f"  - {name}: `{(before.get(name) or 'none')[:12]}` to `{after[name][:12]}`")
            except (ancestry.AncestryError, subprocess.CalledProcessError, ValueError) as e:
                lines.append(f"  - DEPS could not be read: {ancestry.inert(str(e))}")
        else:
            lines.append(f"- Chromium stays at {target['chromium']}.")
        if own:
            old_commit = trigger.self_parts(own["version"])[1]
            status, text = self.host.run(
                ["git", "log", "--format=%h %s", f"{old_commit}..{target['commit']}"],
                cwd=os.path.join(self.src, "cef"), env=self.env())
            commits = text.splitlines()[:50] if status == 0 else []
            lines.append(f"- CEF commits since `{old_commit}`: {len(commits)}"
                         + ("" if status == 0 else " (not in this clone's history)"))
            for c in commits:
                sha, _, subject = c.partition(" ")
                lines.append(f"  - `{sha}` {ancestry.inert(subject)}")
        lines += [
            "", "## The security check", "", ancestry_md, "",
            "## Checked by the job", "",
            f"- The headers: `CEF_VERSION` and the API range {outputs['fields']['api_min']} to "
            f"{outputs['fields']['api_last']}, which holds oso's {state['api']}.",
            f"- API {state['api']}'s hash in `cef_api_versions.json` is oso's `CEF_API_HASH_{state['api']}`.",
            f"- The tarball's paths: {outputs['file_list']}.",
            f"- The framework: {outputs['archs']}, `minos` {outputs['minos']}, SDK {outputs['framework_sdk']}.",
            f"- ceftests: `{SMOKE_FILTER}` passed.",
            "", "## Before merging, by a person", "",
            "- [ ] Read the security check above, and judge every commit it lists.",
        ]
        if decision.get("new_major"):
            lines.append("- [ ] ADR 0206's checks in a dev bundle: the input method's context on a "
                         "page, and `--load-extension`.")
        else:
            lines.append("- [ ] (Recommended) A dev bundle loads it: `just cef-unpack` and `just dev-bundle`.")
        lines += ["- [ ] Merge by hand: the orchestrator does not merge `cef-self` pull requests.",
                  "", "After the merge: `just dist-release`.",
                  "", "🤖 Opened by the nightly job of ADR 0267."]
        return "\n".join(lines) + "\n"

    def private_words(self):
        words = {self.home, self.root, getpass.getuser(), socket.gethostname().split(".")[0]}
        status, name = self.host.run(["scutil", "--get", "ComputerName"], env=self.env())
        if status == 0 and name.strip():
            words.add(name.strip())
        return {w for w in words if len(w) >= 3}

    def check_private(self, *texts):
        words = self.private_words()
        for text in texts:
            for w in words:
                if re.search(rf"(?<![A-Za-z0-9]){re.escape(w)}(?![A-Za-z0-9])", text):
                    raise JobError("the record or the body names this Mac, its user or a path", "person")

    def branch_free(self, branch):
        status, text = self.host.run(["git", "ls-remote", "--heads", "origin", f"refs/heads/{branch}"],
                                     cwd=self.clone, env=self.env())
        if status != 0:
            raise JobError("git ls-remote of origin failed", "person")
        if text.strip():
            raise JobError(f"{branch} is on GitHub already: proposed before", "person")

    def push_and_open(self, gh, slug, branch, title, body, message):
        self.git(self.clone, "add", "-A", "packaging/cef")
        self.git(self.clone, "commit", "-q", "-m", message)
        self.out(["git", "-c", "core.hooksPath=/dev/null", "-c", "credential.helper=",
                  "-c", f"credential.helper=!{gh} auth git-credential",
                  "push", "-q", "origin", f"HEAD:refs/heads/{branch}"], cwd=self.clone,
                 what="git push")
        body_path = os.path.join(self.run_dir, "pull-request.md")
        with open(body_path, "w", encoding="utf-8") as f:
            f.write(body)
        url = self.out([gh, "pr", "create", "--repo", slug, "--base", "main", "--head", branch,
                        "--title", title, "--body-file", body_path], what="gh pr create").strip()
        self.git(self.clone, "checkout", "-q", "--force", "--detach", "FETCH_HEAD")
        return url.splitlines()[-1] if url else ""

    def propose_build(self, gh, slug, state, decision, outputs):
        fields = outputs["fields"]
        version = fields["version"]
        ancestry_md, _ = self.ancestry_text(state, decision["target"]["chromium"])
        tool = outputs["toolchain"]
        for s in state["selfs"]:
            old = os.path.join(self.clone, "packaging", "cef", "self-built", f"{s['version']}.md")
            if os.path.exists(old):
                text = self.read(old)
                if (f"{tool['xcode']}, macOS SDK {tool['sdk']}" not in text
                        or f"Metal Toolchain {tool['metal']}" not in text):
                    decision.setdefault("notes", []).append(
                        f"the toolchain changed since the record of {s['version']}: see Toolchain")
        record = self.record(state, decision, outputs, ancestry_md)
        body = self.body(state, decision, outputs, ancestry_md)
        self.check_private(record, body)
        branch = f"cef-self/{dashed(version)}-{utc(outputs['ended']).strftime('%Y%m%d')}"
        self.branch_free(branch)
        self.git(self.clone, "switch", "-q", "-C", branch)
        cef_dir = os.path.join(self.clone, "packaging", "cef")
        _, text = self.selfs()
        target = decision["target"]
        listing = (self_list_header(text) + "#\n"
                   f"# CEF branch {target['branch']}, commit {target['commit'][:8]}, Chromium "
                   f"{target['chromium']}; its record is\n# self-built/{version}.md. Made by the "
                   "nightly job (ADR 0267).\n" + outputs["line"] + "\n")
        cef_list.check_self_list(listing)
        for s in state["selfs"]:
            old = os.path.join(cef_dir, "self-built", f"{s['version']}.md")
            if s["version"] != version and os.path.exists(old):
                os.remove(old)
        with open(os.path.join(cef_dir, "self-builds.txt"), "w", encoding="ascii") as f:
            f.write(listing)
        with open(os.path.join(cef_dir, "self-built", f"{version}.md"), "w", encoding="utf-8") as f:
            f.write(record)
        title = f"Self-built CEF {version} (ADR 0267)"
        message = (f"{title}\n\n{decision['reason']}. Made by the nightly job on the CEF build "
                   "Mac; the record says how, and the pull request what to check.\n")
        return self.push_and_open(gh, slug, branch, title, body, message)

    def propose_removal(self, gh, slug, version):
        branch = f"cef-self-remove/{dashed(version)}"
        self.branch_free(branch)
        self.git(self.clone, "switch", "-q", "-C", branch)
        cef_dir = os.path.join(self.clone, "packaging", "cef")
        _, text = self.selfs()
        kept = [line for line in text.splitlines() if line.startswith("self ") and line.split(" ")[1] != version]
        listing = self_list_header(text) + "".join(line + "\n" for line in kept)
        cef_list.check_self_list(listing)
        with open(os.path.join(cef_dir, "self-builds.txt"), "w", encoding="ascii") as f:
            f.write(listing)
        record = os.path.join(cef_dir, "self-built", f"{version}.md")
        if os.path.exists(record):
            os.remove(record)
        title = f"Remove the self-built CEF {version} (ADR 0267)"
        body = (f"The CDN has a build of CEF at least as new as the self-built {version}, so "
                "`just dist` takes the CDN's (ADR 0266, decision 6). This removes its line and "
                "record. After the merge, the next `just dist-release` removes its tarball from "
                "`/usr/local/oso-dist/cef`.\n\n- [ ] Merge by hand.\n\n🤖 Opened by the nightly job of ADR 0267.\n")
        message = f"{title}\n\nThe CDN has a build as new; `just dist` takes it.\n"
        return self.push_and_open(gh, slug, branch, title, body, message)


def main(argv):
    parser = argparse.ArgumentParser(description="The nightly self-built CEF job (ADR 0267).")
    sub = parser.add_subparsers(dest="command", required=True)
    run = sub.add_parser("run")
    run.add_argument("--root", required=True, help="the CEF build folder, such as ~/cef-build")
    run.add_argument("--anytime", action="store_true", help="a run by hand: no window, no idle wait")
    args = parser.parse_args(argv)
    root = os.path.abspath(os.path.expanduser(args.root))
    return Job(Host(), root, anytime=args.anytime).run()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
