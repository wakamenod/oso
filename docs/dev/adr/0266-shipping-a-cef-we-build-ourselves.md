# 0266. Shipping a CEF we build ourselves

- Status: Accepted (the author, 2026-12-11, through the orchestrator), amended by 0267 and by
  [ADR 0272](0272-building-the-dist-on-the-authors-macbook.md) (a local `sudo install`), and by
  [ADR 0271](0271-dev-installs-fetch-the-self-built-cef.md) (dev installs fetch it too)
- Date: 2026-12-11

The author approved the draft with each recommended choice.

## Context

A dist ([ADR 0205](0205-developer-id-signing-and-notarization.md),
[ADR 0210](0210-building-the-distribution-on-the-mac-mini.md)) holds the newest CEF build of
the public builds list that serves oso's API version, 15800. The list holds only builds from
Spotify's CDN (`cef-builds.spotifycdn.com`), each checked by the daily workflow and pinned by
its size and SHA-256 ([packaging/cef/README.md](../../../packaging/cef/README.md)).
`browser-bundle.sh fetch` takes a build only from the address made from its version on that
host, and only when the list's line matches it.

The work Mac that runs a dist must have Chrome 159's security fixes by 2026-12-13. CEF has no
159 branch, and the CDN has no 160 build yet. ADR 0206 ("Updates and signing") said building
CEF ourselves would be revisited if CEF's lag behind Chrome proved too large; this is that
case.

A maintainer's Mac built CEF branch 8195 (CEF commit
`958fac9a68048a8118ca45c1781a6ad8d163fc04`, Chromium 160.0.8195.7), macOS arm64, Release, an
official build, into the minimal and standard distributions. Its version is
`160.0.2+g958fac9+chromium-160.0.8195.7`, the shape the list and oso already read. Its API
versions are CEF's as branched: 13300 to 15800, with 160's new API as `NEXT`, since
`version_manager.py` was not run. A check of commit ancestry, not of CVEs, found that 8195
holds every fix of 159's branch through 159.0.8154.59 that applies to macOS.

Three things in today's pipeline stand in the way. The list's lines and both of its readers
(`list.rs`'s `the_one`, `browser-bundle.sh`'s `listed`) require a CDN address. Both readers
refuse the whole list when any line is not a `cef` line in format 1, so a line of a new kind
on the public list would stop every install's CEF update. And the list is written by the
workflow's token, so a line on it is anchored by GitHub, not by the author.

## Decision

A self-built CEF is a stopgap, used only by `just dist`, only while it is newer than every CDN
build that serves oso's API version, and only until a date written beside it.

### 1. Provenance: recorded in the repository, rebuildable, not byte-reproducible

- Each self-built build has a record, `packaging/cef/self-built/<version>.md`, in the pull
  request that lists it. It holds:
  - who and where, by role only: a maintainer, on a maintainer's Mac, through an agent session
    the author started; the dates the build started and ended;
  - the CEF repository, branch and full commit; the Chromium tag and depot_tools commit that
    CEF's `CHROMIUM_BUILD_COMPATIBILITY.txt` pins (today `160.0.8195.7` and `2e69d29`);
  - `automate-git.py`'s arguments, and the environment it ran with (variables unset, such as
    the shell's Go settings that leaked into Dawn's generator);
  - `args.gn` of the Release output, verbatim (today: `is_official_build=true`,
    `is_debug=false`, `is_component_build=false`, `target_cpu="arm64"`, no
    `proprietary_codecs`, as the CDN's builds);
  - the toolchain: macOS version, Xcode 27.2 and its build, the SDK, the Metal Toolchain
    27B47; Chromium's own clang is fixed by the Chromium commit;
  - the outputs: the minimal tarball's name, size and SHA-256, the framework library's
    SHA-256, and `CEF_API_VERSION_MIN`, `_LAST` and the API hash for 15800 read from its
    headers;
  - the security check: the 159 fixes found by commit ancestry, its method and its limits.
- No paths, user names or machine names.
- **Re-checking:** the record is enough to rebuild. The tarball is not expected to be the same
  byte for byte (its file times differ, and a deterministic macOS build of Chromium is not
  something this record can count on), so a re-check compares versions, the API range and hash, and the framework's file
  list; equal library bytes are a bonus, not a requirement. The author decides whether a
  second build is made; this ADR does not require one.

### 2. Trust anchor: the SHA-256 committed on `main`, signed by the author's dist tag

- The builder's SHA-256 and size go into a line of `packaging/cef/self-builds.txt` on `main`,
  through a reviewed pull request. That file is a protected file (`packaging/`).
- A dist is built only from a `dist-N` tag the author signed (ADR 0210), and `just dist`
  reads the self-built line from that checkout, never from the network. So the author's
  signature on the tag covers the SHA-256, and nothing else is needed.
- No separate signature over the tarball: it would be the same key over the same claim.
- What the anchor shows is "this is what the maintainer's Mac built", not "this is clean".
  The build's integrity rests on that Mac's user account while it ran (hours, with agent
  sessions on the same Mac). For CDN builds it rests on Spotify's CI. The author accepts this
  for the stopgap.

### 3. Transport and storage: ssh to the dist build Mac, into a root-owned folder

- The maintainer copies the minimal tarball to the dist build Mac over ssh. An admin there
  puts it in `/usr/local/oso-dist/cef/`, root-owned and read-only to others, as the toolchain
  is (ADR 0210, "nothing shared between builds"). `dist` cannot write it.
- `dist-build.sh` checks that folder's ownership as it checks its other root-owned files, and
  passes it to `just dist` as `OSO_CEF_SELF_DIR`.
- Where the tarball came from does not matter: `just dist` copies it into the work directory
  and checks the copy's size and SHA-256 against the committed line before extracting it.
- A second copy stays on the maintainer's Mac until the build is removed (decision 6). No
  public upload: no release asset on the public repository and no other host. A release asset
  on the private dists repository is not used, as `dist` has no GitHub credentials.

### 4. A separate list, read only by `just dist`

- `packaging/cef/self-builds.txt`, on `main`, ASCII, one build a line, `#` for comments:

  ```text
  self VERSION API_MIN API_LAST FILE SIZE SHA256 BUILT EXPIRES
  ```

  `FILE` is `cef_binary_<version>_macosarm64_minimal.tar.bz2`, made from the version, a name
  and not an address. `BUILT` is UTC to the second; `EXPIRES` is a UTC date, at most 30 days
  after `BUILT`.
- `browser-bundle.sh fetch` reads the public list as today and, when `OSO_CEF_SELF_DIR` is
  set, the checkout's `self-builds.txt`. It takes the self-built build only if it serves oso's
  API version, is newer by version than every CDN build that does, and has not expired;
  otherwise the CDN build, as today. It says which it took, and why.
- `just dist` writes `Contents/Resources/cef-source`, sealed with the bundle: `cdn` or
  `self <sha256>`.
- Nothing else reads the separate list. The in-app updater, `verified`, `the_one` and every
  install already out there see only the public list, so none of them changes or breaks.
- **The daily workflow** writes only the `cef-builds` branch and never `main`, so it cannot
  overwrite or drop the self-built line. It must not be changed to list self-built builds, and
  it must keep listing CDN builds as today: a CDN build of 160 or later is what ends the
  stopgap.

### 5. Other Macs: the dist's signature and notarization are enough

- A Mac that installs a dist never checks CEF's tarball, whatever its source: today's CDN
  SHA-256 is checked on the dist build Mac only. It checks the app's Developer ID signature
  with oso's Team ID, notarization, spctl, the entitlements, and the `dists.txt` line's CEF
  version (ADR 0212). A self-built framework is signed and sealed the same way, so the chain
  is the same: SHA-256 checked where the dist is built, then sealed by the signature.
- Notarization scans for known malware; it says nothing about where CEF came from. Decision 2
  covers that.
- `cef-source` lets the person see which kind they run: `browser-update-check` names a
  self-built CEF and its SHA-256 in its report. It decides nothing.

### 6. Time limit: automatic in `just dist`, warned in the app, removed by a pull request

- `just dist` stops taking the self-built build as soon as the public list has a CDN build,
  serving oso's API version, of the same or a newer version, or once `EXPIRES` has passed.
  After the date it refuses to build a dist until the line is removed or renewed by a new
  pull request, so the stopgap cannot outlive a decision.
- A dist install already warns when the public list has a CEF newer than its own (ADR 0205,
  "a newer oso build is needed", louder after 7 days). That covers a self-built CEF with no
  change.
- Who: the maintainer who listed the build owns its removal, and the work state tracks it
  with the `EXPIRES` date. Once a dist with the CDN build is published, a pull request removes
  the line and its record, and the admin removes the tarball from the dist build Mac.
- If the CDN still has no fixed build by `EXPIRES`, a new self-built build of the branch's
  newest commit gets a new line and record; the old line is removed.

### 7. What else changes

- **Versions:** the self-built version fits the list's version shape, `Version::parse`,
  `dist-publish.sh`'s check and `dists.txt`. It orders above 158's, and below a later CDN
  build of branch 8195 (a higher CEF patch number) or of 161. A CDN build of the same commit
  has the same version text; decision 4 then prefers the CDN, and a dist install sees no
  change, which is right.
- **CEF API:** oso stays pinned to 15800 and needs no new bindings. The loader's
  `cef_api_hash(15800)` check runs before anything else of CEF's and refuses a framework whose
  hash differs, so a wrong build turns the browser off, not oso. The record (decision 1) holds
  the hash read from the build, checked against `CEF_API_HASH_15800` before the pull request.
- **A new major:** 160 is one, so ADR 0206's check of the input method's context on pages
  ("On every new CEF major") runs in a dev bundle with the self-built CEF before the first
  dist. `just cef-unpack` and `verified` also accept a line of the checkout's
  `self-builds.txt`, for that dev bundle only; the in-app updater never installs it.
- **Tests:** `packaging/cef/test_list.py` (a `self` line, its format, the header check
  reused from `list.py` for the record), a new `browser-bundle-test.sh` in `just
  script-tests` (`fetch` choosing self or CDN, expiry, a wrong SHA-256, a missing folder,
  `cef-source`), and `dist-build-test.sh` (the folder's ownership). In Rust, only the
  report's wording of `cef-source`, with a unit test.

## Changes to accepted ADRs

- [ADR 0205](0205-developer-id-signing-and-notarization.md), "`just dist` with the browser",
  "Its CEF, fetched afresh": a dist may instead take a self-built tarball from the dist build
  Mac's root-owned folder, checked against the line committed at the tag.
- [ADR 0206](0206-a-browser-in-a-pane-through-cef.md), "Updates and signing": "Building CEF
  ourselves is revisited only if that lag proves too large." It was, for 159; this ADR allows
  a self-built build in a dist only, for a bounded time.
- [ADR 0210](0210-building-the-distribution-on-the-mac-mini.md), "The toolchain, root-owned and
  read-only": the dist build Mac also holds `/usr/local/oso-dist/cef/`, root-owned, checked by
  the build and passed to `just dist`.

## Consequences

- The work Mac can get 159's fixes before the CDN ships 160, through the same signed and
  notarized dist and its update path.
- For as long as it is used, oso trusts a maintainer's Mac in place of Spotify's CI for
  Chromium's binary. The record and the 30-day limit bound that, not remove it.
- The self-built build has 8195's fixes up to its commit only; later fixes on that branch
  need a new build or the CDN.
- An admin step on the dist build Mac for each self-built build, and one to remove it.
- The implementation touches protected files and needs the author's approval:
  `packaging/cef/` (new `self-builds.txt`, `self-built/`, README, `list.py` and its test),
  `packaging/macos/browser-bundle.sh` and a new `browser-bundle-test.sh`,
  `packaging/macos/dist-build.sh` and its test, the `Justfile` (`dist`, `cef-unpack`,
  `dev-bundle`, `script-tests`), and `docs/dev/dist-build.md` for the admin step; in Rust,
  `crates/oso-browser/src/update.rs` (`cef-source` in the report) and the UI's wording in
  `crates/oso/src/app/browser_update.rs`. `.github/workflows/cef-builds.yml` does not change.

## As built (2026-12-11)

- **`list.py self TARBALL [--built TIME] [--expires DATE]`** prints a build's line: the
  version from the tarball's name, checked against its headers, which give the API range; the
  size and SHA-256; `EXPIRES` 30 days after `BUILT` by default. `test_list.py` checks the line's
  format and its bounds, and checks the committed `self-builds.txt` itself on every CI run.
- **`browser-bundle.sh fetch`** reads the checkout's `packaging/cef/self-builds.txt` (every line
  in its format, its file name made from its version, one line a version, printable ASCII).
  When it names a build it would take, OSO_CEF_SELF_DIR is required: without it `just dist`
  stops rather than ship the older CDN build in silence. The directory must be an absolute
  path, not a link, and the tarball a plain file. It writes `WORK/cef-source`, which
  `just dist` copies into `Contents/Resources/cef-source` and names in its last line.
- **`verified CEF_DIR WORK self`:** only `just dev-bundle` passes `self`. `just install` with
  the browser refuses a self-built build kept in the state directory, and says to mark it bad
  to install a CDN build.
- **`dist-build.sh`** checks `/usr/local/oso-dist/cef` when it exists: a directory, not a
  link, root's and writable by root alone, holding only files named as minimal CEF tarballs,
  each root's. It passes the folder, or an empty value, as OSO_CEF_SELF_DIR, never the
  caller's. The installed copy changes, so an admin installs `dist-build.sh` again
  (`dist-setup.sh`) before the first dist that needs it.
- **Tests:** `browser-bundle-test.sh` (new, in `just script-tests`, macOS only): the choice,
  the refusals and a self-built tarball taken whole, with no network. `dist-build-test.sh`:
  `cef-self-dir` on macOS. In Rust, `install::self_built` and the report's line. The CEF list's
  Python tests join `just script-tests`: until now only the daily workflow ran them, so a
  broken `self-builds.txt` on `main` would first have stopped the CDN builds from being listed.
- **New public item:** `oso_browser::update::Report::self_built`. Its line in `*Messages*`
  comes only when the person asks (`browser-update-check`).
- **Going back to the CDN:** a dist install takes no dist whose CEF is older than its own
  (ADR 0212). So the line must stay until the CDN has a build at least as new: removed earlier,
  the next dist would carry an older CDN build, and every install would refuse it.
- **The first build:** `160.0.2+g958fac9+chromium-160.0.8195.7`, built 2026-12-11, expires
  2027-01-10. Its line is in `self-builds.txt`, its record in
  `packaging/cef/self-built/160.0.2+g958fac9+chromium-160.0.8195.7.md`. A dev bundle loaded
  it (API 15800's hash matched) and passed ADR 0206's input-context check for a new major; the
  record says what was not checked.

## Alternatives considered

- **A `self` kind on the public list:** one list, but `the_one` and `listed` refuse a list
  with any line they cannot read, so every install out there would stop updating CEF, and the
  line would be written by the workflow's token, not anchored by the author.
- **A `cef` line with another address:** breaks the rule that a build's address is made from
  its version on the CDN host, which both readers enforce, and the cron's dedup would then
  take a later CDN build of the same version as already listed.
- **The author's own signature over the tarball:** the signed `dist-N` tag already covers the
  committed SHA-256.
- **A release asset on the private dists repository:** `dist` has no GitHub credentials, so
  the tarball would still need a hand-carried step; ssh is that step, without the extra host.
- **Building CEF on the dist build Mac:** the key's user would run Chromium's whole build
  with the keychain nearby, for hours; ADR 0210 keeps that user to oso's own build.
- **Waiting for the CDN:** misses 2026-12-13.
