# 0267. A nightly self-built CEF and a one-command release

- Status: Accepted (the author, 2026-12-11, through the orchestrator), amended by
  [ADR 0272](0272-building-the-dist-on-the-authors-macbook.md) (decision 5's step 2, `OSO_DIST_ADMIN`; no `Go on?`, and the login key in ssh-agent for
  the run), and by [ADR 0271](0271-dev-installs-fetch-the-self-built-cef.md) (the tarball to the
  private repository); built
- Date: 2026-12-11

The author approved the draft with each recommended choice, and answered its two open points:
the signing key of the dist tags already asks for presence on every use, so it is written below
as the gate that holds; and the separate build user (decision 7) comes before a self-built CEF
has been in dists for 90 days in total.

## Context

[ADR 0266](0266-shipping-a-cef-we-build-ourselves.md) lets `just dist` take a CEF built on
the CEF build Mac while the CDN has no build as new, for at most 30 days a line. The first
build (branch 8195, Chromium 160.0.8195.7) was made by hand: `automate-git.py` for the fetch,
then GN, `autoninja` and `make_distrib.py` run by hand, timed by a small wrapper. The fetch
took 9 minutes, the compile 1h20m (official, ThinLTO and PGO, 18 cores), the distributions 6
minutes; the tree is 166 GB, 116 GB of it the output directory. Three things went wrong or
had to be done by hand: the Xcode Metal Toolchain was missing, the shell's `GOROOT`, `GOBIN`,
`GOPATH` and `LDFLAGS` reached Dawn's generator, and `automate-git.py` stopped at
`version_manager.py -a` (CEF_NEXT has no API version on the branch yet), which was skipped on
purpose. `autoninja` also saw the agent session's environment (`CLAUDECODE`) and changed its
flags.

Then a dist takes four steps by hand, on two Macs (docs/dev/dist-build.md): copy the tarball
and install it as root on the dist build Mac, sign and push the `dist-N` tag, `ssh -t
dist@HOST dist-N`, and `just dist-publish N`.

The author chose (2026-12-11) to automate the build at night on the CEF build Mac, up to an
open pull request, and the steps after the merge into one recipe the author runs. Four human
gates stay: merging the pull request, signing the tag, the dist build Mac's admin password and
`dist`'s keychain password.

## Decision

### 1. Trigger: the Chromium pin of the branch Chrome stable needs, against the CDN

Each night the job reads, with no build:

- **Chrome stable's Mac version** (chromiumdash, `fetch_releases`, Stable, Mac).
- **The target branch:** the oldest CEF branch whose Chromium major is at or above Chrome
  stable's (`git ls-remote` of CEF's numbered branches, and each one's
  `CHROMIUM_BUILD_COMPATIBILITY.txt`). Today that is 8195 for Chrome 159.
- **Its head** and the Chromium tag and depot_tools commit its compatibility file pins.
- **The newest CDN build** serving API 15800, from the public list on the `cef-builds`
  branch, which is what `just dist` compares against.
- **The self line** on `main`, if any, and its record's CEF commit and Chromium tag.

| Case | Action |
| --- | --- |
| The CDN has a build of the target branch at or after the self line's version | No build. Open a pull request that removes the self line and its record (decision 6). |
| No self line, and the CDN's newest build passes the ancestry check (decision 4) against Chrome stable's newest release | No build: the CDN is not behind. |
| The head's Chromium pin differs from the self line's, or there is no self line and the CDN fails the ancestry check | Build the head. |
| The target branch is newer than the self line's | Build the head of the new branch, marked a new major. |
| Only CEF's own commits moved (same pin) | No build, unless the self line expires within 7 days (decision 6). |
| A Chrome stable release whose fixes no CEF head holds | No build (it would not help); say so in the status file and the next pull request. |

Options: (a) build on any move of the branch head; (b) on a move of the Chromium pin; (c) on
every new Chrome stable release. **Recommended: (b), with the CDN and expiry rules above.**
Chromium's security fixes reach CEF through the pin; each build costs the author four gates,
so CEF-only commits ride along with the next pin move. (a) chases the head, and the further a
self build is ahead of the CDN, the longer the CDN takes to reach it: ADR 0266's "As built"
keeps the line until the CDN is at least as new. (c) cannot build what CEF has not merged.

Comparisons are by CEF version as `sort -V` orders it (`browser-bundle.sh`'s `newer_than`), and
by Chromium version against a branch's pin.

### 2. Scheduling: a launchd user agent at 02:00, with a start window and skips

- **A user agent**, `~/Library/LaunchAgents/<oso's bundle id>.cef-nightly.plist`, in the
  account that owns `~/cef-build`, with `StartCalendarInterval` 02:00 local time, no
  `RunAtLoad`, `ProcessType` Background, `LowPriorityIO`, `Nice` 10, and stdout and stderr to
  the night's log. It runs a fixed launcher (decision 3), never a script from a working
  checkout.
- **Start window:** launchd runs a missed calendar job at the next wake. The job starts only
  between 01:30 and 05:00 local time; outside it, it writes "missed window" and exits. A late
  wake in the morning so never starts a 1.5-hour compile while the author works.
- **Skips at start**, each written to the status file: on battery (`pmset -g ps`); free disk
  under the budget (decision 3); the machine in use (HID idle time under 15 minutes: wait in
  15-minute steps until 05:00, then skip); load average above half the cores (an agent's
  `cargo` or e2e run); another run holding `~/cef-build/nightly/lock` (an atomic `mkdir`, with
  the PID; a stale lock whose PID is gone is taken over and said so).
- **Sleep:** the build runs under `caffeinate -i -s -w <pid>`, which holds the Mac awake on AC
  power only. If power is lost the build stops at the next sleep, and the next night resumes it
  incrementally.
- **The Mac closed or off at 02:00:** nothing runs that night. No `pmset repeat wake`: it
  needs an admin and changes the Mac's power settings for one job, and a closed laptop without
  an external display sleeps again anyway. The trigger compares state, not events, so the next
  night that runs catches up. A run that finds the last completed check older than 3 days
  notifies (decision 3).

Options: a user agent (recommended), a LaunchDaemon with `UserName` (runs with no login and
needs an admin to install; see decision 7), cron (deprecated on macOS, no wake handling).

### 3. Build hygiene

- **A launcher, then the script from `main`:** `just cef-nightly-install` copies a short
  launcher into `~/Library/Application Support/oso-cef-nightly/` and writes the plist. The
  launcher, under `/bin/bash --noprofile --norc`, fetches a clone kept for this job alone
  (`~/cef-build/oso`, with no remote but the public repository) to `origin/main` with git
  settings off (as `dist-build.sh`'s `g()`), then runs `packaging/cef/nightly/run.sh` from it.
  An uncommitted edit in a working checkout or a worktree never runs at night.
- **A clean environment:** `env -i` with `HOME`, `USER`, `LOGNAME`, `LANG=en_US.UTF-8`,
  `TMPDIR` under `~/cef-build/tmp`, and `PATH` set to the pinned depot_tools, then
  `/usr/bin:/bin:/usr/sbin:/sbin`. Also `DEPOT_TOOLS_UPDATE=0`, `CEF_ARCHIVE_FORMAT=tar.bz2`,
  `GN_DEFINES=is_official_build=true`, and git settings off. Nothing from a shell profile, no
  Go, no `LDFLAGS`, no agent markers. The record lists the environment, as ADR 0266 asks.
- **Pinned tools:** depot_tools is checked out at the commit the compatibility file pins and
  never updated by itself. `automate-git.py` comes from the CEF checkout at the target commit.
  Chromium's clang, ninja and siso come from its DEPS. Xcode, its SDK and the Metal Toolchain
  are read and recorded; a change from the last record still builds but is named in the pull
  request. A missing Metal Toolchain stops the run with the command to install it: the job
  installs nothing.
- **Steps run by the script, not all by `automate-git.py`:** sync with `automate-git.py
  --no-build --no-distrib --no-depot-tools-update --force-update` (which discards local
  changes in the checkouts; with `--no-chromium-history` it is also required when the pin
  moves), accepting its stop at
  `version_manager.py -a` only when its log says that check stopped it (the record says so, as
  today); then `gclient_hook.py`, `autoninja -C out/Release_GN_arm64 cefclient cefsimple
  ceftests`, the ceftests smoke filter, and `make_distrib.py --minimal --no-docs --no-symbols`
  (the minimal distribution only: the standard one and the symbols are made only when the
  author asks).
- **Before each build:** the CEF and depot_tools checkouts must be at their pinned commits
  with no local change, and `gclient sync` resets Chromium and its DEPS to the pin.
- **Incremental where it can be, with a budget:** `~/cef-build/src` and its output directory
  stay between runs. With `--no-chromium-history`, `automate-git.py` deletes Chromium's tree,
  output directory included, when the pin moves, so a pin move or a new branch is a fresh fetch
  and a full build (about 1h40m on the first run's Mac, inside the night's window); a renewal
  or a CEF-only move keeps the output directory and recompiles little. `automate-git.py` asks
  gclient for the latest siso, so the record writes down siso's version. The job starts only with 60 GB free for an incremental build
  and 200 GB for a fresh one. It keeps the minimal tarballs of the self line on `main` and of
  an open pull request, in `~/cef-build/dist`, and removes older ones and logs past 30 days.
  When the output directory alone passes 150 GB, it is cleaned and the next build is fresh.
- **Failures:** a network failure in the fetch is retried once after 10 minutes. Any other
  failure is not retried that night. The next night tries the same target once more (a resumed
  build fixes a flake); after two failures on one target, the job stops building it, notifies,
  and waits until the target changes or the author removes `~/cef-build/nightly/failures`.
- **Logs:** `~/cef-build/nightly/<UTC date>/`, one log per phase and a timings file in
  today's format, and `~/cef-build/nightly/status`, one line: the time, the case of decision 1
  and the outcome.
- **Telling the author:** a built build opens a pull request, which GitHub notifies. A
  failure, two failures, a missing check for 3 nights, or a toolchain that needs a person
  (Metal Toolchain) also shows a macOS notification (`osascript` `display notification`, the
  text passed as an argument, never built into the script; no other scripting). The routine
  outcomes (no build needed, on battery, missed window) go to the status file only.

### 4. The pull request

- **Who:** the job, through the `gh` login of the account it runs in, from the job's clone. It
  pushes one branch and opens the pull request; it never merges, approves or enables
  auto-merge. Its commit is not signed: the signature that counts is the author's on the tag.
- **Branch:** `cef-self/<version>-<built date>` with `+` as `-`, such as
  `cef-self/160.0.5-g1a2b3c4-chromium-160.0.8195.20-20261212` (the date tells a renewal of one
  version from the first build); a removal is `cef-self-remove/<version>`. The job pushes no other name and never force-pushes; an existing
  branch of that name means the build was proposed already, and the job stops.
- **Contents:** the new line from `list.py self`, the previous self line and record removed in
  the same pull request, and the record, written from a template by the script: everything
  ADR 0266 decision 1 lists, filled from the run (commits, pins, `args.gn` with its one secret-
  shaped value left out, toolchain, outputs, hashes), the role-only "who" ("the nightly job on
  the CEF build Mac"), and no path, user or machine name (the job checks the files for them
  before it commits).
- **The body,** so that review has something to read:
  - the Chromium pin's move (old tag to new) with its gitiles log link, the CEF commits since
    the last record, and the DEPS repositories whose revisions moved (V8, Skia, ANGLE, Dawn,
    WebRTC, DevTools), each old to new;
  - **the ancestry check, automated** from the record's method: Chrome stable's newest Mac
    release; every cherry-pick from its branch point to that tag in chromium/src, and in each
    DEPS repository that moved; for each, whether its original is at or below the built
    branch's point (by commit position, or by gitiles ancestry when it has none). When stable
    and the build share a branch, the check is a version comparison. The body gives the counts
    and lists every commit not explained, with its subject, for the author to judge; it states
    the method's limits as the record does;
  - the checks run: the headers' version and API range, API 15800's hash from
    `cef_api_versions.json` against oso's `CEF_API_HASH_15800`, the tarball's file list against
    the previous build's (the same paths, or the differences listed), the framework's arch,
    `minos` and SDK, and the ceftests smoke result;
  - a checklist of what stays manual.
- **Upstream text is data:** commit subjects go into the body inside code spans, with `@`
  and links made inert, and the sizes of what it reads from gitiles and chromiumdash are
  bounded, as `list.py` does.
- **Manual, before merging:** for a new major, ADR 0206's checks in a dev bundle (the input
  method's context on a page, with a window, and `--load-extension`), as the record of 160
  did. For a new pin on the same major, the dev bundle's load (the loader's own
  `cef_api_hash(15800)`) is recommended, not required: the header and JSON hash checks already
  ran, and a wrong framework turns the browser off, not oso. Nothing that opens a window runs
  at night.
- **Who merges:** the author, by hand. The orchestrator does not merge a `cef-self` pull
  request when its checks pass, as it does others: it touches `packaging/`, a protected file,
  and its merge is a gate.

### 5. The release: `just dist-release N`

Run by the author on the CEF build Mac, from any clean checkout, after the merge.
`OSO_DIST_HOST`, `OSO_DIST_REPOSITORY` (as today) and `OSO_DIST_ADMIN` (`ADMIN@HOST`) come
from the author's shell. In order, each step stopping the recipe on any mismatch:

1. **Preflight.** `git fetch origin`; the commit is `origin/main`'s (or, when `dist-N` is
   on GitHub already, its commit). N is the one typed, and must be above `dists.txt`'s
   last. From `git show
   COMMIT:packaging/cef/self-builds.txt`: the line `just dist` would take, not expired. The
   local tarball's size and SHA-256 match it. No working tree is read.
2. **CEF to the dist build Mac,** when a self line is taken. `ssh ADMIN@HOST` checks whether
   `/usr/local/oso-dist/cef` already holds the file with that SHA-256; if so, skip. Otherwise
   `scp` into a new private directory of the admin's (`mktemp -d`), then one `ssh -t` running a
   fixed command with the SHA-256 as an argument (64 hex digits, checked): check the staged
   copy, `sudo install` it (the author types the admin password there), check the installed
   copy and remove it if it differs, remove tarballs the commit's `self-builds.txt` no longer
   names, and remove the staging directory.
3. **Tag.** If `dist-N` exists, it must point at the commit and verify (`git tag -v`);
   otherwise `git tag -s -m dist-N dist-N COMMIT` with the author's signing key, then verify
   it and push it, and check with `git ls-remote` that GitHub has it at the same object.
4. **Build.** `ssh -t dist@HOST dist-N`; the author types the keychain password. Its output
   is shown and also kept in a log; its last lines must name the commit and, for a self line,
   `self` with the line's SHA-256 (`just dist`'s last line gains the SHA-256). The zip's
   SHA-256 it prints is kept.
5. **Publish.** `just dist-publish N`; its SHA-256 must equal step 4's.

**SHA-256 at every hop:** the tarball on the CEF build Mac, the staged copy, the installed
copy, the copy `just dist` checks (as today); the zip as `dist` printed it, as `get` brought it,
and as the release reads back (as today).

**Stopping mid-way:** nothing is rolled back. Each step checks what is already done (the
installed tarball, the tag), so running the recipe again with the same N resumes; `just
dist-release N publish` starts at step 5 when step 4 finished (the dist build Mac's forced
command offers no status, and builds dist-N only once). Ctrl-C in step 4 is handled by
`dist-build.sh` as today (lock released, keychain locked). Step 5's own recovery is
dist-build.md's.

**No secret is stored or passed:** no `sudo -S`, no `security unlock-keychain -p`, no
`SSH_ASKPASS` or `expect`, no password or key in an argument, a variable or a file. Each is
typed at the prompt of the tool that asks for it, on a terminal. The log keeps output only.

### 6. What changes in ADR 0266

- **Expiry and renewal:** each line still expires at most 30 days after `BUILT`. A newer build
  renews it by replacing the line. When the pin has not moved and the line expires within 7
  days, the job renews it by running the build again: with no source change the compile does
  nothing, and the distribution and its new tarball take minutes. The new record says it is a
  repackaging of the same sources. Nothing in the line's format changes.
- **"A maintainer":** the record's "who" becomes "the nightly job on the CEF build Mac, in its
  owner's account", or "a maintainer, by hand" when run by hand. No agent session builds.
- **Standing policy:** recommended. A self-built CEF may be used whenever the CDN fails the
  ancestry check against Chrome stable's newest release, each line bounded by 30 days and a
  reviewed pull request. The job proposes the line's removal as soon as the CDN has a build as
  new, and with no line it builds nothing while the CDN passes. Options: keep it a one-off
  stopgap (each episode a new decision, by hand), or a standing policy as above.

### 7. Risks, and why the gates hold

- **A compromised account on the CEF build Mac** can change the sources, the outputs, the job,
  the record and the pull request consistently, and review of the pull request cannot see a
  changed binary. This is ADR 0266's accepted risk; the job adds unattended hours and a `gh`
  login used unattended, which that account already had. The gates bound it, not remove it:
  - the merge: the `gh` login on that Mac could merge too, so this gate catches a wrong build,
    not an attacker in that account;
  - **the tag, the gate that holds:** the author's signing key asks for presence on every use,
    so that account cannot sign a tag alone, and `dist-build.sh` builds only a tag
    `allowed_signers` accepts. `just dist-release` asks the author, after signing, whether the
    key asked; a "no" deletes the tag before it is pushed, as a key that signs alone would make
    this gate no gate (replaced on 2026-12-11 by a check of the key before signing: see "As
    built: decision 5");
  - the admin and keychain passwords are typed into terminals of that account, so a keylogger
    there could see them. They protect the dist build Mac against everyone else, not against a
    compromised CEF build Mac.
- **A tampered depot_tools or CEF checkout:** both are checked at their pinned commits with no
  local change before each build, depot_tools never updates by itself, and `gclient sync`
  resets the rest. The record names every commit, and the pull request links them upstream,
  so a commit not on the branch is visible. The job runs only code from `main`, through its own
  clone.
- **Agent sessions on the same Mac** can write `~/cef-build` at any time. The stronger option
  is a separate macOS user for the build, run by a LaunchDaemon with `UserName`, holding no
  `gh` login, key or agent session, whose output the owner's account turns into the pull
  request. It needs an admin step and moves 170 GB. **Decided:** it comes before a self-built
  CEF has been in dists for 90 days in total.
- **The orchestrator merging by rule:** decision 4 excludes these pull requests.

## Changes to accepted ADRs

- [ADR 0266](0266-shipping-a-cef-we-build-ourselves.md), "A self-built CEF is a stopgap ... until
  a date written beside it": holds per line; the mechanism becomes standing while the CDN lags
  (decision 6). Decision 1, "who and where": the nightly job's wording. Decision 6, "a new
  self-built build of the branch's newest commit": a repackaging of the same commit renews a
  line too. Decision 3, "The maintainer copies the minimal tarball": `just dist-release` does,
  with the author's admin password.
- [ADR 0210](0210-building-the-distribution-on-the-mac-mini.md) and
  docs/dev/dist-build.md, "No step is run by CI or by an agent": still true. The recipe runs on
  the author's command, and the nightly job only opens a pull request.

## Consequences

- A pin move on the CEF branch becomes a reviewed pull request by morning, and a dist one
  command after its merge, with the same four gates.
- The CEF build Mac spends up to 1.5 hours of a night and some 170 GB of disk while a self line
  is in use.
- A missed night is caught up the next; a closed Mac delays a build, never skips a fix for
  good.
- The implementation touches protected files and needs the author's approval:
  - new `packaging/cef/nightly/`: `launch.sh`, `run.sh` (skips, environment, phases, lock,
    status, notification), `trigger.py` (decision 1), `ancestry.py` (decision 4),
    `record.md.in`, the plist template, and their tests (`test_nightly.py`, `nightly-test.sh`);
  - `packaging/cef/list.py` and `test_list.py` (the newest CDN build serving 15800, version
    comparison shared with the trigger), `packaging/cef/README.md`;
  - new `packaging/macos/dist-release.sh` and `dist-release-test.sh`;
  - the `Justfile`: `dist-release`, `cef-nightly-install`, `cef-nightly-uninstall`,
    `cef-nightly-run` (by hand, same script), `script-tests`, and the SHA-256 on `dist`'s
    last line;
  - `docs/dev/dist-build.md` (the recipe, with the manual steps kept as the fallback), this
    ADR's and 0266's status lines, `docs/dev/open-questions.md`.
  - No Rust, no new dependency, no change to `dist-build.sh` or the daily workflow.

## Alternatives considered

- **Building in CI (GitHub-hosted macOS):** a 1h20m official build with 166 GB of sources
  does not fit a hosted runner's disk or time, and the output would be anchored by a workflow
  token, which ADR 0266 rejected.
- **Building on the dist build Mac:** rejected by ADR 0266 (the key's user would run
  Chromium's build).
- **Merging automatically when checks pass:** removes the gate that a person reads the
  ancestry check and the pin's move.
- **Signing the tag in the recipe with a stored key, or `sudo -S`:** removes two gates.
- **One recipe that also waits for the merge:** the merge happens on GitHub, hours later; two
  separate starts keep each one short and resumable.

## As built: decision 5 (2026-12-11)

- **`packaging/macos/dist-release.sh release [N [publish]]`**, run as `just dist-release
  [N [publish]]` from oso's checkout. It reads no file of the working tree (the list comes from
  `git show`), but runs `just dist-publish` from it. The output of steps 4 and 5 is kept in
  `target/dist-release/`.
- **Which tarballs:** every line of the commit's `self-builds.txt` that has not expired, with
  no comparison against the CDN, so that this step reads no network. When the CDN is as new,
  `just dist` takes the CDN's build and the installed tarball goes unused; the build's output
  says which it took, and a self-built one must be one of those lines, SHA-256 included.
  Removing old tarballs keeps every file the list names, expired or not.
- **Where the tarball is:** `OSO_CEF_TARBALLS`, by default `~/cef-build/dist`, where the
  nightly job keeps them. A tarball built by hand is found by setting it to its folder. Its
  size and SHA-256 are checked against the line before it is copied.
- **The install:** one `ssh -t` to `OSO_DIST_ADMIN` running `/bin/bash -c` with a fixed
  script. Its arguments are the folder, the staging folder (checked as
  `/tmp/oso-cef.XXXXXX`), the file name and SHA-256 of a checked line, and the names to keep.
  The installed copy is read back over ssh afterwards.
- **The tag:** git's `gpg.format` must be `ssh`, as the dist build Mac checks only ssh
  signatures. The tag must be annotated, name itself, point at the commit and carry an ssh
  signature, and `git verify-tag` must pass when `gpg.ssh.allowedSignersFile` is set. Before
  signing, the key is checked, as below; the author is no longer asked.
- **What the build printed:** `just dist`'s `made` line now ends its CEF with `(self-built,
  ADR 0266, SHA-256 <sha256>)`. The recipe reads that line and `dist-build.sh`'s `dist-N:
  commit` and `SHA-256` lines, with the terminal's carriage returns removed.
- **Tests:** `dist-release-test.sh`, in `just script-tests`: the readers on sample text, and
  whole releases against stand-ins for ssh, scp, sudo, gh and just, a temporary repository as
  origin and a throwaway ssh key. It covers a key that could sign alone, a tarball or a build that
  is not its line's, a build of another commit, a published zip that is not the one built, a
  wrong N, the first dist, and running again.
- The nightly job (decisions 1 to 4, and 6) followed in a pull request of its own.
- **N above the last, not one above (fixed 2026-12-11):** the first real run, `just
  dist-release 2`, stopped. dist-1 had been built but never published, so `dists.txt` did not
  exist yet. Preflight now takes any N above `dists.txt`'s last, as `dist-publish.sh` and
  `dist-build.sh` do: a build that fails, or is never published, uses up its N. It also checks
  gh's exit status before decoding, since on a 404 gh prints the error's JSON, which
  `base64 -D` cannot read.
- **N picked when none is typed (2026-12-11, the author's request):** `just dist-release`
  reads `git ls-remote --tags origin 'dist-*'` and `dists.txt`. When the highest
  `dist-<number>` tag is above `dists.txt`'s last, that run did not finish, and N is that tag
  (resuming). Otherwise N is one above both (new). Other tags are ignored. It prints which
  case, then `dist-N at commit X (new | resuming)`, and asks `Go on? [y/N]` before step 2, only
  when it picked N. It cannot see whether the dist build Mac built a resumed N already. If it
  did, that build refuses the N, and `just dist-release N publish` finishes the run. A typed N
  works as before.
- **The signing key is checked, not asked about (2026-12-11, the author's request):** the
  author's answer to "did your key ask?" is replaced by a check before `git tag -s`. The key
  `user.signingkey` names (a private key file, its `.pub`, or `key::` and a public key) must
  be either a security key's (`sk-*`, a hardware key or the Secure Enclave), which asks for a
  touch itself, or a file key whose private half is encrypted (`ssh-keygen -y -P ""` fails on
  it) and that `ssh-add -L` does not list, so it needs its passphrase. Anything else stops
  before signing, with the reason: a key loaded in ssh-agent, an unencrypted key, a public key
  with no private file and no security key, or a key that cannot be read. It cannot see that
  an `sk-*` key was made with `no-touch-required`, so a key for dist tags must not be. The
  "Go on? [y/N]" answer is read without carriage returns or surrounding spaces, as a terminal
  ssh-keygen has just used may send "y\r".
- **A settings file (2026-12-11, the author's request):** `dist-release.sh` and
  `dist-publish.sh` take each of `OSO_DIST_HOST`, `OSO_DIST_REPOSITORY`, `OSO_DIST_ADMIN`,
  `OSO_CEF_TARBALLS` and `SSH_SK_PROVIDER` that the environment leaves unset or empty from
  `~/.config/oso/dist.env` (`$XDG_CONFIG_HOME/oso/` when that is set and absolute, as oso's own
  config), and print where each came from. `dist-env.sh` parses the file and never sources it:
  `KEY=VALUE` lines with no quotes, comments and blank lines, each key once, a leading `~/`
  expanded. The file must be a regular file of the user's, mode 600 or 644. Anything else
  stops the command, naming the line.
- **One command, with no step by hand before or between runs (2026-12-14, the author's
  request):** two releases stopped and had the author run commands by hand. The dist key was
  in ssh-agent because the checkout's `user.signingkey` named it and every commit is signed,
  so agent sessions' commits needed it there; while it was, the gate above did not hold. And
  `git verify-tag` failed once the person's `gpg.ssh.allowedSignersFile` named a file with no
  line for it. Now:
  - **A key for dist tags alone:** `OSO_DIST_SIGNING_KEY` in `dist.env` (named as
    `user.signingkey` names a key) signs the tag, through `git -c user.signingkey`, and
    `-c gpg.format=ssh` replaces the refusal of another `gpg.format`. Unset, git's
    `user.signingkey` is used, as before. Commits take a key of their own, which may sit in
    the agent; the dist key may not.
  - **The key taken out of the agent:** an encrypted key file that `ssh-add -L` lists is
    removed (`ssh-add -d` with a file of its public half), checked to be gone, and the release
    goes on, saying so; the passphrase is then asked as for any encrypted key. When commits are
    signed with the same key, it says so and names the setting. A key with no private file
    (the agent may hold its only copy), an unencrypted key and a security key are not removed:
    the first two still stop the release, the last needs nothing. `signing-key KEY` stays a
    check that changes nothing.
  - **The tag checked against the signing key alone:** always, not only when
    `gpg.ssh.allowedSignersFile` is set. A temporary allowed-signers file holds one line, the
    tag's tagger email and the signing key, passed with `git -c
    gpg.ssh.allowedSignersFile`; no file of the person's is read or changed. A tag fetched from
    GitHub is checked so before sudo asks.
  - **A tag here never pushed:** one GitHub does not have, left by a run that stopped before
    the push, is taken when it is the tag to push and otherwise deleted and signed again,
    saying so. **GitHub's wins** over a different one here (`+` on the fetch).
  - **A dist built already:** when the build refuses dist-N because its output folder is there
    (a run that stopped after the build), the release goes on to the publish, as `N publish`
    does, comparing with the build's output kept from the earlier run, which is now replaced
    only by a build that succeeded. `N publish` remains.
  - **The installed `dist-build` checked first:** the dist side runs its copy of
    `dist-build.sh`, installed by `dist-setup.sh`, never the tag's. Preflight compares it with
    `origin/main`'s (not the tag's, so that a resumed tag of an older commit builds with
    today's) and stops before anything asks when they differ, naming setup steps 1 and 2,
    rather than a build failing after the prompts. It installs nothing: that stays root's,
    from a checked clone.
  - Not folded: a build lock left on the dist side by a reboot mid-build, which only the dist
    user or root can remove.

## As built: decisions 1 to 4 (2026-12-11)

- **Files:** `packaging/cef/nightly/`: `launch.sh` (the launcher), `install.sh` (the agent
  and the job's clone), `nightly.py` (one run), `trigger.py` (decision 1), `ancestry.py`
  (decision 4's check) and `record.md.in`. `list.py` gained `version_key` and
  `newest_serving`. `just cef-nightly-install`, `cef-nightly-uninstall` and `cef-nightly-run`
  (a run by hand: no start window, no idle wait).
- **The agent:** `ProcessType` Standard and `Nice` 10, with no `LowPriorityIO`. Background
  would hold the compile to the efficiency cores and slow its I/O, and the machine is idle
  when the job runs. Its output goes to `~/cef-build/nightly/launchd.log`.
- **Where things are:** the job's clone is `~/cef-build/oso`, and its commits carry the
  checkout's git name and e-mail, set at install. The launcher is copied to
  `~/Library/Application Support/oso-cef-nightly/`. `~/cef-build/nightly/config` names gh's
  path, since the clean `PATH` has no Homebrew. Tarballs are kept in `~/cef-build/dist`, and
  each run's logs in `~/cef-build/nightly/runs/<UTC time>/`.
- **Python:** the system's `/usr/bin/python3` (3.9), with `-I`. Its xcrun shim adds the SDK's
  variables (`SDKROOT`, `CPATH` and others) to the job's own environment. Every build command
  gets an environment the job writes whole, listed by name in the record.
- **The trigger** reads CEF's four newest numbered branches. It takes the public list's
  address from `browser-bundle.sh` and opens one pull request at a time: while a
  `cef-self` one is open, it waits.
- **The build:** `automate-git.py` comes from the target commit (`git show`) and is copied
  into the run's folder. `--force-update` is always passed, and its stop at
  `version_manager.py -a` is accepted only when that is the last command its log shows
  running. `src/cef` is cleaned (`git clean -ffdx`) before and checked at the commit with no
  change after, and so is Chromium's `src/cef`. depot_tools is checked out at the pin with no
  change to its tracked files (its bootstrap keeps untracked ones). `DEPOT_TOOLS_METRICS=0`
  is set too. A failed fetch is tried once more after 10 minutes, whatever stopped it: its log
  cannot tell a network failure apart reliably. A missing Metal Toolchain is checked before
  anything runs.
- **The checks:** the headers and the line (`list.py self`), API 15800's hash against
  `capi/api_versions.rs`, the paths against the previous tarball kept, the framework's
  architecture (`lipo`), `minos` and SDK (`vtool`), and the ceftests smoke filter. A
  toolchain that differs from the previous record's is named in the pull request.
- **The ancestry check:** gitiles' `+log/BUILT..STABLE`, in chromium/src and in each
  repository Chrome's release names. A commit is explained as housekeeping (a version bump),
  by a main position at or below the build's branch point, by the same original cherry-picked
  to the build's branch, or by gitiles' ancestry. The build's DEPS revisions come from
  gitiles, stable's from chromiumdash's release. It reads at most 5000 commits and makes at
  most 300 ancestry queries. When it cannot run, the pull request says **Not run** and its
  checklist asks for it by hand.
- **The pull request:** the branch is `cef-self/<version>-<UTC date of BUILT>`. The job
  rewrites `self-builds.txt` as its header (up to the format line), then a comment and the new
  line, and removes the old records. The record and the body must not name the home folder,
  the build folder, the user, the host or the computer, as whole words; if they do, the
  job proposes nothing and notifies. Its commits run no hooks: CI runs on the pull request. A
  removal (`cef-self-remove/<version>`) keeps the other lines, without their comments.
- **Tests:** `test_nightly_trigger.py` (each case of the decision), `test_nightly_ancestry.py`
  (gitiles and chromiumdash played by a table) and `test_nightly_job.py` (whole runs against
  a fake host that plays every command, read and the clock), all in the CEF list's
  `unittest` run; `nightly/nightly-test.sh` (the launcher against a temporary origin, and the
  plist through `plutil`) in `just script-tests`. Nothing is loaded into launchd.
- **On one Mac (ADR 0272):** the CEF build Mac also builds the dists, as the `dist` user. The
  job's pull requests say that `just dist-release`, with no N, installs the tarball into
  `/usr/local/oso-dist/cef` there, or removes it after a removal; nothing goes over ssh.
