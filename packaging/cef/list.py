"""Finds new CEF builds for oso's browser updater and prints their list lines (ADR 0206).

Reads Spotify's CEF build index, takes the stable macOS arm64 builds not yet on the list,
downloads each one's minimal distribution into a new empty directory, checks it against the
index's size and SHA-1, computes its SHA-256, and reads the CEF, Chromium and API versions
from its headers. Nothing in the tarball is extracted or run: two headers are read from the
compressed stream into memory. The line format is in README.md.

Usage: python3 -I list.py <existing list or /dev/null> [--now <time>]
Prints the new lines on stdout, newest build first. Run with python3 -I.

A CEF built by oso's maintainers (ADR 0266) is not on that list. For one:

    python3 -I list.py self <tarball> [--built <time>] [--expires <date>]

checks the minimal tarball's name and headers as above, computes its size and SHA-256, and
prints its line for self-builds.txt, which `just dist` alone reads; `--expires` is at most 30
days after `--built` (default: now, and 30 days after it).
"""

import argparse
import datetime
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile

INDEX_URL = "https://cef-builds.spotifycdn.com/index.json"
BUILDS_URL = "https://cef-builds.spotifycdn.com/"
PLATFORM = "macosarm64"
KIND = "cef"

INDEX_MAX_BYTES = 64 * 1024 * 1024
INDEX_MAX_SECONDS = 120
BUILD_MAX_BYTES = 400 * 1024 * 1024
BUILD_MAX_SECONDS = 900
HEADER_MAX_BYTES = 1024 * 1024
# A build older than this when first seen is not listed, so that the first run does not
# fetch the whole history.
MAX_AGE_DAYS = 30
# New builds fetched in one run at most, newest first; the rest wait for the next run.
MAX_BUILDS_PER_RUN = 3

VERSION_RE = re.compile(
    r"(?P<cef>(?P<major>[0-9]{1,4})\.(?P<minor>[0-9]{1,4})\.(?P<patch>[0-9]{1,5}))"
    r"\+g(?P<commit>[0-9a-f]{7,40})"
    r"\+chromium-(?P<chromium>[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\.[0-9]{1,5})"
)
SHA1_RE = re.compile(r"[0-9a-f]{40}")
# Spotify's times have up to six digits of fraction and a Z.
TIME_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]{1,6})?Z")
# A self-built build's line (ADR 0266): its file name in place of an address, and the date
# after which `just dist` refuses it. The same pattern as browser-bundle.sh's self_re.
SELF_LINE_RE = re.compile(
    r"self (?P<version>[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\+g[0-9a-f]{7,40}"
    r"\+chromium-[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\.[0-9]{1,5}) "
    r"(?P<api_min>[0-9]{5}) (?P<api_last>[0-9]{5}) "
    r"(?P<file>cef_binary_[0-9.]+\+g[0-9a-f]+\+chromium-[0-9.]+_macosarm64_minimal\.tar\.bz2) "
    r"(?P<size>[0-9]{1,9}) (?P<sha256>[0-9a-f]{64}) "
    r"(?P<built>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z) "
    r"(?P<expires>[0-9]{4}-[0-9]{2}-[0-9]{2})"
)
# The longest a self-built build may be used after it was built (ADR 0266).
SELF_MAX_DAYS = 30
# The same pattern as the workflow's publish job, which checks every line again.
LINE_RE = re.compile(
    r"cef [0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\+g[0-9a-f]{7,40}"
    r"\+chromium-[0-9]{1,4}\.[0-9]{1,4}\.[0-9]{1,5}\.[0-9]{1,5} [0-9]{5} [0-9]{5} "
    r"https://cef-builds\.spotifycdn\.com/cef_binary_[0-9.]+%2Bg[0-9a-f]+%2Bchromium-[0-9.]+"
    r"_macosarm64_minimal\.tar\.bz2 [0-9]{1,9} [0-9a-f]{64} "
    r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z "
    r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z"
)


class ListError(Exception):
    """A build or the index failed a check."""


def utc_text(when):
    return when.astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def parse_time(text):
    if not isinstance(text, str) or not TIME_RE.fullmatch(text):
        raise ListError(f"unexpected time {text!r}")
    return datetime.datetime.fromisoformat(text.replace("Z", "+00:00"))


def listed_versions(list_text):
    """The versions already on the list, of every kind."""
    versions = set()
    for line in list_text.splitlines():
        if not line or line.startswith("#"):
            continue
        fields = line.split(" ")
        if len(fields) >= 2:
            versions.add((fields[0], fields[1]))
    return versions


def version_key(version):
    """The order of two CEF versions, as `sort -V` gives it for these names (browser-bundle.sh's
    `newer_than`): CEF's three numbers, then Chromium's four, then the commit."""
    m = VERSION_RE.fullmatch(version)
    if not m:
        raise ListError(f"unexpected version {version!r}")
    return (
        int(m["major"]),
        int(m["minor"]),
        int(m["patch"]),
        tuple(int(part) for part in m["chromium"].split(".")),
        m["commit"],
    )


def newest_serving(list_text, api):
    """The newest version of the public builds list that serves the API version `api`, or None.
    Every line but a comment must be in the list's format, as `just dist` reads it."""
    newest = None
    for line in list_text.splitlines():
        if not line or line.startswith("#"):
            continue
        if not LINE_RE.fullmatch(line):
            raise ListError(f"the builds list has a line not in its format: {line}")
        fields = line.split(" ")
        version, low, high = fields[1], int(fields[2]), int(fields[3])
        if low <= api <= high and (newest is None or version_key(version) > version_key(newest)):
            newest = version
    return newest


def file_name(version):
    return f"cef_binary_{version}_{PLATFORM}_minimal.tar.bz2"


def address(version):
    return BUILDS_URL + file_name(version).replace("+", "%2B")


def candidates(index, listed, now):
    """The stable builds' minimal files not yet listed, newest first, at most a run's worth."""
    try:
        versions = index[PLATFORM]["versions"]
    except (KeyError, TypeError) as e:
        raise ListError(f"index has no {PLATFORM} versions") from e
    if not isinstance(versions, list):
        raise ListError("index versions is not a list")
    found = {}
    for entry in versions:
        if not isinstance(entry, dict) or entry.get("channel") != "stable":
            continue
        version = entry.get("cef_version")
        if not isinstance(version, str) or not VERSION_RE.fullmatch(version):
            print(f"skipped: unexpected version {version!r}", file=sys.stderr)
            continue
        if (KIND, version) in listed or version in found:
            continue
        files = entry.get("files")
        if not isinstance(files, list):
            continue
        minimal = [f for f in files if isinstance(f, dict) and f.get("type") == "minimal"]
        if len(minimal) != 1:
            continue
        f = minimal[0]
        if f.get("name") != file_name(version):
            print(f"skipped {version}: unexpected file name {f.get('name')!r}", file=sys.stderr)
            continue
        sha1, size = f.get("sha1"), f.get("size")
        if not isinstance(sha1, str) or not SHA1_RE.fullmatch(sha1):
            print(f"skipped {version}: unexpected sha1", file=sys.stderr)
            continue
        if not isinstance(size, int) or isinstance(size, bool) or not 0 < size <= BUILD_MAX_BYTES:
            print(f"skipped {version}: size {size!r} outside the limit", file=sys.stderr)
            continue
        try:
            appeared = parse_time(f.get("last_modified"))
        except ListError as e:
            print(f"skipped {version}: {e}", file=sys.stderr)
            continue
        if now - appeared > datetime.timedelta(days=MAX_AGE_DAYS) or appeared > now:
            continue
        found[version] = {"version": version, "sha1": sha1, "size": size, "appeared": appeared}
    newest = sorted(found.values(), key=lambda b: b["appeared"], reverse=True)
    return newest[:MAX_BUILDS_PER_RUN]


def curl(url, out, max_bytes, max_seconds):
    """Fetches one address over HTTPS with a size and a time limit."""
    subprocess.run(
        [
            "curl",
            "--proto", "=https",
            "--proto-redir", "=https",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs", "3",
            "--max-filesize", str(max_bytes),
            "--max-time", str(max_seconds),
            "--output", out,
            "--",
            url,
        ],
        check=True,
        stdin=subprocess.DEVNULL,
    )
    if os.path.getsize(out) > max_bytes:
        raise ListError(f"{url} is larger than {max_bytes} bytes")


def read_headers(path, version):
    """Reads include/cef_version.h and include/cef_api_versions.h from the tarball's stream."""
    root = f"cef_binary_{version}_{PLATFORM}_minimal/include/"
    wanted = {root + "cef_version.h": None, root + "cef_api_versions.h": None}
    with tarfile.open(path, mode="r|bz2") as tar:
        for member in tar:
            if member.name not in wanted:
                continue
            if not member.isfile() or member.size > HEADER_MAX_BYTES:
                raise ListError(f"{member.name} is not a small regular file")
            data = tar.extractfile(member).read(HEADER_MAX_BYTES + 1)
            wanted[member.name] = data.decode("utf-8", errors="strict")
            if all(v is not None for v in wanted.values()):
                break
    missing = [name for name, text in wanted.items() if text is None]
    if missing:
        raise ListError(f"missing headers: {', '.join(missing)}")
    return wanted[root + "cef_version.h"], wanted[root + "cef_api_versions.h"]


def define(text, name):
    """The value of one `#define NAME value` line; exactly one must be there."""
    values = re.findall(rf"^#define {name}[ \t]+(.+?)[ \t]*$", text, flags=re.MULTILINE)
    if len(values) != 1:
        raise ListError(f"{name} is defined {len(values)} times")
    return values[0]


def api_number(text, name):
    """CEF_API_VERSION_MIN and _LAST are defined as CEF_API_VERSION_<number>."""
    value = define(text, name)
    m = re.fullmatch(r"CEF_API_VERSION_([0-9]{5})", value)
    if not m:
        raise ListError(f"{name} is {value!r}")
    return int(m.group(1))


def check_headers(version_h, api_h, version):
    """The headers' versions match the index's, and their API range is sane."""
    v = VERSION_RE.fullmatch(version)
    if define(version_h, "CEF_VERSION") != f'"{version}"':
        raise ListError("CEF_VERSION does not match the index")
    chromium = ".".join(
        define(version_h, f"CHROME_VERSION_{part}")
        for part in ("MAJOR", "MINOR", "BUILD", "PATCH")
    )
    if chromium != v.group("chromium"):
        raise ListError(f"Chromium {chromium} does not match the index")
    low = api_number(api_h, "CEF_API_VERSION_MIN")
    high = api_number(api_h, "CEF_API_VERSION_LAST")
    if low > high:
        raise ListError(f"API range {low}..{high} is empty")
    return low, high


def hash_file(path):
    sha1, sha256 = hashlib.sha1(), hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1024 * 1024):
            sha1.update(chunk)
            sha256.update(chunk)
    return sha1.hexdigest(), sha256.hexdigest()


def list_line(build, sha256, low, high, listed_at):
    line = " ".join(
        [
            KIND,
            build["version"],
            str(low),
            str(high),
            address(build["version"]),
            str(build["size"]),
            sha256,
            utc_text(build["appeared"]),
            utc_text(listed_at),
        ]
    )
    if not LINE_RE.fullmatch(line):
        raise ListError(f"line does not match the format: {line}")
    return line


def check_build(build, work):
    """Downloads one build into a new empty directory, checks it, and returns its line."""
    directory = tempfile.mkdtemp(prefix="cef-build.", dir=work)
    try:
        path = os.path.join(directory, "build.tar.bz2")
        curl(address(build["version"]), path, BUILD_MAX_BYTES, BUILD_MAX_SECONDS)
        if os.path.getsize(path) != build["size"]:
            raise ListError("size does not match the index")
        sha1, sha256 = hash_file(path)
        if sha1 != build["sha1"]:
            raise ListError("SHA-1 does not match the index")
        version_h, api_h = read_headers(path, build["version"])
        low, high = check_headers(version_h, api_h, build["version"])
        return list_line(build, sha256, low, high, datetime.datetime.now(datetime.timezone.utc))
    finally:
        shutil.rmtree(directory, ignore_errors=True)


def check_self_line(line):
    """Fails unless `line` is a self-builds line (ADR 0266): its format, its file name made from
    its version, a non-empty API range, a size within the limit, and an expiry date no earlier
    than the day it was built and at most SELF_MAX_DAYS after it. Returns its fields."""
    m = SELF_LINE_RE.fullmatch(line)
    if not m:
        raise ListError(f"not a self-builds line: {line}")
    if m["file"] != file_name(m["version"]):
        raise ListError(f"{m['file']} is not the file name of {m['version']}")
    if int(m["api_min"]) > int(m["api_last"]):
        raise ListError(f"API range {m['api_min']}..{m['api_last']} is empty")
    if not 0 < int(m["size"]) <= BUILD_MAX_BYTES:
        raise ListError(f"size {m['size']} outside the limit")
    built = parse_time(m["built"])
    try:
        expires = datetime.date.fromisoformat(m["expires"])
    except ValueError as e:
        raise ListError(f"unexpected date {m['expires']!r}") from e
    days = (expires - built.date()).days
    if not 0 <= days <= SELF_MAX_DAYS:
        raise ListError(f"expires {days} days after it was built, not 0 to {SELF_MAX_DAYS}")
    return m.groupdict()


def check_self_list(text):
    """The lines of self-builds.txt, each checked, at most one per version. A comment and an
    empty line are skipped."""
    lines, versions = [], set()
    for line in text.splitlines():
        if not line or line.startswith("#"):
            continue
        fields = check_self_line(line)
        if fields["version"] in versions:
            raise ListError(f"{fields['version']} has two lines")
        versions.add(fields["version"])
        lines.append(fields)
    return lines


def self_line(path, built, expires=None):
    """The self-builds line of the self-built minimal tarball at `path` (ADR 0266), built at
    `built`: its version from its name, checked against its headers, which give its API range;
    its size and SHA-256; and `expires`, by default SELF_MAX_DAYS after `built`."""
    name = os.path.basename(path)
    m = re.fullmatch(rf"cef_binary_(.+)_{PLATFORM}_minimal\.tar\.bz2", name)
    if not m or not VERSION_RE.fullmatch(m.group(1)):
        raise ListError(f"{name} is not named cef_binary_<version>_{PLATFORM}_minimal.tar.bz2")
    version = m.group(1)
    size = os.path.getsize(path)
    if not 0 < size <= BUILD_MAX_BYTES:
        raise ListError(f"{name} has {size} bytes, outside the limit")
    _, sha256 = hash_file(path)
    version_h, api_h = read_headers(path, version)
    low, high = check_headers(version_h, api_h, version)
    if expires is None:
        expires = built.date() + datetime.timedelta(days=SELF_MAX_DAYS)
    line = " ".join(
        ["self", version, str(low), str(high), name, str(size), sha256, utc_text(built),
         expires.isoformat()]
    )
    check_self_line(line)
    return line


def self_main(argv):
    parser = argparse.ArgumentParser(description="Prints a self-built build's line (ADR 0266).")
    parser.add_argument("tarball", help="the minimal distribution's tarball")
    parser.add_argument("--built", help="when it was built, as 2026-12-11T09:00:00Z (default: now)")
    parser.add_argument("--expires", help="the last day just dist takes it, as 2027-01-10")
    args = parser.parse_args(argv)
    built = parse_time(args.built) if args.built else datetime.datetime.now(datetime.timezone.utc)
    expires = None
    if args.expires:
        try:
            expires = datetime.date.fromisoformat(args.expires)
        except ValueError as e:
            raise ListError(f"unexpected date {args.expires!r}") from e
    print(self_line(args.tarball, built, expires))
    return 0


def main(argv):
    if argv[:1] == ["self"]:
        try:
            return self_main(argv[1:])
        except (ListError, OSError, ValueError, EOFError, tarfile.TarError) as e:
            print(f"failed: {e}", file=sys.stderr)
            return 1
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("list", help="the list as it is, or /dev/null")
    parser.add_argument("--work", help="where new empty directories go (default: a temporary one)")
    parser.add_argument("--now", help="the time to measure ages from, as 2026-11-30T07:00:00Z")
    args = parser.parse_args(argv)

    with open(args.list, encoding="ascii") as f:
        listed = listed_versions(f.read())
    now = parse_time(args.now) if args.now else datetime.datetime.now(datetime.timezone.utc)

    work = tempfile.mkdtemp(prefix="cef-list.", dir=args.work)
    failed = 0
    try:
        index_dir = tempfile.mkdtemp(prefix="cef-index.", dir=work)
        index_path = os.path.join(index_dir, "index.json")
        curl(INDEX_URL, index_path, INDEX_MAX_BYTES, INDEX_MAX_SECONDS)
        with open(index_path, encoding="utf-8") as f:
            index = json.load(f)
        shutil.rmtree(index_dir)
        for build in candidates(index, listed, now):
            try:
                print(check_build(build, work), flush=True)
            # ValueError covers headers that are not UTF-8, EOFError a cut bzip2 stream.
            except (
                ListError,
                OSError,
                ValueError,
                EOFError,
                subprocess.CalledProcessError,
                tarfile.TarError,
            ) as e:
                print(f"failed {build['version']}: {e}", file=sys.stderr)
                failed += 1
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
