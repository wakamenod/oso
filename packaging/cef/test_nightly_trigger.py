"""Tests for nightly/trigger.py: each case of `decide`, and reading CEF's branches and pins.

Run: python3 -I -B -m unittest discover -s packaging/cef
"""

import datetime
import importlib
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "nightly"))
import trigger  # noqa: E402

cef_list = importlib.import_module("list")

TODAY = datetime.date(2026, 12, 20)
OWN = "160.0.2+g958fac9+chromium-160.0.8195.7"


def branch(number, chromium, commit="a" * 40):
    return {"branch": number, "commit": commit, "chromium": chromium, "depot_tools": "2e69d29"}


def state(**changes):
    s = {
        "stable": "160.0.8195.19",
        "branches": [branch(8195, "160.0.8195.20"), branch(8250, "161.0.8250.3"),
                     branch(8154, "159.0.8154.59")],
        "cdn": "158.0.6+g23f1736+chromium-158.0.8127.89",
        "selfs": [{"version": OWN, "expires": "2027-01-10"}],
        "open_prs": [],
        "failures": {},
        "today": TODAY,
        "order": cef_list.version_key,
    }
    s.update(changes)
    return s


class DecideTest(unittest.TestCase):
    def test_a_moved_pin_builds_the_branch_stable_needs(self):
        d = trigger.decide(state())
        self.assertEqual(d["action"], "build")
        self.assertEqual(d["target"]["branch"], 8195)
        self.assertFalse(d["new_major"])
        self.assertFalse(d["renew"])

    def test_an_open_pull_request_waits(self):
        d = trigger.decide(state(open_prs=["cef-self/160.0.5-x-20261219"]))
        self.assertEqual(d["action"], "wait")

    def test_the_cdn_as_new_proposes_removal(self):
        for cdn in [OWN, "160.0.4+gabcdef0+chromium-160.0.8195.20"]:
            d = trigger.decide(state(cdn=cdn))
            self.assertEqual((d["action"], d["version"]), ("remove", OWN), cdn)

    def test_a_current_self_line_builds_nothing(self):
        d = trigger.decide(state(branches=[branch(8195, "160.0.8195.7")], stable="160.0.8195.7"))
        self.assertEqual(d["action"], "none")

    def test_a_line_near_its_expiry_is_renewed(self):
        d = trigger.decide(state(branches=[branch(8195, "160.0.8195.7")], stable="160.0.8195.7",
                                 selfs=[{"version": OWN, "expires": "2026-12-27"}]))
        self.assertEqual((d["action"], d["renew"]), ("build", True))

    def test_stable_on_a_new_major_builds_a_new_major(self):
        d = trigger.decide(state(stable="161.0.8250.10"))
        self.assertEqual((d["action"], d["target"]["branch"], d["new_major"]), ("build", 8250, True))

    def test_never_goes_back_below_the_self_lines_major(self):
        d = trigger.decide(state(stable="159.0.8154.60",
                                 branches=[branch(8154, "159.0.8154.60"), branch(8195, "160.0.8195.7")]))
        self.assertEqual(d["action"], "none")

    def test_a_pin_behind_stable_is_noted(self):
        d = trigger.decide(state(branches=[branch(8195, "160.0.8195.7")], stable="160.0.8195.19"))
        self.assertIn("CEF has not merged it yet", d["notes"][0])

    def test_two_failures_block_the_target(self):
        d = trigger.decide(state(failures={"8195@160.0.8195.20": 2}))
        self.assertEqual(d["action"], "blocked")
        d = trigger.decide(state(failures={"8195@160.0.8195.20": 1}))
        self.assertEqual(d["action"], "build")

    def test_no_branch_at_stables_major(self):
        d = trigger.decide(state(stable="162.0.1.1"))
        self.assertEqual(d["action"], "none")

    def test_without_a_self_line_the_cdn_at_the_pin_is_enough(self):
        d = trigger.decide(state(selfs=[], cdn="160.0.4+gabcdef0+chromium-160.0.8195.20"))
        self.assertEqual(d["action"], "none")

    def test_without_a_self_line_a_cdn_behind_is_checked_first(self):
        d = trigger.decide(state(selfs=[]))
        self.assertEqual((d["action"], d["chromium"]), ("check-cdn", "158.0.8127.89"))
        self.assertEqual(trigger.decide(state(selfs=[], cdn_ancestry=True))["action"], "none")
        d = trigger.decide(state(selfs=[], cdn_ancestry=False))
        self.assertEqual((d["action"], d["new_major"]), ("build", True))


class ReadTest(unittest.TestCase):
    def test_branches_highest_first(self):
        text = "\n".join([f"{'a' * 40}\trefs/heads/8195", f"{'b' * 40}\trefs/heads/master",
                          f"{'c' * 40}\trefs/heads/8250", f"{'d' * 40}\trefs/heads/7151"])
        self.assertEqual(trigger.branches(text), [(8250, "c" * 40), (8195, "a" * 40), (7151, "d" * 40)])

    def test_compat(self):
        text = "{\n  'chromium_checkout': 'refs/tags/160.0.8195.7',\n  'depot_tools_checkout': '2e69d2953ddf'\n}\n"
        self.assertEqual(trigger.compat(text), ("160.0.8195.7", "2e69d2953ddf"))
        with self.assertRaises(trigger.TriggerError):
            trigger.compat("{}")

    def test_gather_branches_skips_one_it_cannot_read(self):
        heads = f"{'a' * 40}\trefs/heads/8195\n{'c' * 40}\trefs/heads/8250\n"
        good = b"'chromium_checkout': 'refs/tags/160.0.8195.7',\n'depot_tools_checkout': '2e69d29'"

        def fetch(url):
            return good if "a" * 40 in url else b"broken"
        found = trigger.gather_branches(fetch, heads)
        self.assertEqual([b["branch"] for b in found], [8195])
        with self.assertRaises(trigger.TriggerError):
            trigger.gather_branches(lambda url: b"broken", heads)


if __name__ == "__main__":
    unittest.main()
