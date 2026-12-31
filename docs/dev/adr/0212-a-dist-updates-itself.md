# 0212. A dist updates itself

- Status: Accepted (the author, 2026-12-02), amended by 0270, 0271, 0320, 0355 (an update's mark is the two arrows) and [0377](0377-a-themes-font-is-fetched-after-a-yes.md) (the token, for a theme's font); steps 1, 2 and 3 built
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
  (Since ADR 0270, `dist-install.sh` makes this item at the first install.)
  `-T` lets oso alone read it without a dialog; another program asks the person first. The
  access is by oso's designated requirement (its identifier and Team ID), so a newer dist reads
  it too.
- oso reads it with the Security framework (`SecItemCopyMatching`), on the updater's thread,
  only for a check, and keeps it no longer than the check. (Since ADR 0377 also for a theme's font
  the person said yes to, on the same thread, in any install with the browser.) It is never written to a file, a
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

- **Staging, on yes:** the kept app is checked again as above, then moved, by a rename, to
  `oso.app.new` beside the running bundle (oso-2's choice, 2026-12-02: on another volume than
  the state directory, it says so and stops). It is not signed again. If the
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
  finds `trying`. The docs say so. (Since ADR 0320, the next install, or the start after a
  rollback, moves it into `browser/kept/` while a process runs from it, a session's host of
  that build, rather than removing it.)
- **By hand:** `browser-rollback` (`Person`, `y`/`n`) rolls back from whatever oso installed
  last, a CEF build or a dist, naming it in its question (oso-2's choice, 2026-12-02, in place
  of a `dist-rollback` of its own): it marks N bad, and the next `oso-restart` swaps the build
  before in.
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
  `dist-update-check` and `dist-update-install`, both `Person` and with no key; the answer and
  the rollback are B7b's `browser-update-install-answer` and `browser-rollback`.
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
  - **Fixed 2026-12-11:** the check refused every real dist. Its list of Mach-Os predated
    ADR 0231's view helper (3c-2), so `Contents/MacOS/oso-view-helper` was "code that was not
    signed here"; and behind that, the framework was asked for `identifier
    "io.github.wakamenod.oso"`, though it is signed as CEF's `org.cef.framework`. Now the view
    helper is one of the Mach-Os, with the hardened runtime and no entitlements, as
    `app-bundle.sh check-view-helper` has it, and each piece is asked for its own identifier
    with the team and `notarized`: the framework `org.cef.framework`, the view helper
    `io.github.wakamenod.oso.view-helper`, the app `io.github.wakamenod.oso`. dist-3 reached a
    Mac through `dist-install.sh`, which does not run this check. Unit tests take a stand-in
    bundle with the view helper, refuse one without it, with another Mach-O, or with the view
    helper's entitlements wrong, and pin which identifier each piece is checked as.
  - **Fixed 2026-12-31:** the check refused every dist with ADR 0357's device helper, as its
    list did not have `Contents/MacOS/oso-device-helper`. Now a bundle may hold it or not, as a
    session's host (ADR 0312): where it is, a file of its own and a Mach-O, with no
    entitlements, checked as `io.github.wakamenod.oso.device-helper` with the team and
    `notarized`. A dist from before this takes no dist with the helper, so one dist, the bridge,
    has this check and holds no helper (the author, 2026-12-31): the older ones take it, and it
    takes the next. `dist_device_helper` in `app-bundle.sh` says whether a dist holds the
    helper; `sign`, `check` and the smoke run hold a dist to exactly that, and an install always
    holds it. With the bridge, a device shows still pictures and takes no touches or keys. As a
    dist looks only at the index's last line, the next one is published once every Mac has the
    bridge. Since then a dist holds the helper again. Unit tests now compare the list with the programs
    `packaging/macos` names, and put a bundle its scripts assemble and sign ad hoc through the
    check and a CEF install.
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

#### As built (step 3, 2026-12-02)

- **First, the token's copies:** `answer::request` writes the curl configuration into one
  buffer of the length it needs, counted first, from borrowed pieces, so that no buffer grows
  and leaves a copy of the token behind; a test checks the bytes.
- **The note** stays as B7b wrote it: a version `dist-N` marks a dist's install. For one,
  `swap_in`, the rollback at start and `browser-rollback` check the copy with
  `check_notarized_by_team` and this process's team (`whole::check_copy`), not as signed like
  this app, and mark N in `dist/bad`, not `cef/bad`; `Trial::done` takes no CEF build off
  `pending`. Lines about a dist start `oso:` and name it `oso dist-N`.
- **The question:** B7b's, with what it offers a CEF build or a dist (`install/offer.rs`). A
  dist is asked about with no list fetched, its SHA-256 the verified one. A check that verified
  a dist, and the updater's look at start (`update::waiting_app`), offer it. In a dist,
  `browser-update-install` asks about the dist too, as a dist installs no CEF build by itself;
  `dist-update-install` runs the same command. A `no` is kept by `dist-N`.
- **Staging** (`update::stage_app`, `whole/stage.rs`), holding `browser/lock` and then the
  note's lock: the dist still waits, is above this install and not in `dist/bad`; it is checked
  again in full (signature, notarization, spctl, entitlements, `Info.plist`, `cef-version`);
  `oso.app.new` is cleared only if the note names it as oso's (B7b's rule); the dist is renamed
  there, an error saying another volume or a folder oso cannot write in words for the person;
  it is checked again there, and the note says `staged`. Any failure after the rename removes
  `oso.app.new`; one before leaves the dist waiting.
- **Trying, as decided:** a dist is on trial from its own start until its first
  `CefInitialize` returns. The new instance's `startup` finds the note `swapped`, with its own
  executable the note's `oso.app`, and marks it `trying` with a new line, `by <pid>`, this
  process's id; the loader's `Trial::begin` takes that trial over, and `done` marks it `ok`.
  `startup` runs twice in a process (the updater's thread and the loader), so a `trying` by this
  process is a second look and does nothing; one by another process is a process that ended
  before its trial settled, and is rolled back: N to `dist/bad`, the build before swapped back,
  the note `discard`. A clean exit with the trial unsettled (`update::release_trial`, from
  `ending`, trying the note's lock for at most 250 ms) and a `Trial` dropped unsettled put
  back `swapped` only if the note is still `trying` by this process, so that the next start
  tries again; an exit that misses the lock rolls back at the next start. A later process that
  gets the same id, which macOS rarely gives, tries the build once more rather than rolling it
  back. CEF's trial marks its `trying` by process too, so a second `startup` after the loader's
  `begin` no longer takes its own trial for a failed one; a note an older oso wrote, with no
  `by`, is read as before. The build before, opened from `oso.app.new` while the dist is
  `swapped` (its executable the note's `oso.app.new`), rolls the dist back too. The old instance
  still undoes the swap if the new one does not take over. (oso-2 asked for this in place of a
  first attempt that kept B7b's trial from `CefInitialize` only, 2026-12-02.)
- **The rollback's question** is the host's now: `browser-rollback` asks it through
  `BrowserRequest::RollBackQuestion`, naming what the note says oso installed last
  (`update::installed_by_oso`, read by the updater's thread at start), `CEF <version>` or
  `oso dist-N`.
- **New public items:** `oso_browser::update::{stage_app, waiting_app, installed_by_oso,
  release_trial}`;
  oso-core's `BrowserRequest::RollBackQuestion`. Command: `dist-update-install` (`Person`, no
  key).
- **Checked** by unit tests: a waiting dist moved beside a stand-in running app and noted
  staged as `dist-8`, and then no longer waiting; refused when not waiting, not above this
  install, not checking out (left waiting), beside an `oso.app.new` oso did not make (left
  there), or rolled back from; the build before, opened by hand, rolling the dist back and
  marking it bad; a dist marked `trying` by its own start, a second look doing nothing, and the
  trial settled by `begin` and `done`; a trial released at exit or dropped unsettled put back
  to `swapped`, a release leaving another process's alone, and one by another process rolled
  back; the note's `by` line; CEF's crash test with the next start another process; the
  question's and the rollback's names. Not tried: a real swap of a signed, notarized dist, which needs the
  author's key, and a window: no session ran the question.

#### As built (what a check says, 2026-12-20)

- One `dist-update-check` looked as if it had to be run twice: it named only CEF, said that CEF
  was the newest, and then said nothing while a newer dist was downloaded and verified. Now, when
  asked, it says at once that it looks for a newer oso and a new CEF build, and says when the
  index lists a dist it goes on to download (`check_app` tells its caller, before the download).
- The steps run in the same order as before, but what they found is said together at the end,
  the dist's answer last, as the echo area keeps the last line.
- One ask waits at a time. A second one starts no check and says that one is running, naming the
  dist if one is being downloaded. An ask during the daily look is answered by that look in a
  dist; in any other install it gets its own look after it, as the daily one may not read the
  token (ADR 0271).
- The daily look says what it said before, and no progress. (Amended on 2026-12-23: the header
  shows its download; see "As built (the header says how far an update is)".)

#### As built (trying a failed check again, 2026-12-20)

- A dist's check that failed counted as that day's look, as only CEF's check sets the times. Now
  it is tried again three hours later, as "Checking" says, alone: CEF's list and the extensions
  keep their own times. The time is kept in memory, so an oso started again waits for the next
  daily look.
- Tried again: an index that was not read, a state directory that failed, another oso holding the
  lock, and a dist that could not be downloaded or was refused. Not tried again: an oso that is no
  dist that updates itself, no token, and a keychain that does not give it, as reading it again
  may ask the person again.
- A dist that was downloaded and failed is downloaded at most once more before the next daily or
  asked look, as it is some hundreds of megabytes and one refused would be refused again.
- A check tried again says a dist it verified, as the daily look does, and one it refused in
  `*Messages*` only. It says nothing of an index not read again, nor of the token's last days.

#### As built (how far it is, 2026-12-23)

- A check tells its caller how far it is with a build it fetches, a dist or a CEF build
  (`update::Progress`): the bytes here of the size the index or the list gives, at most once a
  percent, then which of its checks runs. A dist has four: its SHA-256, the unpacking, its
  signature with the notarization, and Gatekeeper. A CEF build has the first two. The bytes are
  those the bounded run of curl already looks at to stop a file that grows too large, so curl and
  its arguments are unchanged.
- `check_app` told of a newer dist before the download; now it tells first that none of its bytes
  are here, which says the same.
- Staging a dist says its steps, as staging a CEF build does (`Step`): checking it again, moving it
  beside `oso.app`, and checking it there. An install that fails says at which. `Step::place` says
  which step of how many, with the restart as the last.
- Nothing of what is fetched, checked or refused changed.

#### As built (the header says how far an update is, 2026-12-23)

- The author chose it from mock-ups: the selected window's header says how far an update is, beside
  the language server's state. A message was not enough, as the next key takes it away.
- **Downloading:** `dist-31 ━━━━━─────── 42%`. The bar is full only once all of it is here.
- **What has no share to show** has a mark that turns, as a working session's does (`[sessions]
  spinner`): `⠹ looking for updates` once a check was asked for, `⠹ dist-31 verifying 3/4` and
  `⠹ dist-31 installing 2/4`. Signing a CEF build, when macOS may ask for the key, is a warning:
  `⚠ CEF 158 signing 5/7: keychain`.
- **In colour:** the bar's filled part and the mark that turns are green, the colour of what runs
  ([ADR 0326](0326-colours-by-role-and-the-selected-windows-edge.md)), as a working session's mark is.
  The percent is in the text's colour, and the rest is dim. A modeline has no green.
- **The daily look's download shows too,** a dist's or a CEF build's, as the author chose: only in
  the header, with no message, sound or change of focus. A daily look that fetches nothing shows
  nothing.
- **Asked again meanwhile,** the check says the details: `oso: a check is already running; dist-31:
  118 of 281 MiB downloaded (42%)`.
- **What failed or was refused is an error** (ADR 0301), with its reason, where it was said aloud
  as a message before. What was said in `*Messages*` only still is: a daily look that could not read
  the index, and a dist refused again when a check is tried again by itself.
- `Status`, `get-state` and the agent channel say nothing of it: the app gives it to the drawing.

#### As built (what a note proves, 2026-12-31)

The author's decision, 2026-12-31. The rule stays: oso removes `oso.app.new` only if the note in
`browser/install` names it, by the path of `oso.app` and the inode of the copy's main executable.
The note now goes on naming a copy that is still oso's, where it was dropped before and the next
install refused the copy as not oso's:

- **Another `oso.app` in its place,** as after `dist-install.sh` or a dist unzipped by hand: while
  `oso.app.new` is still the copy the note names, the note stays and says only that. Nothing is
  swapped, tried or rolled back by it, and no start removes the copy; the next install clears it.
- **Another device number.** macOS numbers its volumes as it mounts them, so a volume's number may
  change over a restart of the machine
  ([ADR 0204](0204-a-directorys-identity-that-a-restart-keeps.md)). A note's old number is read as
  today's only if both its identities have the same number, and its `oso.app` lies on the state
  directory's volume, by the volume's UUID, one of APFS, which never gives an inode twice. The
  inode must match as before. A note of another volume, or with two numbers, proves nothing.
- **A staging cut short:** the note names the dist as `discard` before the rename to
  `oso.app.new`, and as `staged` once it is checked there. If oso ends in between, the next start
  removes the copy, and a later check fetches the dist again. A CEF build's staging, which makes
  its copy rather than moving one, has no such note yet.
- **At start, `discard`** removes the copy only if it is the one the note names; before, it removed
  whatever was there. A copy to be removed is first renamed into `browser/kept/` (ADR 0320), so that a
  removal cut short leaves no part of it at `oso.app.new`; the next sweep removes the rest.
- **Not changed:** a build before that does not pass its check when a failed one is rolled back
  from stays where it is with no note, and the next install refuses it. `discard` would remove it at
  the next start, though it may be the only oso that works.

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
