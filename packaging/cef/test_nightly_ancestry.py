"""Tests for nightly/ancestry.py, on made-up gitiles and chromiumdash answers; no network.

Run: python3 -I -B -m unittest discover -s packaging/cef
"""

import base64
import json
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "nightly"))
import ancestry  # noqa: E402

C = ancestry.CHROMIUM
V8 = ancestry.REPOS["v8"][0]
BUILT, STABLE = "160.0.8195.7", "160.0.8195.19"
BASE = "b" * 40
V8_BUILT, V8_STABLE = "1" * 40, "2" * 40
PICKED_EARLIER, LATE, OTHER, V8_ORIGINAL = "3" * 40, "4" * 40, "5" * 40, "6" * 40


def h(n):
    return f"{n:040x}"


def entry(commit, message):
    return {"commit": commit, "message": message}


def gitiles(*entries, next_page=None):
    page = {"log": list(entries)}
    if next_page:
        page["next"] = next_page
    return (")]}'\n" + json.dumps(page)).encode()


def pick(subject, original, position=None):
    quoted = f"> Cr-Commit-Position: refs/heads/main@{{#{position}}}\n" if position else ""
    return f"{subject}\n\nOriginal change's description:\n> {subject}\n{quoted}\n(cherry picked from commit {original})\n\nCr-Commit-Position: refs/branch-heads/8195@{{#9}}\n"


def release(hashes=None):
    return json.dumps([{"version": STABLE, "hashes": hashes or {"chromium": h(99), "v8": V8_STABLE}}]).encode()


DEPS = f"""vars = {{
  'v8_revision': '{V8_BUILT}',
  'skia_revision': '{h(7)}',
}}
deps = {{
  'src/third_party/webrtc':
    Var('webrtc_git') + '/src.git' + '@' + '{h(8)}',
}}
"""


def answers(unexplained=True):
    stable_commits = [
        entry(h(1), f"Incrementing VERSION to {STABLE}\n"),
        entry(h(2), pick("Fix A", h(50), position=1758000)),
        entry(h(3), pick("Fix B", PICKED_EARLIER, position=1760001)),
        entry(h(4), pick("Fix C", LATE, position=1760002)),
    ]
    if unexplained:
        stable_commits += [entry(h(5), pick("Fix `D` @someone", OTHER, position=1760003)),
                           entry(h(6), "A change made on the branch alone\n")]
    return {
        f"{ancestry.DASH}/fetch_releases?channel=Stable&platform=Mac&num=1": release(),
        f"{C}/+log/refs/tags/{BUILT}?format=JSON&n=1": gitiles(entry(h(9), (
            f"Incrementing VERSION to {BUILT}\n\nCr-Commit-Position: refs/branch-heads/8195@{{#7}}\n"
            f"Cr-Branched-From: {BASE}-refs/heads/main@{{#1758256}}\n"))),
        f"{C}/+log/{BASE}..refs/tags/{BUILT}?format=JSON&n=500": gitiles(
            entry(h(10), pick("Fix B", PICKED_EARLIER, position=1760001))),
        f"{C}/+log/refs/tags/{BUILT}..refs/tags/{STABLE}?format=JSON&n=500": gitiles(*stable_commits),
        f"{C}/+log/refs/tags/{BUILT}..{LATE}?format=JSON&n=1": gitiles(),
        f"{C}/+log/refs/tags/{BUILT}..{OTHER}?format=JSON&n=1": gitiles(entry(OTHER, "Fix D\n")),
        f"{C}/+/refs/tags/{BUILT}/DEPS?format=TEXT": base64.b64encode(DEPS.encode()),
        f"{V8}/+log/{V8_BUILT}..{V8_STABLE}?format=JSON&n=500": gitiles(
            entry(h(20), "Version 16.0.226.19\n"),
            entry(h(21), f"Merged: [wasm] Fix E\n\nRevision: {V8_ORIGINAL}\n")),
        f"{V8}/+log/{V8_BUILT}..{V8_ORIGINAL}?format=JSON&n=1": gitiles(),
    }


def fetcher(table):
    def fetch(url):
        if url not in table:
            raise ancestry.AncestryError(f"no answer for {url}")
        return table[url]
    return fetch


class CheckTest(unittest.TestCase):
    def run_check(self, table):
        fetch = fetcher(table)
        return ancestry.Check(fetch).run(ancestry.chrome_stable(fetch), BUILT)

    def test_lists_what_it_cannot_explain(self):
        result = self.run_check(answers())
        self.assertFalse(result["passed"])
        self.assertEqual(result["branch_position"], 1758256)
        chromium, v8 = result["repos"]
        self.assertEqual((chromium["commits"], chromium["housekeeping"], chromium["explained"]), (6, 1, 3))
        self.assertEqual([u["commit"] for u in chromium["unexplained"]], [h(5), h(6)])
        self.assertEqual([u["why"] for u in chromium["unexplained"]],
                         ["its original is not in the build", "not a cherry-pick"])
        self.assertEqual((v8["commits"], v8["housekeeping"], v8["explained"], v8["unexplained"]), (2, 1, 1, []))

    def test_passes_when_every_commit_is_explained(self):
        self.assertTrue(self.run_check(answers(unexplained=False))["passed"])

    def test_a_repository_the_build_does_not_pin_fails_it(self):
        table = answers(unexplained=False)
        table[f"{ancestry.DASH}/fetch_releases?channel=Stable&platform=Mac&num=1"] = release(
            {"chromium": h(99), "v8": V8_STABLE, "dawn": h(77)})
        result = self.run_check(table)
        self.assertEqual(result["not_read"], ["dawn"])
        self.assertFalse(result["passed"])

    def test_markdown_makes_upstream_text_inert(self):
        text = ancestry.markdown(self.run_check(answers()))
        self.assertIn("**Not passed**", text)
        self.assertIn("`Fix 'D' @someone`", text)
        self.assertNotIn("`D`", text)
        self.assertIn("| chromium | 6 | 1 | 3 | 2 |", text)

    def test_follows_pages_and_stops_at_the_limit(self):
        url = f"{C}/+log/a..b?format=JSON&n=500"
        table = {url: gitiles(entry(h(1), "one\n"), next_page=h(2)),
                 url + f"&s={h(2)}": gitiles(entry(h(2), "two\n"))}
        self.assertEqual([c for c, _ in ancestry.log(fetcher(table), C, "a..b")], [h(1), h(2)])
        with self.assertRaises(ancestry.AncestryError):
            ancestry.log(fetcher(table), C, "a..b", limit=1)

    def test_refuses_what_is_not_gitiles(self):
        with self.assertRaises(ancestry.AncestryError):
            ancestry.log(fetcher({f"{C}/+log/x?format=JSON&n=500": b"<html>"}), C, "x")


class PartsTest(unittest.TestCase):
    def test_deps_revisions(self):
        self.assertEqual(ancestry.deps_revisions(DEPS),
                         {"v8": V8_BUILT, "skia": h(7), "webrtc": h(8)})

    def test_chrome_stable_refuses_odd_answers(self):
        for body in [b"[]", json.dumps([{"version": "160", "hashes": {"chromium": h(1)}}]).encode(),
                     json.dumps([{"version": STABLE, "hashes": {"v8": h(1)}}]).encode()]:
            with self.assertRaises(ancestry.AncestryError):
                ancestry.chrome_stable(lambda url, body=body: body)

    def test_inert(self):
        self.assertEqual(ancestry.inert("a `b`\nsecond line"), "`a 'b'`")
        self.assertEqual(ancestry.inert("café [x](http://y)"), "`caf? [x](http://y)`")
        self.assertEqual(len(ancestry.inert("x" * 300)), 102)


if __name__ == "__main__":
    unittest.main()
