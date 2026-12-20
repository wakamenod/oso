# 0320. The updater keeps a bundle a host runs from

- Status: Accepted (the author, 2026-12-15, through the orchestrator); built;
  "`just install`, as amended" (2026-12-19)
- Date: 2026-12-15

## Context

A native session's host runs from the bundle of the oso that started it
([ADR 0312](0312-a-host-per-native-session-that-outlives-oso.md)), and a later oso attaches it
only once each proves the other by the code the system names for its process. "P2's
certificate half, as measured" found that this holds across dists while the host's executable
is on disk, also renamed, and fails once the file is gone: the system then names no code for
the process, and the host is "unverified" and never attached again. The author chose that the
updater keep the bundle while a host from it runs, and discard it once none does.

The updater ([ADR 0212](0212-a-dist-updates-itself.md), and B7b's CEF installs of
[ADR 0206](0206-a-browser-in-a-pane-through-cef.md)) does not remove the bundle an update replaces at once.
The swap at `oso-restart` leaves it at `oso.app.new`, for one rollback. It removes it at three
later points, and each left a host from it unattachable:

- **The next install:** staging removes `oso.app.new` (`install::clear_new`) to put the new
  build there. A host started from N is lost when N+2 is staged.
- **The start after a rollback:** in the note's state `discard`, the start removes
  `oso.app.new`, the build rolled back from, and with it the hosts started during its trial.
- **`dist-install.sh`** ([ADR 0270](0270-a-dist-s-first-install-in-one-command.md)) replaces an
  older dist once no oso runs from it. Hosts are another executable, so it did not see them.

## Decision

### What is kept, and where

- Where the updater would remove `oso.app.new`, at the next install or at the start after a
  rollback, and a process runs from it, it moves the bundle to
  `browser/kept/<label>-<random>/oso.app` in the state directory instead. Each directory is
  made `0700`. `<label>` says what the bundle holds: `dist-N`, `cef-<version>`, or `oso`.
  `<random>` is 16 hex digits, so that several updates in a row never collide.
- The move is a rename. Staging already needs `oso.app.new` on the state directory's volume
  (ADR 0212, "Installing, trying and rolling back"), and a rename keeps the running processes'
  files, as round B measured.
- `oso.app.new` stays the one rollback slot, as ADR 0212 says, and is free for the next
  install. A bundle no process runs from is removed, as before.
- Nothing is run, opened, signed or trusted from `browser/kept/`. No host or oso starts from
  it: hosts start from the bundle beside the oso that starts them.

### How the updater knows a process runs from it

- **The process table, read only:**
  - `oso_platform::process::running_from(dir)` (macOS) lists the system's processes
    (`proc_listallpids`) and asks each for its program's path (`proc_pidpath`).
  - It is true if any program lies inside `dir`, both resolved. The path follows a rename, so
    a bundle moved aside is still the one its processes run from.
  - A process that ended meanwhile, or that the system does not name, is passed over. It
    signals nothing and connects to nothing.
- **What it covers:** the condition under which a removal breaks the lookup. It covers hosts of
  every state and runtime directory, and an oso or CEF helper opened from the bundle by hand.
- **An error counts as in use:** the bundle is kept.
- **Not chosen:**
  - The hosts' sockets in the runtime directory, or their look and proof: they see only this
    runtime directory's hosts, and connect to each.
  - The state directory's records: they miss another state directory's hosts.

### Who removes it, and when

- Under the note's lock (`browser/install.lock`), so that no install moves a bundle in
  meanwhile, each entry of `browser/kept/` that no process runs from is removed, links not
  followed.
- **At each start,** in `update::startup`, on the loader's or the updater's thread. `*Messages*`
  says what was removed, and what stays and where, while a host of that build runs.
- **At each daily check,** in `update::check`, on the updater's thread, so that an oso that runs
  for days frees the disk. The log says what was removed.
- **Not when a host ends:** oso does not see every host end, such as another state directory's,
  or one that ends while no oso runs.
- **If no oso runs:** nothing is removed until the next start. An orphaned host ends within its
  orphan timeout, at most 30 min (ADR 0312, section 5), so the bundle is unused by then, but
  stays on disk.

### When it cannot be moved

- **At the next install:** the install says so and stops. `oso.app.new` and the note stay as
  they were.
- **At the start after a rollback:** the start says so in `*Messages*`. The note stays, so the
  next start tries again.

### Disk

- A dist's bundle is about 400 MB. Each update during which a host of the build before still
  runs keeps one more, until the hosts of that build end.
- There is no cap (the author's choice). A cap would either refuse installs or remove a bundle
  in use.

### `dist-install.sh`

- Step 4 also refuses while a session's host runs from the dist it would replace
  (`pgrep -f` on `Contents/MacOS/oso-session-host`). The refusal says to end the session in oso,
  or to wait until the host ends by itself.

### Public items

- `oso_platform::process::running_from`, on macOS. `oso-browser`'s public items are unchanged:
  the moves and the sweep sit inside `update::startup`, `update::check` and the stagings.

## `just install`, as amended

Amended on 2026-12-19, the author's choice, after an install left four sessions' hosts that the
new oso could neither attach nor stop.

- **What was found.** `just install`, and so `just install-devid`, renamed the new
  `oso-session-host` over the old one. A host that ran kept running the old code, but the file at
  its path now held other code, and the system's check of the running process failed
  (`errSecCSStaticCodeChanged`). A restart and a crash are alike in this: what matters is whether
  an install came between. An install whose host has the same code does no harm, so many installs
  go unnoticed. Measured once each with release hosts signed ad hoc, whose proof was asked about
  the path the host's file had by then:

  | The host's file | oso's proof |
  |---|---|
  | as it was | holds |
  | replaced, same code | holds |
  | replaced, other code | fails |
  | replaced, then the old bytes put back | holds |
  | removed | fails (`ENOENT`) |
  | renamed aside, another put in its place | holds |

- **Now.** `packaging/macos/kept-host.sh` applies this ADR's rule to the one file that needs it.
  The install first renames the app's session host to
  `browser/kept/oso-<random>/oso.app/Contents/MacOS/oso-session-host` in the state directory,
  then puts the new one in place, and at its end removes the old one if no process runs from it.
  It is renamed in any case, as a session may start from it while the install looks. Each install
  keeps the file it replaces, so hosts of several builds each keep their own. The check itself is
  unchanged.
- **In use** is what `lsof` says of the file, not of its path: a host kept by an earlier install
  still shows the app's path as its command. An error counts as in use.
- **Who removes it.** The install, once it is done, removes each host kept so that no process
  runs from. The updater's sweep does too, as the entry has the form it knows. The install leaves
  every entry that holds a whole bundle to the updater.
- **When a file in use cannot be kept** (the state directory is on another volume, a directory
  cannot be made, a rename fails), the install stops with nothing replaced, and says to end the
  native sessions first. It looks before the build too. There is no way to force it: a quit ends
  every session, and the install then goes through.
- **Only the host's file is kept,** not the bundle: 0.7 MB, not 400. The host is signed on its
  own and is proven by that file. The view helper is not kept: no one proves it, and it ends with
  its oso.
- **What this does not cover.** Such a host is left as before, until its orphan timeout:
  - an oso signed ad hoc, which proves a host by its path, so one moved aside fails;
  - an install signed with another certificate than the host's;
  - a dev build, whose host `cargo` writes over, and any other way the file goes, such as by hand;
  - another user's hosts, which `lsof` does not see.

  At an `oso-restart`, the new oso looks at the hosts before the old one lets them go, and a
  session whose host it could not attach is ended and resumed ([ADR
  0312](0312-a-host-per-native-session-that-outlives-oso.md), "The hosts looked at before a
  restart, as amended"). It does not help after a crash.
- **Not measured yet:** a host signed with a Developer ID whose file alone is renamed aside.
  Round B of ADR 0312 measured the whole bundle renamed.
- `kept-host-test.sh` covers this with real processes, and the failures with stand-ins.

## Changes to accepted ADRs

- **[ADR 0212](0212-a-dist-updates-itself.md), "Installing, trying and rolling back":** "The
  build before is `oso.app.new` beside it until the next install" holds. The next install, or
  the start after a rollback, now moves it into `browser/kept/` while a process runs from it,
  instead of removing it, and removes it later, as above.
- **ADR 0212, "Where the code goes":** `oso_platform::process::running_from`. The moves and the
  sweep are in `oso_browser::update`'s new `aside` module.
- **[ADR 0312](0312-a-host-per-native-session-that-outlives-oso.md), "P2's certificate half, as
  measured":** the direction recorded there, "it is not built yet", is built here.
- **[ADR 0270](0270-a-dist-s-first-install-in-one-command.md), step 4:** an older dist must also
  have no session's host running from it.

## Consequences

- A host started from a bundle that an update replaces stays attachable for its life: across
  the next install, a rollback, and a later oso's start.
- Unit tests cover:
  - `running_from` with this process, with a spawned copy of a program before and after it
    ends and after its directory is renamed, and with an empty directory;
  - the moves, a move that fails, several in a row, and the sweep, including a half-made entry
    and a link, with a stand-in for the process table;
  - the next install's staging and the start after a rollback, each with a real process
    started from inside `oso.app.new`.
- `dist-install-test.sh` covers the refusal with a host running.
- No e2e flow covers it: a flow cannot make a dist.
- **A process renamed while it starts may be ended.** Measured while building this (macOS,
  2026-12-15): a program whose directory is renamed within about 5 ms of its start was ended
  with `SIGKILL` 27 times in 30; renamed 50 ms after, once in 30; 200 ms or 1 s after, never.
  A session's host that has run for a while is not affected, as round B found. The bundles
  this ADR moves are `oso.app.new`, the build before, and a host starts from the bundle beside
  the oso that starts it, `oso.app`. Only an oso opened by hand from `oso.app.new` that starts
  a host in the very moment an install moves that bundle could lose it; that is left as is.
  The tests start their process and wait until it says it runs before they rename.
- **A copy of a system program, such as `/bin/sleep`, is ended as it starts** outside the
  system's folders, so the tests run a copy of their own test binary.
- **Not measured yet:** an update made by the updater itself, which needs the person's token
  in the keychain.

## Alternatives considered

- **Beside the app, as `~/Applications/oso.app.kept-N`:** clutter where the person keeps their
  apps, and easy to remove by hand.
- **Leaving it at `oso.app.new` and refusing the next install while it is in use:** a host
  that lives long would hold updates back.
- **Hosts carrying a copy of their own executable:** not chosen in ADR 0312.
- **A cap on what is kept:** see "Disk".
