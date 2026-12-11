"""Whether the nightly job builds a CEF tonight (ADR 0267, decision 1).

`gather` reads, with no build: Chrome stable's Mac release, the newest CEF branches with their
heads and pins, the public builds list's newest build serving oso's API version, the
checkout's self-built lines and the job's open pull requests. `decide` turns that into one
action, with no I/O, so that tests can try each case:

- wait: a `cef-self` pull request is open; one at a time.
- remove: the CDN has a build at least as new as the self line; propose removing it.
- build: the target branch's Chromium pin moved past the self line's, the target is a newer
  branch (a new major), the self line expires within RENEW_DAYS (a renewal), or, with no self
  line, the CDN is behind the pin and fails the ancestry check.
- check-cdn: no self line and the CDN is behind the pin: run the ancestry check on the CDN's
  Chromium, then decide again with its result.
- blocked: two builds of this target failed; the author removes the failures mark.
- none: nothing to do, with the reason.
"""

import datetime
import re

import ancestry

CEF_REPO = "https://github.com/chromiumembedded/cef.git"
COMPAT_URL = "https://raw.githubusercontent.com/chromiumembedded/cef/{commit}/CHROMIUM_BUILD_COMPATIBILITY.txt"
# The newest numbered branches looked at; CEF keeps a few active.
BRANCHES_READ = 4
RENEW_DAYS = 7
FAILURES_BLOCK = 2

BRANCH_REF_RE = re.compile(r"^([0-9a-f]{40})\trefs/heads/([0-9]{4,5})$")
COMPAT_CHROMIUM_RE = re.compile(r"'chromium_checkout':\s*'refs/tags/([0-9.]+)'")
COMPAT_DEPOT_RE = re.compile(r"'depot_tools_checkout':\s*'([0-9a-f]{7,40})'")
SELF_VERSION_RE = re.compile(
    r"([0-9]{1,4})\.[0-9]{1,4}\.[0-9]{1,5}\+g([0-9a-f]{7,40})\+chromium-([0-9.]+)"
)


class TriggerError(Exception):
    """A source gave something the trigger cannot read."""


def branches(ls_remote):
    """CEF's numbered branches from `git ls-remote --heads`, as (number, head), highest first."""
    found = []
    for line in ls_remote.splitlines():
        m = BRANCH_REF_RE.fullmatch(line)
        if m:
            found.append((int(m.group(2)), m.group(1)))
    found.sort(reverse=True)
    return found


def compat(text):
    """The Chromium version and depot_tools commit a CHROMIUM_BUILD_COMPATIBILITY.txt pins."""
    chromium, depot = COMPAT_CHROMIUM_RE.search(text), COMPAT_DEPOT_RE.search(text)
    if not chromium or not depot:
        raise TriggerError("CHROMIUM_BUILD_COMPATIBILITY.txt names no Chromium tag or depot_tools")
    ancestry.chromium_key(chromium.group(1))
    return chromium.group(1), depot.group(1)


def major(chromium):
    return ancestry.chromium_key(chromium)[0]


def self_parts(version):
    """A self-built version's CEF major, short commit and Chromium version."""
    m = SELF_VERSION_RE.fullmatch(version)
    if not m:
        raise TriggerError(f"unexpected CEF version {version!r}")
    return int(m.group(1)), m.group(2), m.group(3)


def target_key(target):
    return f"{target['branch']}@{target['chromium']}"


def decide(state):
    """The action for `state` (see the module's comment); pure."""
    open_prs = state.get("open_prs") or []
    if open_prs:
        return {"action": "wait", "reason": f"the pull request of {open_prs[0]} is open"}
    stable = state["stable"]
    selfs = state.get("selfs") or []
    own = max(selfs, key=lambda s: state["order"](s["version"])) if selfs else None
    floor = major(stable)
    if own:
        floor = max(floor, self_parts(own["version"])[0])
    eligible = [b for b in state["branches"] if major(b["chromium"]) >= floor]
    if not eligible:
        return {"action": "none",
                "reason": f"no CEF branch is at or above Chromium {floor}"}
    target = min(eligible, key=lambda b: b["branch"])
    notes = []
    if ancestry.chromium_key(stable) > ancestry.chromium_key(target["chromium"]):
        notes.append(f"Chrome stable {stable} is newer than branch {target['branch']}'s "
                     f"pin {target['chromium']}: CEF has not merged it yet")
    cdn = state.get("cdn")

    def build(reason, new_major=False, renew=False):
        if state.get("failures", {}).get(target_key(target), 0) >= FAILURES_BLOCK:
            return {"action": "blocked", "target": target, "notes": notes,
                    "reason": f"{FAILURES_BLOCK} builds of {target_key(target)} failed"}
        return {"action": "build", "target": target, "reason": reason, "notes": notes,
                "new_major": new_major, "renew": renew}

    if own:
        own_major, _, own_chromium = self_parts(own["version"])
        if cdn and state["order"](cdn) >= state["order"](own["version"]):
            return {"action": "remove", "version": own["version"], "notes": notes,
                    "reason": f"the CDN's {cdn} is as new as the self-built {own['version']}"}
        if major(target["chromium"]) > own_major:
            return build(f"branch {target['branch']} is a new major", new_major=True)
        if ancestry.chromium_key(target["chromium"]) > ancestry.chromium_key(own_chromium):
            return build(f"the pin moved from {own_chromium} to {target['chromium']}")
        days = (datetime.date.fromisoformat(own["expires"]) - state["today"]).days
        if days <= RENEW_DAYS:
            return build(f"the self line expires in {days} days", renew=True)
        return {"action": "none", "notes": notes,
                "reason": f"the self-built {own['version']} is current"}

    cdn_chromium = cdn.rsplit("+chromium-", 1)[1] if cdn else None
    if cdn_chromium and ancestry.chromium_key(cdn_chromium) >= ancestry.chromium_key(target["chromium"]):
        return {"action": "none", "notes": notes,
                "reason": f"the CDN's {cdn} is at the pin {target['chromium']}"}
    new_major = cdn_chromium is None or major(target["chromium"]) > major(cdn_chromium)
    passed = state.get("cdn_ancestry")
    if cdn and passed is None:
        return {"action": "check-cdn", "chromium": cdn_chromium, "notes": notes,
                "reason": f"the CDN's {cdn} is behind the pin {target['chromium']}"}
    if passed:
        return {"action": "none", "notes": notes,
                "reason": f"the CDN's {cdn} holds Chrome stable {stable}'s commits"}
    return build(f"the CDN has nothing with Chrome stable {stable}'s commits", new_major=new_major)


def gather_branches(fetch, ls_remote_text):
    """The BRANCHES_READ newest CEF branches, each with its head and pins."""
    found = []
    for number, head in branches(ls_remote_text)[:BRANCHES_READ]:
        try:
            chromium, depot = compat(fetch(COMPAT_URL.format(commit=head)).decode("utf-8"))
        except (TriggerError, ancestry.AncestryError, UnicodeDecodeError):
            continue
        found.append({"branch": number, "commit": head, "chromium": chromium,
                      "depot_tools": depot})
    if not found:
        raise TriggerError("no CEF branch could be read")
    return found
