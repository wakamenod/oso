# 0271. Dev installs fetch the self-built CEF

- Status: Accepted (the author, 2026-12-12, through the orchestrator)
- Date: 2026-12-12

The author accepted the draft with each recommended choice, decisions 1 to 8, and approved
the gates listed under "Consequences": the keychain reader in dev installs and the new
`dist-install.sh token` writer, which the person runs; the two GitHub hosts, through `curl`
only; the files written; the protected files listed; and the amendments to ADRs 0266, 0267,
0206, 0212, 0211 and 0270. Also decided with it:

- Sessions never touch the keychain. Tests use fakes.
- The two checks on a real Mac (an `install-devid` build reading the item without a prompt,
  and "Always Allow" across local-certificate rebuilds) are the author's, at the end, from
  steps the last pull request writes.
- The token never appears on a command line, in the environment, in a file or in a log.

## Context

A dist carries the CEF that oso's maintainers build
([ADR 0266](0266-shipping-a-cef-we-build-ourselves.md),
[ADR 0267](0267-a-nightly-self-built-cef-and-a-one-command-release.md)) while Spotify's CDN
has none as new. Today that build is `160.0.2+g958fac9+chromium-160.0.8195.7`, listed in
`packaging/cef/self-builds.txt`. The nightly job builds it on the CEF build Mac and opens a
pull request with its line. That Mac also builds the dists, as the `dist` user
([ADR 0272](0272-building-the-dist-on-the-authors-macbook.md)). `just dist-release` then
installs the tarball for that build, signs the tag, builds and publishes.

Every other install (`just install`, `just install-devid`, `oso dev`, `just dev-bundle`) gets
CEF from B7's updater ([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), "Updates and
signing", B7a and B7b). That updater reads only the public builds list on the `cef-builds`
branch. The list holds only CDN builds, and the CDN has no 160. ADR 0266 decided so on
purpose: "Nothing else reads the separate list". Its "As built" also made `just install`
refuse a self-built tarball kept in the state directory. Only `just dev-bundle` takes one,
when it is already on the Mac. So a source build on any other Mac runs Chromium 158 and lacks
159's and 160's security fixes, which the dists have.

The author decided (2026-12-11 and 2026-12-12):

- dev installs on any of the author's Macs fetch the self-built CEF too;
- its tarball is a release asset of the private dists repository, `OWNER/DISTS`
  ([ADR 0211](0211-publishing-a-dist.md)), never published publicly;
- it is read with the dists' read-only token, from the keychain item that
  [ADR 0212](0212-a-dist-updates-itself.md) and
  [ADR 0270](0270-a-dist-s-first-install-in-one-command.md) define, the way
  `update/whole.rs` reads it;
- a Mac with no such item keeps Spotify's builds.

What differs from a dist: a dist install never checks CEF's tarball. The author's Team ID and
Apple's notarization cover the whole app. A dev install re-signs the framework with the
person's own identity (B7b). So the SHA-256 that a dev install's updater accepts decides what
it signs and runs as oso. That anchor is the core of this ADR.

## Decision

### 1. Trust anchor: `self-builds.txt` compiled into oso; the private index only says where

- `oso-browser` compiles in `packaging/cef/self-builds.txt` with `include_str!`, as
  `update/sign.rs` already does for the entitlement plists. A dev install accepts a self-built
  tarball only if a line of the file compiled into the running oso gives its version, size and
  SHA-256. It reads the lines as `browser-bundle.sh` and `list.py` do: the format, the file
  name made from the version, one line per version, printable ASCII. A file that does not
  parse fails `cargo test`. The CEF list's own tests already check the committed file on every
  CI run.
- The private repository gains a small index, `cef-self.txt` (decision 2), which gives the
  release asset's id. Its version, size and SHA-256 must equal the compiled line's; if any
  differs, the build is refused. The index is never the anchor.
- So before a dev install signs a self-built framework, two things must hold:
  - the line is in the commit the person built oso from. On `main` that means a `cef-self`
    pull request the author merged by hand (ADR 0267, decision 4);
  - the author published that tarball to the private repository, with their own `gh` login.
- `just install` uses the same anchor. `browser-bundle.sh verified` accepts a kept self-built
  tarball against the checkout's `self-builds.txt`, which is the very file compiled into the
  binary it installs. It no longer refuses self-built builds (decision 6).
- **Recommended over:**
  - the private index alone: a stolen `gh` login of the author's, or GitHub, could then have
    every dev install sign any framework with the person's identity. For a dist the same route
    can only withhold builds (ADR 0212, "Consequences");
  - `self-builds.txt` fetched from `main` on `raw.githubusercontent.com`: a renewal would
    reach installs with no rebuild, but the anchor would be GitHub and push access to `main`,
    which is the kind of anchor ADR 0266 rejected.
- **The cost:** a new or renewed line reaches a dev install only once the person rebuilds oso
  from a commit that has it. A fresh `just install` from `main` always carries the current
  line.

### 2. Publishing the tarball: a `dist-publish.sh` step that `dist-release` runs

- **New `dist-publish.sh cef COMMIT`,** also runnable alone as `just cef-self-publish
  [COMMIT]`, default `origin/main`. It runs as the author's own user, on the Mac that holds
  `OSO_CEF_TARBALLS` (`~/cef-build/dist`), with the author's `gh` login and
  `OSO_DIST_REPOSITORY` from the environment or `dist.env`, as `dist-publish` does today. For
  each line of `git show COMMIT:packaging/cef/self-builds.txt` that has not expired:
  1. If `cef-self.txt` already has the version with that size and SHA-256, it skips the line.
  2. It checks the local tarball's size and SHA-256 against the line, as `dist-release`'s
     step 2 does now.
  3. It creates a draft release `cef-<version, + as ->` with one asset, the tarball under its
     own name. It reads the release back: one asset, that name and size, and GitHub's
     `sha256:` digest equal to the line's, as `dist-publish` checks a zip.
  4. It adds the line to `cef-self.txt` through the contents API, naming the blob it read (as
     `dists.txt` is written), and only then makes the release public. A failure leaves a draft
     that no index names, and says so.
- **`just dist-release`** runs this between step 2 (the tarball into `/usr/local/oso-dist/cef`)
  and step 3 (the tag), whenever the commit lists a self-built build. A failure stops the
  release before the tag, so a dist never carries a CEF that dev installs cannot fetch. Run
  again, the step skips what is done, as the other steps do.
- **`cef-self.txt`:** printable ASCII, at most 64 KiB. The first line is `oso-cef-self 1`; each
  later line is:

  ```text
  self VERSION SIZE SHA256 ASSET DATE
  ```

  `SIZE` is at most 400 MiB (B7a's limit), `ASSET` is the numeric asset id, and `DATE` is
  `YYYY-MM-DD` UTC. A renewal of the same version (ADR 0267, decision 6) has a new SHA-256 and
  adds a new line. A reader takes the line whose SHA-256 the compiled line gives. One bad line
  makes the whole index unread, as with `dists.txt`.
- **`dists.txt` does not change.** Every dist install reads it strictly, so a line of another
  kind would stop all of them from updating.
- Old releases and lines stay. A line `main` no longer lists is never taken, because the
  compiled anchor decides. The author may delete them by hand.
- **Recommended over:** a second asset on the `dist-N` release (ADR 0211 gives a dist release
  one asset, and `dist-publish` checks that), and a manual step only (dev installs would lag
  whenever it was forgotten). The nightly job does not upload: it runs unattended, and the
  merge is the gate that should come first.

### 3. Choosing between the CDN and the self-built build: the dist's rule

In a dev install's check, after the public list is read as today:

- A self-built build is a candidate only if all of these hold:
  - the compiled `self-builds.txt` has a line for it;
  - it serves API 15800;
  - its `EXPIRES` date (UTC) has not passed;
  - it is not in `cef/bad`;
  - it is newer than every CDN build of the list that serves 15800 and is not bad.
- Builds are ordered by `list::Version`: CEF's three numbers, then Chromium's four, as
  `browser-bundle.sh` orders them with `sort -V`. A CDN build of the same version wins, as in
  ADR 0266, decision 4.
- If the public list cannot be read, the check fails as today, and the self-built build is not
  taken either.
- **Expiry stops new fetches, not a build already installed.** The updater never offers an
  older build, so an install holding 160 keeps it after `EXPIRES`. Going back to 158 would
  remove fixes. The report says that the line expired and that a rebuild from `main` brings
  its renewal: in `*Messages*`, and also in the echo area from the 7th day, as "behind"
  warnings are.
- **"Behind"** also counts a self-built candidate. An install on 158 that could not fetch 160
  is told that a newer build exists and why it was not fetched.
- When `main` drops the line because the CDN caught up, the CDN build is equal or newer, and
  the updater offers it as an ordinary update.
- In a dist none of this runs: its CEF check reads only the public list, and `check_app` is
  unchanged.

### 4. The download path: `whole.rs`'s, step for step

- **The token:** the same keychain item, read by the same function (decision 7). The token
  read and the GitHub request helpers (`whole/answer.rs`: `request`, `is_repository`,
  `is_token`, the header reader, `is_assets_address`) move into a module that both checks use.
  So `keychain::generic_password` keeps a single caller, and the guard test
  `crates/oso/tests/architecture/keychain.rs` names the new file.
- **The index:** `GET https://api.github.com/repos/OWNER/DISTS/contents/cef-self.txt` with
  `Accept: application/vnd.github.raw`, at most 64 KiB in 60 s, no redirect followed.
- **The asset:** `GET .../releases/assets/ASSET` with `Accept: application/octet-stream`, no
  redirect followed. The answer must be a 302 to `https://release-assets.githubusercontent.com/`
  under the existing rules: no user part, no port but 443, printable ASCII, at most 4 KiB. A
  second curl fetches that address without the token and without any header of the first, at
  most the compiled line's size, in 15 minutes (B7a's time for a build).
- **The token goes only to `api.github.com`,** in curl's configuration on its standard input
  (`--config -`). It never appears in arguments, the environment, a file or a log. Both curls
  are `/usr/bin/curl -q`, run through `oso-platform::process` and B7a's bounded runs.
- **Checks:** the index line against the compiled one, then the download's size and SHA-256
  against the compiled line. Then B7a's `tar` and walk, unchanged.
- **What is kept:** `cef/<version>/`, as B7a keeps it. `entry` holds the self line, and a new
  file, `origin`, says `self` (no file means `cdn`); it is shown, never trusted. A kept
  self-built tarball whose SHA-256 no compiled line gives counts as not kept, so a CDN build or
  a renewal of the same version can replace it.

### 5. Signing and verifying: B7b's, with the compiled line in place of the list

- **The question** shows the compiled line's SHA-256. A self-built build needs no list fetched
  for it, as its anchor is not on the network. `confirm` for a CDN build is unchanged.
- **Staging** checks a copy of the kept tarball against the compiled line: size, SHA-256,
  version and API range. An expired line still stages a build already fetched. The rest is
  B7b's steps, unchanged (with #1031's view helper):
  - the framework taken from the copy only;
  - the clone;
  - signing with the identity that signed this oso, using the entitlement table;
  - `codesign --verify --strict --deep`;
  - the note, the swap, the trial and the rollback.
- Staging also writes `Contents/Resources/cef-source` (`self <sha256>`) into the copy, so that
  `browser-update-check` and `oso-version` name the self-built build, as they do in a dist.
- `browser-rollback` and `cef/bad` work by version, as now.

### 6. The first `just install` on a fresh Mac

1. `OSO_BROWSER=1 just install` (or `just install-devid`) finds no kept CEF. It installs the
   helpers without a framework, as B1b does now, so the browser is off.
2. The person adds the keychain item once, after the install. `dist-install.sh` cannot do it
   here, as it refuses a Mac with a dev install. So a new `dist-install.sh token OWNER/DISTS
   [APP]` reuses its step 5:
   - the token read hidden, with `read -rs` from the terminal;
   - the item written through `security -i` on standard input, with `-T` for the app (default
     `~/Applications/oso.app`);
   - the item read back, attributes only.

   The token is on no command line, in no environment variable and in no file. This is the
   same item, service and account a dist uses.
3. The updater checks 5 minutes after start, or at once on `browser-update-check`. It reads
   the public list and sees that the self-built 160 is newer than the CDN's 158. It reads the
   token (decision 7 says when that prompts), fetches about 144 MB from the private
   repository, verifies it, and asks "Install CEF 160.0.2+… and restart?".
4. On `yes`: staging, signing, and the swap at `oso-restart`. The browser runs Chromium 160.

- **Without the item, or with the token refused:** the same steps install the CDN's 158. A
  later check that can read the token offers 160 as a newer build.
- **Rebuilding:** the next `just install` takes the newest kept build, now the self-built one.
  It checks the build against the checkout's line (decision 1) and bundles it with no network.
  An expired line in the checkout still installs, with a warning, for the reason in decision 3.
- **No download in the shell at install time:** that would put the token in the shell. The
  updater already does the fetch, one restart later. `just cef-unpack TARBALL SHA256` still
  takes a hand-carried tarball, checked against the line.

### 7. The keychain: exactly what is read, and when it may prompt

- **What is read:** one `SecItemCopyMatching` for the generic password whose service is
  `io.github.wakamenod.oso.dists`: its account (`OWNER/DISTS`) and its password (the token).
  This is `keychain::generic_password`, unchanged. The token is held only for one check, as a
  `Secret`, and goes only to curl's standard input. Nothing is written to the keychain by oso.
- **When:** only in a check where the self-built step has something to fetch. That means the
  compiled list names an unexpired build newer than every CDN build and than the one held.
  A check with nothing to fetch reads no token. Today that is about once a day until 160 is
  installed, and then never, until a newer line arrives with a rebuild.
- **Who reads it without asking (by how the install is signed):**
  - **`just install-devid`** (the author's Developer ID). The daily check reads it. Its
    designated requirement is the one the item's `-T` names, so the item's access list does
    not ask. macOS may still ask once for the keychain's password, because of the item's
    partition list. This is ADR 0212's open point, and its documented one-time fix, `security
    set-generic-password-partition-list -S apple-tool:,teamid:TEAMID`, applies unchanged.
  - **`just install` with the local certificate, ad hoc, and `oso dev` from `target/`:** the
    daily check never reads the token, since macOS would show a dialog at a random time,
    perhaps after every ad-hoc rebuild. It says once in `*Messages*` that a newer self-built
    build is listed and that `browser-update-check` fetches it. `browser-update-check`
    (`Person`) reads the token, so any dialog comes while the person is at the keyboard. They
    may answer "Always Allow". For a local-certificate install that should hold across
    rebuilds, as its designated requirement stays the same. For an ad-hoc build it holds for
    that build only.
  - The rule is `signature::own_team()`: a team means Developer ID, no team means ask only on
    request. No new keychain API and no change to `generic_password`.
- **No item:** the self-built step is skipped; `*Messages*` says so only when asked.
- **401 or 403:** "GitHub refused the token", and the CDN path goes on in the same check.
  **404 on `cef-self.txt`:** no index, or the token cannot read it. **The compiled line names
  a build the index lacks:** "not published yet". Each is said when asked, or once a day in
  `*Messages*` while it holds back a newer build.
- **Token expiry:** `github-authentication-token-expiration` is read as `whole.rs` reads it.
  A dev install warns from 14 days before, once a day, in `*Messages*`.
- A token failure never makes the updater replace a build it holds. It only means no newer
  self-built build is fetched.

### 8. Supply chain and trust model (for REVIEW.md)

- **New trust:** every dev install with the token now runs a Chromium built on the CEF build
  Mac, and signs it with the person's own identity. Before, only dists did. This is ADR 0266's
  accepted risk, extended to more installs and bounded the same way: 30-day lines and pull
  requests the author merges by hand.
- **Two keys must turn:** the line in the commit built from, a protected file reviewed on
  `main`; and the asset the author published. A line on an unmerged branch, an agent's
  included, fetches nothing the author did not publish. A published asset fetches nothing
  that no merged line names.
- **The route:** GitHub, the private repository or a stolen `gh` login can withhold the build
  or serve another, which is refused. They cannot get a dev install to sign a framework that
  the compiled line does not name.
- **The token is read by more binaries:** Developer-ID dev builds besides dists, and others
  when the person asks. It stays read-only and limited to `OWNER/DISTS`. A leak shows the dists
  and the self-built tarballs. It is still read in one place, under the architecture guard.
- **Hosts:** a dev install with the token also reaches `api.github.com` and
  `release-assets.githubusercontent.com`, which a dist reaches already. oso still has no
  network code: everything goes through `/usr/bin/curl` via `oso-platform::process`.
- **Proposed REVIEW.md gate:** "A change to what anchors a CEF build that an install signs
  (the public builds list, `packaging/cef/self-builds.txt` as compiled into `oso-browser`, or
  the checks against either) is a change to the trust model."

## Changes to accepted ADRs

- **0266:**
  - Decision 3, "A release asset on the private dists repository is not used": the tarball also
    goes there, uploaded by the author's user (decision 2). `dist` still has no GitHub
    credentials and takes it from `/usr/local/oso-dist/cef`.
  - Decision 4, "Nothing else reads the separate list": a dev install's updater reads it too,
    as compiled in. A dist's does not.
  - Decision 7, "the in-app updater never installs it", and "As built", "`just install` ...
    refuses a self-built build kept in the state directory": both are reversed for dev
    installs.
  - The header comment of `self-builds.txt` changes to match.
- **0267, decision 5 (as amended by 0272):** `just dist-release` gains a step between 2 and 3,
  the tarball to the private repository.
- **0206:**
  - "Updates and signing", "It reaches two hosts only": a dev install with the token also
    reaches `api.github.com` and `release-assets.githubusercontent.com`.
  - B1b, "The trust anchor is the builds list": for a self-built build, the line compiled into
    oso or in the checkout.
  - B7b, "The SHA-256 shown is the list's": or the compiled line's.
- **0212:**
  - "Which installs": `check_app` still runs only in a dist, but a Developer-ID dev install
    reads the token too, for the CEF check, and others on request.
  - The keychain guard's single caller moves to the shared module.
- **0211:** the private repository also holds `cef-*` releases and `cef-self.txt`. "Nothing else
  is in it but a README" no longer holds.
- **0270:** `dist-install.sh` gains `token`, which makes the same item for a Mac with a dev
  install.

## Consequences

- A Mac that builds oso from source, with the token, runs the same Chromium as the dists,
  within a day of the next check (Developer ID) or at the next `browser-update-check`.
- A renewed or new line reaches a dev install only after a rebuild from `main`. Until then the
  install keeps its build and is told once the build's line has expired.
- The private repository grows by about 144 MB per self-built build or renewal, until the
  author deletes old ones.
- **Gates:**
  - **Dependencies:** none.
  - **Keychain:** a new reader of the existing item (dev installs), still in one place. No new
    item, no write from oso. One new writer, `dist-install.sh token`, run by the person.
  - **Network:** new hosts for dev installs, through `/usr/bin/curl` only.
  - **Processes:** none new (curl, tar and codesign already run).
  - **Files written:** `cef/<version>/origin`, and `cef-source` in the staged copy.
  - **Trust model:** decision 8.
  - **Protected files:**
    - `packaging/macos/dist-publish.sh`, `dist-release.sh`, `dist-install.sh`,
      `browser-bundle.sh` and their tests;
    - `packaging/cef/self-builds.txt` (comment) and `README.md`;
    - the `Justfile` (`cef-self-publish`);
    - `crates/oso/tests/architecture/keychain.rs`;
    - `guardrails/` public API snapshots if a public item changes;
    - `REVIEW.md`.
  - **Accepted ADRs:** the amendments above.
- **Steps,** each its own pull request:
  1. **Publishing:** `dist-publish.sh cef`, `just cef-self-publish`, the step in
     `dist-release.sh`, their tests, and the index format in `docs/dev/dist-build.md`.
     Running it once publishes 160.
  2. **The updater:** the compiled list and its reader, the choice, the shared token module,
     the private index and the fetch, `origin`, the report's lines, staging's anchor and
     `cef-source`, the `own_team` rule, and the architecture guard. Unit tests with stand-ins,
     as `whole_tests.rs` does.
  3. **Installing:** `browser-bundle.sh verified` taking `self` for `just install`;
     `dist-install.sh token`; `docs/user/daily-use.md`; `packaging/cef/README.md`; the
     comment in `self-builds.txt`; REVIEW.md's gate.
- **To check on a real Mac, at step 2:** whether a Developer-ID dev install reads the item
  made by `dist-install.sh token` without a prompt, and whether "Always Allow" holds across
  local-certificate rebuilds. This is ADR 0212's open point on the partition list.

## Alternatives considered

- **The private index as the only anchor:** no rebuild needed for a renewal, but the author's
  `gh` login, or GitHub, could get any framework signed on every dev install.
- **`self-builds.txt` fetched from `main` on GitHub:** renewals without a rebuild, but the
  anchor would be GitHub and push access to `main`, not the commit the person built.
- **A `self` line on the public list:** rejected by ADR 0266. Every install would stop reading
  the list, and the workflow's token would write the line.
- **A public release asset:** the author decided against it. It would hand out a browser build
  that only oso's maintainers vouch for.
- **The nightly job uploading before the merge:** harmless to the anchor, but it would use the
  private repository unattended, and the merge should come first.
- **A `just install` step that downloads the tarball:** the token would pass through the shell
  (`security find-generic-password -w` prints it).
- **Expiry that removes an installed self-built build:** the only way back is the CDN's older
  Chromium, which lacks the fixes.
- **The daily check reading the token in every kind of install:** a keychain dialog at random
  moments, perhaps after every ad-hoc rebuild. Making it depend on a "no UI" flag of the
  keychain query would rest on behaviour not yet measured for the file-based login keychain.

## Step 1, as built (2026-12-12)

- **`dist-publish.sh cef [COMMIT]`**, run as `just cef-self-publish [COMMIT]`, and
  `dist-publish.sh cef-index-add INDEX LINE`, which checks and extends `cef-self.txt` as
  `index-add` does `dists.txt`. With no COMMIT it fetches origin and takes `origin/main`. It
  reads the commit's lines with `dist-release.sh self-lines`, so both read them alike.
- **Names:** each release is tagged `cef-<version, + as ->-<first 12 hex of the SHA-256>`.
  Its asset is uploaded under the tarball's name with `-` for `+`, from a copy in a private
  folder that is the file checked. Decision 2's `cef-<version>` alone would clash on a renewal,
  which keeps its version, and GitHub renames assets whose names hold special characters. The
  updater finds an asset by its id, so neither name matters to it.
- **A draft no index lists** (one a failed run left) stops the next run, which names the
  `gh release delete` to run. It is never reused, since its asset was never checked.
- **`just dist-release`** runs `just cef-self-publish COMMIT` after step 2's install, inside
  the same "the commit lists a self-built CEF in use" branch. A failure stops the release
  before the tag is pushed. `just dist-release N publish` does not run it.
- **Tests:** `dist-publish-test.sh` covers `cef-index-add` on samples, and `cef` against a
  stand-in `gh` that keeps a repository in a folder: the first publish, a run with nothing new,
  a renewal, a tarball not its line's, no tarball, a draft left behind, an index that cannot be
  written, another digest or none, an index that is not one, and a commit with no list or only
  expired lines. `dist-release-test.sh` covers the order (after `sudo`, before the build), a
  failed publish stopping the release, `publish` and a commit with no line in use.

## Step 2a, as built (2026-12-12)

- **`update/repository.rs`**, a private module of `oso_browser::update`, holds what both checks
  of the private repository share, moved out of `whole.rs` with no change in behaviour:
  `TOKEN_SERVICE` (still `oso_browser::update::TOKEN_SERVICE`), the `Get` trait and `Curl`,
  `token_item` (the one call of `keychain::generic_password`), `access` (the account and the
  password as a repository and a token), `fetch_file` (a file through the contents API, a
  refused token and a missing file said as before, and the token's days left), and
  `fetch_asset` (the one redirect, to the assets host alone, without the token, then the size
  and SHA-256). `whole/answer.rs` moved to `repository/answer.rs`.
- **The keychain guard** (`crates/oso/tests/architecture/keychain.rs`) names
  `update/repository.rs` as the one caller, still called once.

## Step 2b, as built (2026-12-12)

- **`update/self_list.rs`** compiles in `packaging/cef/self-builds.txt` and reads it as
  `list.py`'s `check_self_list` does: printable ASCII, every line but a comment or an empty one
  in the format, the file name made from the version, a five-digit API range that is not empty,
  a size within B7a's limit, an expiry 0 to 30 days after the build, one line a version. A file
  that does not parse gives no line, and a test parses the committed one. It reads
  `cef-self.txt` as strictly, and `find` refuses an index line whose version or size differs
  from the compiled line with the same SHA-256.
- **`update/self_fetch.rs`:**
  - `candidate` applies decision 3's rule.
  - `locate` reads the item only for a candidate, and only when the person asked or
    `signature::own_team()` names a team. It then reads `cef-self.txt` through
    `repository::fetch_file`.
  - `download` fetches the asset through `repository::fetch_asset`, at most the compiled
    line's size in 15 minutes, checked against its size and SHA-256.
- **A check** (`update.rs`):
  - First, in a dev install, it removes each kept build whose `origin` says `self` and whose
    SHA-256 no compiled line gives. Then it tries the candidate.
  - If the build is kept, the CDN builds are not tried. If the candidate was not fetched or was
    refused, the CDN path runs as before in the same check.
  - "Behind" counts the unexpired compiled lines.
  - The tarball is taken out once to check it, and kept with `origin`, as B7a keeps a CDN build.
- **What it says** (`app/browser_update.rs`):
  - why a candidate was not fetched (`Report::self_not_fetched`): in the echo area when asked,
    otherwise in `*Messages*` at each daily check. A Mac with no item hears it only when it
    asks;
  - an expired line for the build the bundle holds (`Report::self_expired`): from the 7th day
    in the echo area too;
  - the token's last 14 days (`Report::token_days`), in `*Messages*`.
- **Public API:**
  - `oso_browser::update::check` takes `asked`;
  - `Report` gains `self_not_fetched`, `self_expired` and `token_days`.
- **Installing** (`install.rs`):
  - `confirm` gives the compiled line's SHA-256 for a kept build whose `source.sha256` a
    compiled line gives, with no list fetched. What was kept only picks the anchor.
  - `stage` checks the copy against that line, its API range included, with no list step.
  - Every copy staged now gets `Contents/Resources/cef-source`: `self <sha256>`, or `cdn`, as
    `browser-bundle.sh` writes it.
- **Tests** (`self_list_tests.rs`, `self_fetch_tests.rs`, `install_tests.rs`):
  - stand-ins for curl, GitHub and the keychain item, and no network;
  - the token goes only to the API host;
  - the daily check of a build with no team reads nothing;
  - no item is said only when asked;
  - a refused token, no index, an unpublished build or a disagreeing index each leaves the CDN
    path;
  - a tampered tarball is refused;
  - an expired line or a CDN build as new reads no token;
  - a renewal replaces a kept build, and a commit without the line removes it;
  - an expired line for the build held is said;
  - staging against the compiled line, and a kept tarball that the line does not give refused.

## Step 3, as built (2026-12-12)

- **`browser-bundle.sh verified`**, which `just install` and `just install-devid` run, copies
  the kept tarball first.
  - When the checkout's `self-builds.txt` has a line for its version that gives the copy's
    SHA-256, it checks the copy against that line, the API range included, and warns once the
    line has expired.
  - Otherwise it checks the copy against the builds list, as before: a CDN build of the same
    version, or a tarball the line no longer gives. It no longer refuses a self-built build
    outside `just dev-bundle`. The `self` word that `dev-bundle` passes changes nothing now, so
    the `Justfile` is unchanged.
- **`cef-source` in an installed bundle** (approved by the author, 2026-12-12):
  - `verified` writes `WORK/cef-source` (`self <sha256>` or `cdn`), as `fetch` does for a dist.
  - `assemble` copies it into `Contents/Resources/cef-source` when the framework it puts in
    came from such a `WORK`, and removes a stale one otherwise.
  - So `just install` bundles name their CEF's source, as dists and staged copies do, and
    `self_expired` works for them. `just dist`'s own copy of the file is unchanged.
- **`dist-install.sh token OWNER/DISTS [APP]`** makes the keychain item for an app built from
  source, or a new token for a dist, with no network:
  - `ask_token` reads the token, shared with the dist install;
  - `store_token` writes it, also shared with the dist install;
  - then it names the partition-list command for a Developer-ID app, or `browser-update-check`
    and "Always Allow" for any other.
  - `APP` must be an absolute path ending in `.app`, with no space, as `security -i` splits at
    spaces.
- **Tests:**
  - `browser-bundle-test.sh` runs `verified-with`, a test hook with the lists given, on:
    - a kept self-built build;
    - an expired line;
    - another API range;
    - a CDN build of the same version;
    - a CDN build with no line;
    - a self-built build that no line names and the list lacks.
    It also checks the `cef-source` that `assemble` writes, and refuses one not in its format.
  - `dist-install-test.sh` covers `token`:
    - the item for the default app and for another;
    - a team named or not;
    - no network;
    - the token on no command line, in no environment, in no output, and in no file but the
      stand-in keychain's input;
    - no app, a relative path or one with a space, a bad repository, and not a token.
- **Docs:** the header of `self-builds.txt`, `packaging/cef/README.md`, REVIEW.md's gate
  (decision 8) and `docs/user/daily-use.md`, "The self-built CEF for oso built from source".
