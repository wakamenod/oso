# 0212. A dist updates itself

- Status: Accepted (the author, 2026-12-02); steps 1 and 2 built
- Date: 2026-12-02

## Context

A dist ([ADR 0205](0205-developer-id-signing-and-notarization.md), as amended on 2026-12-02) is
built on the Mac mini from a tag the author signed
([ADR 0210](0210-building-the-distribution-on-the-mac-mini.md)) and published to a private
repository with an index, `dists.txt` ([ADR 0211](0211-publishing-a-dist.md)). Its CEF updater
only reads the public builds list, as a dist cannot sign a framework of its own.

The author chose (2026-12-02) that a dist install updates itself as a whole app: it fetches a
newer dist, verifies it, asks, and swaps it in at `oso-restart`, with B7b's swap and rollback
(ADR 0206). It reads the private repository with a read-only fine-grained token kept in the
work Mac's keychain, sent to `api.github.com` alone; it follows the asset's one redirect, to
`release-assets.githubusercontent.com` alone, without the token; and it warns before the token
expires.

The route is not trusted: a dist install takes a build only for what it can check itself.

## Decision

### Which installs

- Only a dist: a bundle that holds the `distribution` mark and whose own signature is a
  Developer ID's, with a Team ID. Any other install (`just install`, `just install-devid`,
  `oso dev`) never runs it, and keeps B7's CEF updater as it is.
- `[browser] update = "off"` in the config stops the daily look, as it does CEF's (as built,
  step 2: no key of its own).

### The build number

- A dist's `CFBundleVersion` is its N, the `dist-N` it was built from; `CFBundleShortVersionString`
  stays oso's version. `dist-build.sh` passes N to `just dist` as `OSO_DIST_NUMBER`, which
  `just dist` requires (1 to 9 digits, no leading zero) and writes; `just dist` by hand without
  it is refused. `dist-publish` checks that the bundle's `CFBundleVersion` is the N it
  publishes.
- A dist install takes only a build whose N is above its own, read from its own bundle.

### Where the token is

- One generic password item in the person's login keychain: service
  `io.github.wakamenod.oso.dists`, account `OWNER/DISTS`, the token as its password. The person
  adds it once with `security add-generic-password -s io.github.wakamenod.oso.dists -a OWNER/DISTS
  -T /path/to/oso.app -w`, which asks for the token rather than taking it on the command line.
  `-T` lets oso alone read it without a dialog; another program asks the person first. The
  access is by oso's designated requirement (its identifier and Team ID), so a newer dist reads
  it too.
- oso reads it with the Security framework (`SecItemCopyMatching`), on the updater's thread,
  only for a check, and keeps it no longer than the check. It is never written to a file, a
  log, `*Messages*`, a command line or the environment.
- **Unknown, checked on the work Mac at step 2:** an item `security` makes carries the
  partition `apple-tool:`, and macOS may then ask before oso, of another partition, reads it.
  If it does, the person allows oso's team once with
  `security set-generic-password-partition-list -S apple-tool:,teamid:TEAMID -s
  io.github.wakamenod.oso.dists`, which asks for the keychain's password; the docs say so.
  oso has no masked prompt in which to take the token itself.

### Checking

- On the updater's thread, as B7a's daily check: once a few minutes after start, then once a
  day, three hours after a failure. `dist-update-check` (`Person`) checks at once.
- **The index:** `GET https://api.github.com/repos/OWNER/DISTS/contents/dists.txt` with
  `Accept: application/vnd.github.raw`, at most 64 KiB in 60 seconds, no redirect followed. It is
  read as ADR 0211 says: one bad line, and the whole index is unread. The highest N is taken.
- **The token's expiry:** curl writes the answer's headers to a file of the check's private
  directory; `github-authentication-token-expiration`, when there, is read, and
  `*Messages*` warns from 14 days before, once a day. A 401 says that the token is refused or
  expired, never what it is.
- **Nothing newer:** when the index's highest N is not above the install's own, the check ends.

### Fetching

- **The zip:** `GET https://api.github.com/repos/OWNER/DISTS/releases/assets/ASSET` with
  `Accept: application/octet-stream`, no redirect followed. The answer must be a 302 whose
  `Location` is an `https` address of `release-assets.githubusercontent.com` itself, with no user
  part and no port but 443, at most 4 KiB. A second curl fetches that address without the token
  and without any header of the first, into a new private directory, at most the index's
  `SIZE` bytes in 30 minutes. Any other answer stops the check.
- **The token reaches curl** on its standard input as its configuration (`--config -`, a
  `header = "Authorization: Bearer ..."` line), never in its arguments or environment; curl
  reads no `.curlrc` (`-q`). Both curls are `/usr/bin/curl`, started through
  `oso-platform::process`, as B7a's are.
- The zip's size and SHA-256 must be the index line's.

### Verifying, before anything is asked

In a new private directory of the state directory's `dist/`, all off the UI thread:

- **Unpacking:** `/usr/bin/ditto -x -k --norsrc --noextattr --noqtn --noacl`, bounded in time,
  then a walk, as B7a's: only directories, files with one name, and links that stay inside the
  bundle; at most 20,000 entries, 32 levels and 2 GiB in all; `oso.app` alone at the top.
- **The signature:** valid strictly, with its nested code and every architecture, against
  `anchor apple generic and certificate leaf[subject.OU] = "<team>" and identifier
  "io.github.wakamenod.oso"`, the team read from this process's own signature, so no Team ID is
  in the repository (`signature::check_signed_by_team`); the requirement `notarized`; and
  `/usr/sbin/spctl --assess --type execute`, of whose output only its `source=` line is read,
  which must be "Notarized Developer ID".
- **Every Mach-O** (by its magic) has the hardened runtime and exactly the entitlements of
  ADR 0206's Developer ID column (`signature::check_entitlements`, as B7b's check).
- **What it says it is:** its `Info.plist`'s `CFBundleIdentifier` is oso's; `CFBundleVersion` is
  the index line's N, above the install's own; `CFBundleShortVersionString` is the line's
  version; `cef-version` is the line's CEF, not older than the install's own; it holds the
  `distribution` mark; and N is not in `dist/bad`.
- A build that passes is kept, marked waiting; any failure removes the directory and says why
  in `*Messages*`, never what the archive named.

### Asking

- As B7b asks: at start and after a check that kept a build, a question in the float, `yes` or
  `no`, `C-g` for `no`; `dist-update-install` (`Person`) asks at once. "Install oso VERSION
  (dist-N, CEF CEF, SHA-256 first 16 digits) and restart?", with the whole SHA-256 in
  `*Messages*`. An agent can neither open nor answer it.

### Installing, trying and rolling back

- **Staging, on yes:** the kept app is checked again as above, then cloned (or copied, on
  another volume) to `oso.app.new` beside the running bundle. It is not signed again. If the
  bundle's folder cannot be written (`/Applications` without admin rights), it says so and
  stops: a dist that updates itself lives in `~/Applications`.
- **The swap:** B7b's, at `oso-restart`: the note (`browser/install`) gains the kind `app`;
  `swap_in` checks the copy again, by the team requirement and `notarized`, swaps it in with
  `renamex_np(RENAME_SWAP)`, and undoes the swap if the new instance does not take over.
- **Trying:** the note says `trying` from the swap until the new instance has taken the restart
  handoff and its first `CefInitialize` has returned; then `ok`. A new instance whose start finds
  `trying` left by an instance that never got there rolls back: N goes to `dist/bad`, the build
  before is swapped back, and the note says `discard`.
- **A dist that cannot start at all** cannot roll itself back. The build before is
  `oso.app.new` beside it until the next install, and opening it rolls back, as its own start
  finds `trying`. The docs say so.
- **By hand:** `dist-rollback` (`Person`, `y`/`n`) marks N bad; the next `oso-restart` swaps the
  build before in.
- One install at a time, CEF's or the app's, under `browser/lock`.

### Where the code goes

- `oso_browser::update`'s new `whole` module (as built, step 2: inside `update`, whose store,
  lock, walk and signature checks it reuses, rather than a module of its own): the index, the
  fetching, the verifying and the staging, reusing `update`'s note, swap and trial, and
  `fetching`'s bounded runs. `fetching`'s run gains standard input for curl, and its fetch the
  headers' file.
- `oso_platform::keychain` (macOS, `browser` feature): `generic_password(service)`, returning
  the account and the password; `oso_platform::signature::{own_team,
  check_notarized_by_team}`.
- In oso: the wiring on the updater's thread, the question, and the commands
  `dist-update-check`, `dist-update-install`, `dist-update-install-answer`, `dist-rollback`,
  `dist-rollback-confirmed`, all `Person` and with no key.
- `packaging/macos`: `OSO_DIST_NUMBER` in `just dist` and `app-bundle.sh assemble`, in
  `dist-build.sh` and in `dist-publish.sh`.

### Steps

Each its own pull request:

1. The build number: `CFBundleVersion` is N in a dist.
2. The keychain item, the index, the fetching and the verifying: a verified dist waits, and
   `*Messages*` says so. The docs give the person the one command that makes the keychain item,
   and the one that allows oso's team if macOS asks.
3. The question, staging, the swap, trying and rolling back. (oso-2 moved the question here
   from step 2 on 2026-12-02: a question whose yes does nothing would be built once and thrown
   away, and B7b's question is made to ask about an app as well as a framework only once.)

#### As built (step 1, 2026-12-02)

- `just dist` refuses an unset or malformed `OSO_DIST_NUMBER` with its other refusals, before
  it reads the keychain, and writes it with
  `plutil -replace CFBundleVersion` after the `distribution` mark, before signing. The helpers'
  `Info.plist`s keep oso's version. Its last message names the build number.
- `dist-build.sh` passes the tag's N as `OSO_DIST_NUMBER`.
- `dist-publish.sh` reads the unpacked app's `CFBundleVersion` and refuses one that is not the
  N it publishes.
- Checked on a stand-in app (no signing, notarizing or publishing): `plutil` writes the number
  into the template's `Info.plist`, which still lints, and `dist-publish` passes the matching
  N and refuses another.

#### As built (step 2, 2026-12-02)

- **The check** (`update::check_app`) runs on the updater's thread after the extensions'
  check, in a dist only (`own_bundle` holding the mark), when the daily look is due or
  `browser-update-check` or `dist-update-check` asks; both commands ask the one thread, which
  looks for CEF too. `[browser] update` governs it, and no key of its own was added. It holds
  `browser/lock` and works in a `fetch-*` directory, as the CEF check does.
- **What it is:** a dist whose `Info.plist` gives a build number and whose signature names a
  team (`signature::own_team`, from `kSecCodeInfoTeamIdentifier`); anything else returns
  `AppError::NotADist`, said only when asked.
- **The keychain:** `keychain::generic_password` asks `SecItemCopyMatching` for one generic
  password of the service, its attributes and data; the password comes back as a `Secret`,
  which prints as `Secret(..)` and is overwritten when dropped. The account must be
  `OWNER/NAME` and the token letters, digits and `_`, or nothing is asked.
  `generic_password` takes any service, so an architecture test (`tests/architecture/keychain.rs`,
  as `openers.rs` does for the openers) lets only `update/whole.rs` name it, once; its own
  module's tests may too.
- **curl:** `fetching::fetch_configured` gives curl `--dump-header`, `--output` and
  `--config -`, its usual bounds, and the configuration (`url`, `Accept`,
  `X-GitHub-Api-Version` and, for `api.github.com`, `Authorization`) on its standard input; a
  run with input keeps its arguments out of the log. The zip's request carries no header of
  the first. A 401 or 403 on the index says the token was refused; a 404, that there is no
  `dists.txt` the token can read.
- **The redirect:** the asset's answer must be a 302 whose `Location` is `https://` and then
  exactly `release-assets.githubusercontent.com` and a `/`, printable ASCII without `"` or `\`,
  at most 4096 bytes.
- **Unpacking:** `/usr/bin/tar`, which reads ZIP, with B7a's arguments (no owner, modes,
  extended attributes, ACLs, flags or Mac metadata from the archive), bounded to 2 GiB and 10
  minutes; the top must hold `oso.app` alone, which the framework's walk then checks
  (`unpack::check_tree`).
- **Verifying:** B7b's bundle check (`sign::check_as`) with the Developer ID column of
  entitlements and, for the framework and the app, `check_notarized_by_team` (the requirement
  with `and notarized`), then `/usr/sbin/spctl --assess --type execute -vv` through
  `fetching::run_said`, whose standard error is read for `source=Notarized Developer ID` alone.
  The `Info.plist` is read strictly: each key once, its string printable ASCII with no markup.
- **Waiting:** `browser/dist/<N>/` holds `oso.app` and `waiting` (number, version, CEF,
  SHA-256), moved in whole through a `.keep-*` directory. A later check that finds it fetches
  only the index; every other `browser/dist/<N>/` goes, also once the running dist is that N.
  `browser/dist/bad` lists numbers never fetched; step 3 writes it.
- **Said:** a dist downloaded and verified, with its version, CEF and SHA-256, and that
  installing it comes with a later oso; the token's last 14 days; a refused dist and why; no
  token in the keychain (in `*Messages*` only, unless asked); and, when asked, that nothing is
  newer.
- **New public items:** `oso_platform::keychain::{generic_password, Item, Secret,
  KeychainError}`, `oso_platform::signature::{own_team, check_notarized_by_team}`;
  `oso_browser::update::{check_app, AppReport, AppBuild, AppError, TOKEN_SERVICE}`. Command:
  `dist-update-check` (`Person`, no key).
- **Checked** by unit tests: the index's form, line by line; a newer dist fetched with the
  token to `api.github.com` alone and none to the redirect's host, kept, then found waiting with
  only the index fetched, and gone once installed; nothing fetched for an older or rolled-back
  dist; refused for a signature (stand-in), a SHA-256, a size, a redirect elsewhere or none, a
  number, a version or a CEF not the index's; the token's expiry and a 401; a token or
  repository of another form; the redirect's host rules; and curl's arguments naming no
  address. The real signature checks refuse an unsigned stand-in; the Security framework reads
  the `notarized` requirement. Not tried: GitHub, a real dist, and the keychain item's dialog
  on the work Mac (the "Unknown" above).

## Changes to accepted ADRs

- [ADR 0205](0205-developer-id-signing-and-notarization.md), "`just dist` with the browser":
  `just dist` also needs `OSO_DIST_NUMBER`, and a dist's `CFBundleVersion` is that number, not
  oso's version.
- [ADR 0210](0210-building-the-distribution-on-the-mac-mini.md): the build passes the tag's N to
  `just dist`.
- [ADR 0211](0211-publishing-a-dist.md): `dist-publish` also requires the app's
  `CFBundleVersion` to be the N it publishes.

## Consequences

- The work Mac gets each dist within a day of its publishing, after a yes.
- A route that serves anything else (a stolen read token, a stolen account of the author's,
  GitHub itself) can make a dist install fetch and refuse it, or stop serving new builds; it
  cannot make one install a build the author's Team ID did not sign and Apple did not notarize,
  nor an older one. A stopped route is seen only through the public CEF builds list, as a dist
  already says when a newer CEF needs a newer oso build.
- Anything the person runs can read the token after a dialog the person answers; oso reads it
  with none.
- The work Mac's address and the times of its checks are seen by GitHub.
- A dist that cannot start is rolled back by opening the copy beside it, by hand.

## Alternatives considered

- **The token in a file of the state directory:** any program the person runs could read it
  with no dialog.
- **Following redirects with curl:** curl would send the token on to another host if asked with
  the wrong option, and would follow to any host; oso follows one, to one host, itself.
- **Verifying with `codesign` and `stapler`:** `xcrun stapler` needs the developer tools, which
  a managed Mac may not have; the Security framework and `spctl` are on every Mac.
- **Installing without asking:** the person chose to be asked (ADR 0206, Q9).
