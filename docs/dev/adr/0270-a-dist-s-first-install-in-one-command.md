# 0270. A dist's first install in one command

- Status: Accepted (the author, 2026-12-11, through the orchestrator), amended by
  [ADR 0271](0271-dev-installs-fetch-the-self-built-cef.md) (`dist-install.sh token`) and
  [ADR 0320](0320-the-updater-keeps-a-bundle-a-host-runs-from.md) (no host of the older
  dist running); built
- Date: 2026-12-11

## Context

A dist updates itself once it is installed and its token is in the keychain
([ADR 0212](0212-a-dist-updates-itself.md)). The first install on another Mac was by hand: the
zip downloaded from the private dists repository in a browser, unpacked, moved to
`~/Applications`, then `security add-generic-password` typed with the service, the account and
the app's path. Each step can go wrong in a way the dist's own checks never see: a zip unpacked
by a tool that keeps AppleDouble files, an app put elsewhere, an item with a typo in its service.

## Decision

`packaging/macos/dist-install.sh OWNER/DISTS`, run on the other Mac, does the whole first
install. It is a new channel: a script from the public repository, run by the person.

- **How it is fetched:** from `raw.githubusercontent.com`, at a `dist-N` tag, which the author
  signed and `just dist-release` pushed: `curl -fsSLo /tmp/oso-install.sh URL && bash
  /tmp/oso-install.sh OWNER/DISTS`. It is downloaded whole, then run, never piped into bash, so
  a cut download runs nothing. The tag pins the script to what built a dist. GitHub serves it
  over https; nothing checks the tag's signature on that Mac, which has no git set up to.
- **The token:** typed once, hidden (`read -s`, from the terminal even when stdin is not
  one). It stays a variable of that shell: never exported, never in a command line, a file or
  the output. curl reads it on its standard input as its configuration (`--config -`), as
  oso's updater sends it, and only for `api.github.com`; `security -i` reads the keychain
  command on its standard input.
- **What it fetches and checks**, as ADR 0212's updater and `dist-publish.sh` do: `dists.txt`
  through the contents API, every line checked as ADR 0211 says, the highest N taken; that
  release asset through its one redirect, to `release-assets.githubusercontent.com` alone,
  fetched without the token or any header of the first request, at most the line's size; the
  size and SHA-256 against the line; no `._` or `__MACOSX` entry; unpacked by `ditto` with no
  extended attributes into a private staging folder in `~/Applications`; `codesign --verify
  --strict --deep` against `anchor apple generic and identifier "io.github.wakamenod.oso" and
  notarized`; `stapler validate` when the developer tools are installed (`xcode-select -p`), as
  `stapler` is theirs and the requirement already checks notarization; spctl's "Notarized
  Developer ID"; the dist mark; the line's build number, version and CEF.
- **The trust:** the private repository's. Only a token for it reads the index and the zip, and
  the zip must be the index's. No Team ID is in this repository, so the first install does not
  pin the team; its updater pins every later dist to this one's team (ADR 0212). The script
  prints the team it installed only inside the partition-list command.
- **Where:** `~/Applications/oso.app`, where a dist updates itself. One there already must be
  an older dist and not running (`pgrep` on its executable): it is asked to quit (`C-x C-c`),
  then replaced. Anything else (a dev install, the same or a newer dist) is left as it is and
  the script stops, before it asks for the token when it can tell. (Since ADR 0320, no
  session's host may run from it either, `pgrep` on `oso-session-host`.)
- **The keychain item:** ADR 0212's, made as ADR 0212 says: `add-generic-password -U -s
  io.github.wakamenod.oso.dists -a OWNER/DISTS -T ~/Applications/oso.app -w TOKEN`, fed to
  `security -i`; then read back with `find-generic-password` (attributes only). ADR 0212's
  open point on the partition list stays open: the script does not change the list, which would
  ask for the keychain's password every time. It prints the command, with the installed app's
  team, for the person to run if macOS asks before oso reads the token.

## Changes to accepted ADRs

- **0212**, "Where the token is": the person no longer types `security add-generic-password`;
  `dist-install.sh` makes the same item. The rest of 0212 is unchanged.

## Consequences

- The work Mac needs one line and the token, and no developer tools.
- The script runs only from a `dist-N` tag made after it was merged.
- `dist-install-test.sh`, in `just script-tests`, runs it against stand-ins for curl,
  security, codesign, spctl, xcode-select, xcrun and pgrep, with a home folder of its own and a
  made-up dist; the token is typed into a pseudo-terminal. The stand-ins mark any command line
  or environment that holds the token, and a token sent to the assets host. Not tried: GitHub,
  a real dist and the keychain.

## Alternatives considered

- **`curl ... | bash`:** shorter, but a cut connection runs half a script.
- **`security add-generic-password ... -w` asking for the token itself:** the person would type
  it twice, as the script needs it first to fetch the dist.
- **A token on curl's command line, or in a header file:** the command line is visible to
  every process of the user; a file, even 0600 and removed, is a copy on disk.
- **Setting the partition list at install:** it asks for the keychain's password, and ADR 0212
  has not yet seen macOS ask without it.
