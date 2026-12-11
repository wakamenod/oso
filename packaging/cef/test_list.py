"""Tests for list.py, with a made-up index and tarball and no network.

Run: python3 -I -B -m unittest discover -s packaging/cef
"""

import datetime
import hashlib
import importlib
import io
import os
import shutil
import tarfile
import tempfile
import unittest
from unittest import mock

cef_list = importlib.import_module("list")

NOW = datetime.datetime(2026, 11, 30, 7, 0, 0, tzinfo=datetime.timezone.utc)
VERSION = "158.0.6+g23f1736+chromium-158.0.8127.89"
OLDER = "158.0.3+g8c29be2+chromium-158.0.8127.18"

VERSION_H = f"""// Generated.
#define CEF_VERSION "{VERSION}"
#define CEF_VERSION_MAJOR 158
#define CHROME_VERSION_MAJOR 158
#define CHROME_VERSION_MINOR 0
#define CHROME_VERSION_BUILD 8127
#define CHROME_VERSION_PATCH 89
"""
API_H = """#define CEF_API_VERSION_13300 13300
#define CEF_API_VERSION_15800 15800
#define CEF_API_VERSION_MIN CEF_API_VERSION_13300
#define CEF_API_VERSION_LAST CEF_API_VERSION_15800
"""


def make_tarball(path, version, headers):
    root = f"cef_binary_{version}_macosarm64_minimal/"
    with tarfile.open(path, mode="w:bz2") as tar:
        for name, text in [("README.txt", "x" * 1000), *headers.items()]:
            data = text.encode()
            info = tarfile.TarInfo(root + name)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))


def file_entry(version, kind, sha1, size, modified):
    suffix = "" if kind == "standard" else f"_{kind}"
    return {
        "last_modified": modified,
        "name": f"cef_binary_{version}_macosarm64{suffix}.tar.bz2",
        "sha1": sha1,
        "size": size,
        "type": kind,
    }


def index_of(*entries):
    return {"macosarm64": {"versions": list(entries)}, "linux64": {"versions": []}}


def entry(version, channel="stable", sha1="a" * 40, size=1000, modified="2026-11-25T05:31:04.799000Z"):
    return {
        "cef_version": version,
        "channel": channel,
        "files": [
            file_entry(version, "standard", "b" * 40, 5000, modified),
            file_entry(version, "minimal", sha1, size, modified),
        ],
    }


class CandidatesTest(unittest.TestCase):
    def test_takes_new_stable_minimal_builds_newest_first(self):
        index = index_of(
            entry(OLDER, modified="2026-11-20T05:16:29.416000Z"),
            entry(VERSION),
            entry("157.0.1+gabcdef0+chromium-157.0.1.1", channel="beta"),
        )
        found = cef_list.candidates(index, set(), NOW)
        self.assertEqual([b["version"] for b in found], [VERSION, OLDER])
        self.assertEqual(found[0]["size"], 1000)
        self.assertEqual(cef_list.utc_text(found[0]["appeared"]), "2026-11-25T05:31:04Z")

    def test_skips_listed_old_and_future_builds(self):
        index = index_of(
            entry(VERSION),
            entry(OLDER, modified="2026-10-01T00:00:00Z"),
            entry("159.0.1+gabcdef0+chromium-159.0.1.1", modified="2026-12-01T00:00:00Z"),
        )
        self.assertEqual(cef_list.candidates(index, {("cef", VERSION)}, NOW), [])

    def test_at_most_a_runs_worth(self):
        entries = [
            entry(f"158.0.{n}+gabcdef0+chromium-158.0.8127.{n}", modified=f"2026-11-{10 + n}T00:00:00Z")
            for n in range(6)
        ]
        found = cef_list.candidates(index_of(*entries), set(), NOW)
        self.assertEqual(len(found), cef_list.MAX_BUILDS_PER_RUN)
        self.assertEqual(found[0]["version"], "158.0.5+gabcdef0+chromium-158.0.8127.5")

    def test_skips_crafted_entries(self):
        bad_name = entry(VERSION)
        bad_name["files"][1]["name"] = "../cef_binary_x_minimal.tar.bz2"
        index = index_of(
            entry("158.0.6 evil"),
            entry("158.0.6+g23f1736+chromium-158.0.8127.89/../x"),
            bad_name,
            entry(OLDER, sha1="A" * 40),
            entry(OLDER, size=cef_list.BUILD_MAX_BYTES + 1),
            entry(OLDER, size=True),
            entry(OLDER, modified="yesterday"),
        )
        self.assertEqual(cef_list.candidates(index, set(), NOW), [])

    def test_refuses_an_index_without_the_platform(self):
        with self.assertRaises(cef_list.ListError):
            cef_list.candidates({"linux64": {"versions": []}}, set(), NOW)


class ListTextTest(unittest.TestCase):
    def test_reads_versions_and_skips_comments(self):
        text = "# oso CEF builds list, format 1\n\ncef 1.2.3+gabcdef0+chromium-1.2.3.4 x\n"
        self.assertEqual(
            cef_list.listed_versions(text), {("cef", "1.2.3+gabcdef0+chromium-1.2.3.4")}
        )

    def test_address_escapes_plus(self):
        self.assertEqual(
            cef_list.address(VERSION),
            "https://cef-builds.spotifycdn.com/cef_binary_158.0.6%2Bg23f1736"
            "%2Bchromium-158.0.8127.89_macosarm64_minimal.tar.bz2",
        )


def cdn_line(version, low=13300, high=15800):
    return (
        f"cef {version} {low} {high} {cef_list.address(version)} 1000 {'0' * 64} "
        "2026-11-25T05:31:04Z 2026-11-30T13:06:40Z"
    )


class OrderTest(unittest.TestCase):
    def test_orders_as_sort_v_does(self):
        ordered = [
            OLDER,
            VERSION,
            "158.0.10+g0000000+chromium-158.0.8127.120",
            "160.0.2+g958fac9+chromium-160.0.8195.7",
            "160.0.3+g1234567+chromium-160.0.8195.20",
        ]
        self.assertEqual(sorted(reversed(ordered), key=cef_list.version_key), ordered)
        with self.assertRaises(cef_list.ListError):
            cef_list.version_key("160.0.2")

    def test_newest_serving_reads_the_api_range(self):
        text = "\n".join(
            [
                "# oso CEF builds list, format 1",
                cdn_line(OLDER),
                cdn_line(VERSION),
                cdn_line("161.0.1+gabcdef0+chromium-161.0.8200.1", 15900, 16100),
                "",
            ]
        )
        self.assertEqual(cef_list.newest_serving(text, 15800), VERSION)
        self.assertEqual(cef_list.newest_serving(text, 16000), "161.0.1+gabcdef0+chromium-161.0.8200.1")
        self.assertIsNone(cef_list.newest_serving(text, 12000))
        with self.assertRaises(cef_list.ListError):
            cef_list.newest_serving(text + "cef broken\n", 15800)


class HeadersTest(unittest.TestCase):
    def test_reads_the_api_range(self):
        self.assertEqual(cef_list.check_headers(VERSION_H, API_H, VERSION), (13300, 15800))

    def test_refuses_a_version_other_than_the_index(self):
        with self.assertRaises(cef_list.ListError):
            cef_list.check_headers(VERSION_H, API_H, OLDER)
        with self.assertRaises(cef_list.ListError):
            cef_list.check_headers(VERSION_H.replace("PATCH 89", "PATCH 90"), API_H, VERSION)

    def test_refuses_odd_api_defines(self):
        for api in [
            API_H.replace("MIN CEF_API_VERSION_13300", "MIN 13300"),
            API_H + "#define CEF_API_VERSION_LAST CEF_API_VERSION_99999\n",
            API_H.replace("MIN CEF_API_VERSION_13300", "MIN CEF_API_VERSION_99999"),
            "",
        ]:
            with self.assertRaises(cef_list.ListError):
                cef_list.check_headers(VERSION_H, api, VERSION)


class CheckBuildTest(unittest.TestCase):
    def setUp(self):
        self.fixtures = tempfile.mkdtemp()
        self.work = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.fixtures)
        self.addCleanup(shutil.rmtree, self.work)

    def build(self, headers):
        path = os.path.join(self.fixtures, "fixture.tar.bz2")
        make_tarball(path, VERSION, headers)
        with open(path, "rb") as f:
            data = f.read()
        build = {
            "version": VERSION,
            "sha1": hashlib.sha1(data).hexdigest(),
            "size": len(data),
            "appeared": datetime.datetime(2026, 11, 25, 5, 31, 4, tzinfo=datetime.timezone.utc),
        }
        return path, build, hashlib.sha256(data).hexdigest()

    def check(self, path, build):
        def fake_curl(url, out, max_bytes, max_seconds):
            self.assertEqual(url, cef_list.address(VERSION))
            self.assertEqual(os.listdir(os.path.dirname(out)), [])
            shutil.copyfile(path, out)

        with mock.patch.object(cef_list, "curl", fake_curl):
            return cef_list.check_build(build, self.work)

    def test_writes_one_line(self):
        path, build, sha256 = self.build(
            {"include/cef_version.h": VERSION_H, "include/cef_api_versions.h": API_H}
        )
        line = self.check(path, build)
        fields = line.split(" ")
        self.assertEqual(fields[:4], ["cef", VERSION, "13300", "15800"])
        self.assertEqual(fields[4], cef_list.address(VERSION))
        self.assertEqual(fields[5:8], [str(build["size"]), sha256, "2026-11-25T05:31:04Z"])
        self.assertEqual(len(fields), 9)
        self.assertEqual(os.listdir(self.work), [])

    def test_refuses_a_wrong_sha1_or_size(self):
        path, build, _ = self.build(
            {"include/cef_version.h": VERSION_H, "include/cef_api_versions.h": API_H}
        )
        with self.assertRaises(cef_list.ListError):
            self.check(path, dict(build, sha1="0" * 40))
        with self.assertRaises(cef_list.ListError):
            self.check(path, dict(build, size=build["size"] + 1))
        self.assertEqual(os.listdir(self.work), [])

    def test_refuses_missing_or_large_headers(self):
        path, build, _ = self.build({"include/cef_version.h": VERSION_H})
        with self.assertRaises(cef_list.ListError):
            self.check(path, build)
        big = API_H + "//" + "x" * cef_list.HEADER_MAX_BYTES
        path, build, _ = self.build(
            {"include/cef_version.h": VERSION_H, "include/cef_api_versions.h": big}
        )
        with self.assertRaises(cef_list.ListError):
            self.check(path, build)


class SelfBuildTest(unittest.TestCase):
    """A self-built build's line (ADR 0266)."""

    BUILT = datetime.datetime(2026, 12, 11, 9, 0, 0, tzinfo=datetime.timezone.utc)

    def setUp(self):
        self.fixtures = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.fixtures)

    def tarball(self, headers, name=None):
        path = os.path.join(self.fixtures, name or cef_list.file_name(VERSION))
        make_tarball(path, VERSION, headers)
        with open(path, "rb") as f:
            data = f.read()
        return path, len(data), hashlib.sha256(data).hexdigest()

    def good(self):
        return self.tarball(
            {"include/cef_version.h": VERSION_H, "include/cef_api_versions.h": API_H}
        )

    def test_writes_one_line(self):
        path, size, sha256 = self.good()
        line = cef_list.self_line(path, self.BUILT)
        self.assertEqual(
            line.split(" "),
            [
                "self",
                VERSION,
                "13300",
                "15800",
                cef_list.file_name(VERSION),
                str(size),
                sha256,
                "2026-12-11T09:00:00Z",
                "2027-01-10",
            ],
        )
        self.assertEqual(cef_list.check_self_list(f"# c\n\n{line}\n")[0]["sha256"], sha256)

    def test_takes_an_earlier_expiry(self):
        path, _, _ = self.good()
        line = cef_list.self_line(path, self.BUILT, datetime.date(2026, 12, 20))
        self.assertTrue(line.endswith(" 2026-12-20"))

    def test_refuses_a_late_or_early_expiry(self):
        path, _, _ = self.good()
        for expires in (datetime.date(2027, 1, 11), datetime.date(2026, 12, 10)):
            with self.assertRaises(cef_list.ListError):
                cef_list.self_line(path, self.BUILT, expires)

    def test_refuses_a_tarball_named_otherwise(self):
        path, _, _ = self.tarball(
            {"include/cef_version.h": VERSION_H, "include/cef_api_versions.h": API_H},
            name="build.tar.bz2",
        )
        with self.assertRaises(cef_list.ListError):
            cef_list.self_line(path, self.BUILT)

    def test_refuses_headers_of_another_version(self):
        path, _, _ = self.tarball(
            {
                "include/cef_version.h": VERSION_H.replace(VERSION, OLDER),
                "include/cef_api_versions.h": API_H,
            }
        )
        with self.assertRaises(cef_list.ListError):
            cef_list.self_line(path, self.BUILT)

    def test_refuses_broken_lines_and_two_of_a_version(self):
        path, _, _ = self.good()
        line = cef_list.self_line(path, self.BUILT)
        fields = line.split(" ")
        broken = [
            " ".join(["cef", *fields[1:]]),
            " ".join([*fields[:4], cef_list.file_name(OLDER), *fields[5:]]),
            " ".join([*fields[:2], "15800", "13300", *fields[4:]]),
            " ".join([*fields[:5], "0", *fields[6:]]),
            " ".join([*fields[:6], fields[6].upper(), *fields[7:]]),
            " ".join([*fields[:8], "2026-02-30"]),
            line + " ",
        ]
        for bad in broken:
            with self.assertRaises(cef_list.ListError, msg=bad):
                cef_list.check_self_line(bad)
        with self.assertRaises(cef_list.ListError):
            cef_list.check_self_list(f"{line}\n{line}\n")

    def test_the_committed_list_holds_to_the_format(self):
        here = os.path.dirname(os.path.abspath(__file__))
        with open(os.path.join(here, "self-builds.txt"), encoding="ascii") as f:
            cef_list.check_self_list(f.read())


if __name__ == "__main__":
    unittest.main()
