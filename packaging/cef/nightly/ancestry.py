"""The ancestry check of a CEF build against Chrome stable's newest release (ADR 0267, 4).

It answers: does the Chromium a build is made from hold every commit of Chrome stable's newest
Mac release? It does not match CVEs (security bugs are restricted); it follows commits, as the
first self-built record did by hand:

- For chromium/src and each repository DEPS pins that Chrome's releases name (V8, Skia, ANGLE,
  Dawn, PDFium, DevTools, WebRTC), it lists the commits reachable from Chrome stable's revision
  and not from the build's (gitiles' `+log/BUILT..STABLE`). On another branch these are the
  stable branch's own commits; on the same branch, those after the build's tag.
- Each such commit is explained when it is release housekeeping (a version bump), or when it
  is a cherry-pick whose original the build holds: by its main position at or below the build
  branch's point (chromium/src), by the same original cherry-picked to the build's branch, or
  by gitiles' ancestry (`+log/BUILT..ORIGINAL` is empty).
- Every other commit is listed, with its subject, for a person to judge. The check passes only
  when none is left and every repository was read.

What it cannot see: a fix made on stable's branch alone with no original on trunk shows as
unexplained, not as missing; a repository DEPS pins that Chrome's releases do not name is not
checked; and nothing is matched against the security advisory itself.

Run with python3 -I. Reads chromiumdash and gitiles over HTTPS with size and time limits.
"""

import base64
import json
import os
import re
import subprocess
import tempfile

DASH = "https://chromiumdash.appspot.com"
CHROMIUM = "https://chromium.googlesource.com/chromium/src"
# Each repository Chrome's releases name, by chromiumdash's key: its gitiles address and how
# chromium/src's DEPS pins it.
REPOS = {
    "v8": ("https://chromium.googlesource.com/v8/v8", "v8_revision"),
    "skia": ("https://skia.googlesource.com/skia", "skia_revision"),
    "angle": ("https://chromium.googlesource.com/angle/angle", "angle_revision"),
    "dawn": ("https://dawn.googlesource.com/dawn", "dawn_revision"),
    "pdfium": ("https://pdfium.googlesource.com/pdfium", "pdfium_revision"),
    "devtools": (
        "https://chromium.googlesource.com/devtools/devtools-frontend",
        "devtools_frontend_revision",
    ),
    "webrtc": ("https://webrtc.googlesource.com/src", None),
}
CHROMIUM_VERSION_RE = re.compile(r"[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\.[0-9]{1,5}")
HASH_RE = re.compile(r"[0-9a-f]{40}")
WEBRTC_RE = re.compile(
    r"Var\('webrtc_git'\)\s*\+\s*'/src\.git'\s*\+\s*'@'\s*\+\s*'([0-9a-f]{40})'"
)
PICKED_RE = re.compile(r"^\(cherry picked from commit ([0-9a-f]{40})\)$", re.MULTILINE)
# V8's merges name their original this way.
REVISION_RE = re.compile(r"^Revision: ([0-9a-f]{40})$", re.MULTILINE)
ORIGINAL_POSITION_RE = re.compile(r"^> Cr-Commit-Position: refs/heads/main@\{#([0-9]+)\}$", re.MULTILINE)
BRANCHED_RE = re.compile(
    r"^Cr-Branched-From: ([0-9a-f]{40})-refs/heads/main@\{#([0-9]+)\}$", re.MULTILINE
)
HOUSEKEEPING_RE = re.compile(
    r"^(Incrementing VERSION to [0-9.]+|Publish DEPS for [0-9.]+|Version [0-9]+\.[0-9]+\.[0-9]+(\.[0-9]+)?)$"
)

FETCH_MAX_BYTES = 16 * 1024 * 1024
FETCH_MAX_SECONDS = 120
PAGE = 500
MAX_COMMITS = 5000
MAX_ANCESTRY_QUERIES = 300


class AncestryError(Exception):
    """A source gave something the check cannot read."""


def curl_fetch(url):
    """Fetches one HTTPS address with a size and a time limit; returns its bytes."""
    with tempfile.TemporaryDirectory(prefix="cef-ancestry.") as work:
        out = os.path.join(work, "body")
        subprocess.run(
            [
                "/usr/bin/curl", "-q", "--proto", "=https", "--proto-redir", "=https",
                "--fail", "--silent", "--show-error", "--location", "--max-redirs", "3",
                "--max-filesize", str(FETCH_MAX_BYTES), "--max-time", str(FETCH_MAX_SECONDS),
                "--output", out, "--", url,
            ],
            check=True,
            stdin=subprocess.DEVNULL,
        )
        if os.path.getsize(out) > FETCH_MAX_BYTES:
            raise AncestryError(f"{url} is larger than {FETCH_MAX_BYTES} bytes")
        with open(out, "rb") as f:
            return f.read()


def chromium_key(version):
    if not CHROMIUM_VERSION_RE.fullmatch(version):
        raise AncestryError(f"unexpected Chromium version {version!r}")
    return tuple(int(p) for p in version.split("."))


def chrome_stable(fetch):
    """Chrome stable's newest Mac release: {"version", "hashes"} with each repository's commit."""
    data = json.loads(fetch(f"{DASH}/fetch_releases?channel=Stable&platform=Mac&num=1"))
    if not isinstance(data, list) or len(data) != 1 or not isinstance(data[0], dict):
        raise AncestryError("chromiumdash gave no one stable release")
    release = data[0]
    version = release.get("version")
    if not isinstance(version, str):
        raise AncestryError("chromiumdash's release has no version")
    chromium_key(version)
    hashes = release.get("hashes")
    if not isinstance(hashes, dict):
        raise AncestryError("chromiumdash's release has no hashes")
    good = {k: v for k, v in hashes.items() if isinstance(v, str) and HASH_RE.fullmatch(v)}
    if "chromium" not in good:
        raise AncestryError("chromiumdash's release has no chromium commit")
    return {"version": version, "hashes": good}


def gitiles_json(fetch, url):
    body = fetch(url).decode("utf-8")
    if not body.startswith(")]}'"):
        raise AncestryError(f"{url} is not gitiles JSON")
    return json.loads(body[4:])


def log(fetch, repo, spec, limit=MAX_COMMITS):
    """The commits of gitiles' `+log/SPEC` in `repo`, newest first, as (commit, message)."""
    commits, start = [], None
    while True:
        url = f"{repo}/+log/{spec}?format=JSON&n={PAGE}"
        if start:
            url += f"&s={start}"
        page = gitiles_json(fetch, url)
        entries = page.get("log")
        if not isinstance(entries, list):
            raise AncestryError(f"{url} holds no log")
        for e in entries:
            commit, message = e.get("commit"), e.get("message")
            if not isinstance(commit, str) or not HASH_RE.fullmatch(commit) or not isinstance(message, str):
                raise AncestryError(f"{url} holds an entry that is not a commit")
            commits.append((commit, message))
        if len(commits) > limit:
            raise AncestryError(f"{repo} {spec} has more than {limit} commits")
        start = page.get("next")
        if not start:
            return commits
        if not isinstance(start, str) or not HASH_RE.fullmatch(start):
            raise AncestryError(f"{url} gives an unexpected next page")


def newest(fetch, repo, spec):
    """The newest commit of gitiles' `+log/SPEC`, as (commit, message), or None: one page of one."""
    url = f"{repo}/+log/{spec}?format=JSON&n=1"
    entries = gitiles_json(fetch, url).get("log")
    if not isinstance(entries, list):
        raise AncestryError(f"{url} holds no log")
    if not entries:
        return None
    commit, message = entries[0].get("commit"), entries[0].get("message")
    if not isinstance(commit, str) or not HASH_RE.fullmatch(commit) or not isinstance(message, str):
        raise AncestryError(f"{url} holds an entry that is not a commit")
    return commit, message


def deps_revisions(deps):
    """The revisions chromium/src's DEPS text pins for the repositories in REPOS."""
    found = {}
    for name, (_, var) in REPOS.items():
        if var is None:
            m = WEBRTC_RE.search(deps)
        else:
            m = re.search(rf"^\s*'{var}':\s*'([0-9a-f]{{40}})',\s*$", deps, flags=re.MULTILINE)
        if m:
            found[name] = m.group(1)
    return found


def tag_deps(fetch, version):
    chromium_key(version)
    text = base64.b64decode(fetch(f"{CHROMIUM}/+/refs/tags/{version}/DEPS?format=TEXT"))
    return deps_revisions(text.decode("utf-8"))


def subject(message):
    return message.split("\n", 1)[0]


def originals(message):
    return PICKED_RE.findall(message) + REVISION_RE.findall(message)


def inert(text, most=100):
    """A line of upstream text made safe for a pull request's Markdown: printable ASCII, no
    backticks, cut to `most` characters, in a code span, where links and mentions do nothing."""
    line = "".join(c if " " <= c <= "~" else "?" for c in text.split("\n", 1)[0])
    line = line.replace("`", "'")
    if len(line) > most:
        line = line[: most - 3] + "..."
    return f"`{line}`" if line else "``"


class Check:
    """One run of the check; `fetch(url) -> bytes` is curl_fetch, or a fake in tests."""

    def __init__(self, fetch):
        self.fetch = fetch
        self.queries = 0

    def ancestor(self, repo, built, commit):
        """Whether `commit` is reachable from `built` in `repo`."""
        self.queries += 1
        if self.queries > MAX_ANCESTRY_QUERIES:
            raise AncestryError(f"more than {MAX_ANCESTRY_QUERIES} ancestry queries")
        return newest(self.fetch, repo, f"{built}..{commit}") is None

    def repo(self, name, url, built, stable, position=None, picked=frozenset()):
        """The commits of `stable` not in `built`, each explained or not."""
        result = {"name": name, "built": built, "stable": stable, "commits": 0,
                  "housekeeping": 0, "explained": 0, "unexplained": []}
        if built == stable:
            return result
        for commit, message in log(self.fetch, url, f"{built}..{stable}"):
            result["commits"] += 1
            if HOUSEKEEPING_RE.fullmatch(subject(message)):
                result["housekeeping"] += 1
                continue
            origin = originals(message)
            m = ORIGINAL_POSITION_RE.findall(message)
            if position is not None and m and int(m[-1]) <= position:
                result["explained"] += 1
                continue
            if origin and (origin[-1] in picked or self.ancestor(url, built, origin[-1])):
                result["explained"] += 1
                continue
            why = "its original is not in the build" if origin else "not a cherry-pick"
            result["unexplained"].append({"commit": commit, "subject": subject(message), "why": why})
        return result

    def run(self, stable, built_version):
        """Checks the Chromium tag `built_version` against `stable` (from chrome_stable)."""
        built_ref = f"refs/tags/{built_version}"
        head = newest(self.fetch, CHROMIUM, built_ref)
        if head is None:
            raise AncestryError(f"chromium/src has no tag {built_version}")
        branched = BRANCHED_RE.search(head[1])
        position, picked = None, set()
        if branched:
            position = int(branched.group(2))
            for _, message in log(self.fetch, CHROMIUM, f"{branched.group(1)}..{built_ref}"):
                picked.update(originals(message))
        repos = [self.repo("chromium", CHROMIUM, built_ref, f"refs/tags/{stable['version']}",
                           position, frozenset(picked))]
        built_deps = tag_deps(self.fetch, built_version)
        missing = []
        for name, (url, _) in REPOS.items():
            if name not in stable["hashes"]:
                continue
            if name not in built_deps:
                missing.append(name)
                continue
            repos.append(self.repo(name, url, built_deps[name], stable["hashes"][name]))
        unexplained = sum(len(r["unexplained"]) for r in repos)
        return {
            "stable": stable["version"],
            "built": built_version,
            "branch_position": position,
            "repos": repos,
            "not_read": missing,
            "passed": unexplained == 0 and not missing,
        }


def markdown(result):
    """The check's result as a Markdown section for the record and the pull request."""
    out = [
        f"Chrome stable {result['stable']} (Mac) against the build's Chromium {result['built']}"
        + (f", branched from main@{result['branch_position']}" if result["branch_position"] else "")
        + ":",
        "",
        "**Passed**: every commit is explained." if result["passed"]
        else "**Not passed**: the commits below are not explained; judge each one.",
        "",
        "| Repository | Commits | Housekeeping | Explained | Not explained |",
        "| --- | --- | --- | --- | --- |",
    ]
    for r in result["repos"]:
        out.append(f"| {r['name']} | {r['commits']} | {r['housekeeping']} | {r['explained']} "
                   f"| {len(r['unexplained'])} |")
    for name in result["not_read"]:
        out.append(f"| {name} | not read: the build's DEPS does not pin it | | | |")
    for r in result["repos"]:
        for u in r["unexplained"]:
            out.append(f"- {r['name']} `{u['commit'][:12]}` {inert(u['subject'])}: {u['why']}")
    out += [
        "",
        "Method (ADR 0267, decision 4): commits reachable from stable's revision and not from "
        "the build's, in chromium/src and each repository Chrome's release names. Limits: a fix "
        "made only on stable's branch shows as not explained; repositories the release does not "
        "name are not read; nothing is matched against the security advisory.",
    ]
    return "\n".join(out)
