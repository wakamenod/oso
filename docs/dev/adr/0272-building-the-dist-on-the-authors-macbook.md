# 0272. Building the dist on the author's MacBook

- Status: Accepted (the author, 2026-12-11, through the orchestrator); built
- Date: 2026-12-11

## Context

[ADR 0210](0210-building-the-distribution-on-the-mac-mini.md) builds a dist on the Mac mini, as
a standard macOS user, `dist`, that alone holds the Developer ID key and the notary profile and
runs one forced command over ssh. The Mac mini is slow. The author decided (2026-12-11):

- Dists are built on the author's own MacBook, the Mac this ADR was drafted on. It is also the
  CEF build Mac ([ADR 0267](0267-a-nightly-self-built-cef-and-a-one-command-release.md)) and
  the Mac where agent sessions run code as the author's user.
- With 0210's isolation: a standard user `dist`; the signing key and the notary profile only
  in its login keychain; the author's own user never holds them.
- The author keeps typing `just dist-release` as their normal user, with no logout. The build is
  reached as now: ssh with a forced command, to `dist@` this Mac.
- The author does the admin setup once by hand: creating the user, installing the command and
  its files as root, and importing the key at the console through fast user switching.

What macOS gives such a Mac:

- Apple's sshd, when Remote Login is on, runs from launchd in inetd mode (`com.openssh.sshd`,
  `sshd -i` per connection) on a socket launchd opens on every address, advertised over
  Bonjour. So `ListenAddress` in `sshd_config.d` changes nothing: sshd does not open the socket.
- The author's user is an admin. macOS makes homes mode 750, group `staff`, and every standard
  user is in `staff`: `dist` could read what a home lets the group read.
- Homebrew's prefix belongs to the user who installed it. `dist-setup.sh`'s check, that a
  tool's owner alone can write it and the owner is not `dist`, passes it.
- `/Applications` is `root:admin` 775, so an admin can rename what is in it without `sudo`, an
  Xcode there included. `xcode-select` may name such an Xcode, and `/usr/bin`'s `git`, `clang`,
  `notarytool` and `stapler` are shims that run the tool it names, unless `DEVELOPER_DIR` names
  another. The Command Line Tools, in `/Library/Developer/CommandLineTools`, are root-owned from
  `/` down and hold all of them.
- `sudo` keeps the caller's `HOME`, so a tool run as root reads the caller's dot files
  (`~/.gitconfig`) unless told not to.
- The CEF build tree, the author's, takes some 170 GB (ADR 0267).

## Decision

### 1. The transport: an sshd of its own, on the loopback address only

Remote Login stays off. A root-owned LaunchDaemon,
`/Library/LaunchDaemons/io.github.wakamenod.oso.dist-sshd.plist`, has launchd listen on
`127.0.0.1`, TCP port 2222 (a setup option), with no Bonjour. For each connection it runs Apple's
own `/usr/sbin/sshd -i -f /usr/local/etc/oso-dist/sshd_config`, as Remote Login runs it.

That file is the whole configuration. It includes no system file but Apple's choice of
algorithms, so neither a macOS update nor a change to Remote Login alters it. Root owns it
(`packaging/macos/dist-sshd_config`, with the user's name for `dist`):

```text
HostKey /usr/local/etc/oso-dist/ssh_host_ed25519_key
Include /etc/ssh/crypto.conf
UsePAM yes
AuthenticationMethods publickey
PubkeyAuthentication yes
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin no
AllowUsers dist@127.0.0.1
AuthorizedKeysFile /usr/local/etc/oso-dist/authorized_keys
ForceCommand /usr/local/libexec/oso-dist/dist-build
DisableForwarding yes
AllowAgentForwarding no
AllowTcpForwarding no
AllowStreamLocalForwarding no
X11Forwarding no
PermitTunnel no
PermitUserRC no
PermitUserEnvironment no
MaxAuthTries 2
LoginGraceTime 20
```

- **Never on the network:** the socket is bound to `127.0.0.1`, so no other machine reaches it
  on any network the laptop joins, and nothing advertises it. `AllowUsers dist@127.0.0.1` would
  refuse anyone else even if it were.
- **Its own host key**, root's, mode 600. The author's ssh configuration pins it, so a program
  that took the port while the daemon was not loaded cannot pose as the build and read the
  keychain password typed into it. The setup prints the lines for `~/.ssh/config`:

  ```text
  Host oso-dist
      HostName 127.0.0.1
      Port 2222
      User dist
      IdentityFile ~/.ssh/LOGIN_KEY
      IdentitiesOnly yes
      HostKeyAlias oso-dist
      UserKnownHostsFile ~/.ssh/known_hosts.oso-dist
      StrictHostKeyChecking yes
  ```

  and `dist.env` gets `OSO_DIST_HOST=dist@oso-dist`. The scripts call `ssh "$host"` as now.
- `UsePAM yes` as Apple's own settings have it (`100-macos.conf`), so the session `dist` gets is
  the one the Mac mini's builds unlock the keychain in. If Apple's sshd checks the
  `com.apple.access_ssh` group and that group exists, the setup adds `dist` to it.
- `dist-build.sh` is unchanged in what it takes: the tag from `SSH_ORIGINAL_COMMAND`, a
  terminal for the keychain password, `get dist-N` for the zip.

### 2. Nothing the author's user can write reaches the build

0210's rule is that nothing `dist` runs can be changed by anyone but root. On a Mac where the
author's admin user runs agents, four things break it, and each is closed:

- **The build's tools.** `just`, `minisign` and `zig` are installed by the setup into
  `/usr/local/oso-dist/tools`, root-owned. Each comes from its upstream release and is checked
  against a SHA-256 in a new `packaging/macos/dist-tools.lock`, never copied from Homebrew. As
  with rustup-init, a first SHA-256 comes from the same server over HTTPS. The build's `PATH`
  becomes the toolchain's and the tools' folders, then `/usr/bin:/bin:/usr/sbin:/sbin`.
  `/opt/homebrew/bin` and `/usr/local/bin` are dropped. `root_only` checks the tools' folders.
- **The developer tools.** The build sets `DEVELOPER_DIR=/Library/Developer/CommandLineTools`
  and checks that root alone can write it and each folder above it. Xcode in `/Applications` is
  not used: the author's user can rename what `/Applications` holds.
- **Homes.** The author's home becomes mode 700, as 0210 has every home on the build Mac, so a
  build's code cannot read the author's checkouts, `dist.env` or `~/cef-build`. The setup checks
  every home in `/Users` but `Shared`.
- **The setup itself.** `sudo dist-setup.sh` run from the author's checkout would run, as root,
  files an agent can change. It now refuses a clone that anyone but root can write, and sets
  its own `PATH`, as `sudo` keeps the caller's. The steps clone into a new root-owned folder
  (below).

### 3. The key, the profile and the passwords

- **A new Developer ID Application certificate, its key made in `dist`'s home.**
  `dist-keychain-setup csr`, at the console, makes an RSA 2048 key and a certificate request
  (`/usr/bin/openssl`). The author uploads the request in the Apple Developer site and brings
  back the `.cer`. `dist-keychain-setup finish` imports the pair with only `/usr/bin/codesign`
  allowed and sets the partition list, as 0210 says, then deletes the key file. The private key
  never crosses the author's account or a disk; only the request and the certificate, both
  public, pass through `/Users/Shared`. The updater trusts oso's team, not one certificate
  (ADR 0212), so dists signed with the new certificate update the work Mac. It needs the
  team's Account Holder, and a team holds at most five such certificates.
- **A new App Store Connect API key, Developer role,** for the notary profile. Its `.p8` is
  downloaded in the author's browser, so it passes through the author's account: it can
  notarize, never sign. `finish` stores the profile and deletes its own copy; the author
  removes the files in `/Users/Shared`, which only their owner can delete.
- **The keychain's password is not `dist`'s login password.** `finish` sets the keychain's own
  (`security set-keychain-password`). The keychain password is typed into the author's terminal
  at every build; were it the login password, `su dist` with it would give anyone in the
  author's account a shell as `dist`. The login password is long, random, kept by the author,
  and typed only at the console. At the next console login macOS offers to update the
  keychain's password; the author declines.
- The keychain locks after 10 minutes and on sleep, as now. `/Users/dist` is kept out of Time
  Machine (`tmutil addexclusion`), so no backup disk holds the keychain; the key can be made
  again.

### 4. `just dist-release` when the build is on this Mac

- **Step 2, the self-built CEF:** no `OSO_DIST_ADMIN`, `scp` or `ssh`. It reads the installed
  copy's SHA-256 (the folder is 755, its files 644) and, when it differs or is missing, runs
  one `/usr/bin/sudo -k /bin/bash -c SCRIPT` with checked arguments. The author types their own
  password there. As root, the script copies the tarball from `OSO_CEF_TARBALLS` into a new
  root-only folder, checks the copy's size and SHA-256 (so a change to the author's file after
  the first check is caught), installs it into `/usr/local/oso-dist/cef`, checks it again,
  removes tarballs the commit's list no longer names, and removes the folder. `-k` asks every
  time and leaves no `sudo` ticket on that terminal for the rest of the release.
- **Step 4, the build:** `caffeinate -i -s ssh -t "$host" dist-N`, so the Mac does not sleep on
  power during a build. Sleep would lock the keychain and fail the build.
- **Step 5, the publish:** unchanged. `dist-publish` takes the zip with `ssh oso-dist get
  dist-N` and checks it again, as the author's user.
- `OSO_DIST_ADMIN` leaves `dist.env`'s keys. A file that still sets it stops the command with
  "OSO_DIST_ADMIN is no longer used (ADR 0272): remove the line".
- The scripts' words "the Mac mini" become "the dist user" or "this Mac".

### 5. The Mac mini is retired after the first dist built here

The Mac mini's setup stays as it is until a dist built on this Mac is published and the work Mac
has updated to it. Until then, the fallback is `just dist-release` run from a checkout at the
commit before this change, with the old `dist.env`. Then the author removes it as
dist-build.md's "Removing it" says, and revokes its API key in App Store Connect. Its
certificate is not revoked unless it may have been copied, as now.

It is not kept as a standing fallback. That would keep a second copy of the signing key, and a
second set of root-owned toolchain, tools and CEF tarballs to keep in step, on a Mac the author
found too slow to use.

The setup writes `dist`'s `~/oso-dist/last-build` from the N the author gives
(`dists.txt`'s last), so this Mac never builds a tag the Mac mini built.

### 6. Disk and time

- **Per build,** in the work directory and gone with it: the crates fetched again, libghostty-vt's
  tarballs, the CEF tarball and its framework, and a `--release` build with fat LTO, about as
  large as a checkout's own `target/release`: a few GB while it runs. Kept: each dist's
  zip in `~dist/oso-dist/out` (under the publish limit, 600 MiB), which an admin removes when it
  is old.
- **Once:** the Rust toolchain in `/usr/local/oso-dist` (a minimal profile with its components)
  and the tools (Zig is the largest).
- **Time:** the oso build alone. CEF is prebuilt: the CDN's, or the self-built tarball. Every
  crate is compiled from scratch each time (0210, nothing shared), on a faster Mac than the
  Mac mini. Notarization takes Apple's time, as before. The first build's log
  in `target/dist-release/` gives the number.
- The nightly CEF job (02:00, skipped while the Mac is in use) and agents' builds share the CPU.
  A dist built alongside them is slower, not different.

### 7. What holds, and what is new, on a Mac where the author's admin user runs agents

What holds:

- `dist`'s home is 700 and its keychain is locked whenever no build runs. No other user's
  process can read `dist`'s files, use its keychain or attach to its processes:
  `task_for_pid` needs the same user or root.
- After decision 2, everything `dist` runs is root's. Without root, the author's user cannot
  change what is built or signed, only which signed tag is asked for, and a tag needs the
  author's signing key, which asks for a touch or a passphrase each time (ADR 0267). That user
  does choose the commit put to the author for signing: `just dist-release` runs from the
  author's checkout and takes its `origin/main`, and the author sees a SHA. This is as before
  (0267), and an edit to the script itself would gain root at its next `sudo -k`, as a captured
  password would.

What is new or larger:

- **Root is one step from the agents.** The author's user is an admin. Code running as that
  user that learns the author's password, typed at `sudo` in a terminal of that account (step 2
  above, or the setup), gets root. So does a macOS local privilege escalation bug. Root can read
  the keychain file, wait for a build to unlock it, or replace `dist-build`. Before, this took
  the Mac mini's admin password. 0267 already had that password typed on this Mac
  (`OSO_DIST_ADMIN`'s `ssh -t`), so for typed passwords the exposure is the same. What is new is
  that a local privilege escalation alone is enough, with no password and no second machine.
- **Typed passwords** (`sudo`, the keychain) are seen by anything that controls the author's
  terminal, shell or `PATH`, as 0267 decision 7 says. Decision 3 keeps the keychain password
  from opening a shell as `dist`.
- **Same-machine leftovers:** `/tmp` and `/Users/Shared` are shared. The build keeps `TMPDIR`
  in its work directory. The setup's files in `/Users/Shared` are public ones.
- **The Mac travels:** it can be stolen, and it sleeps more. FileVault stays on, and the
  keychain locks on sleep.
- **The second check of a dist** (ADR 0211) now runs on the Mac that built it, as another user.
  It still catches a zip changed between build and publish, or a build that says one thing and
  writes another. It cannot catch this Mac being compromised.

Making the author's daily user a standard user, with a separate admin, was weighed. It would
put `sudo` out of the agents' reach without a second password. But every release that installs a
CEF tarball would need that admin's password typed into the same terminal, so it buys little.
It is not taken now.

## Changes to accepted ADRs

- **0210:** the build Mac is the author's MacBook, not the Mac mini. Its "What `dist` runs, and
  who can change it" holds, with decision 1's sshd in place of Remote Login and decision 2's
  additions: root-owned tools, the Command Line Tools as the developer directory, every home
  700, and the setup only from a root-owned clone. The `ci` user and `e2e-remote` do not run
  on this Mac.
- **0211**, "Who publishes": the zip comes from the `dist` user on the same Mac, over the
  loopback sshd. "Apart from the Mac that made it" becomes "as another user than the one that
  made it" (decision 7).
- **0266** decision 3: the tarball reaches `/usr/local/oso-dist/cef` by a local `sudo install`,
  not ssh. Its rejection of building CEF on the dist build Mac still holds: `dist` never builds
  CEF, and the CEF build stays in the author's account (later its own user, per 0267).
- **0267** decision 5, step 2: as decision 4 here. `OSO_DIST_ADMIN` goes. Decision 7's "They
  protect the dist build Mac against everyone else, not against a compromised CEF build Mac":
  they are the same Mac now. See decision 7 here.
- **0205**, the CI section's "on the author's Mac mini, which alone holds the key": on the
  author's MacBook, in the `dist` user.

## Consequences

- A dist needs no second Mac awake, and builds on the faster machine.
- The signing key is new and lives in one keychain on one Mac. Once the Mac mini is retired,
  no other copy exists.
- The setup adds a LaunchDaemon, an sshd configuration, a host key and a tools lock. Each new
  `just`, `minisign` or Zig version the build needs is an admin step, as a new Rust pin is.
- The author's home becomes 700. Anything that relied on other users reading it stops working.
- The risk listed in decision 7: a local privilege escalation on this Mac reaches the key with
  no password.

## Alternatives considered

- **Remote Login on, restricted in `sshd_config.d`:** `ListenAddress` has no effect on macOS's
  launchd-run sshd. `AllowUsers dist@127.0.0.1` would refuse every other login, but sshd would
  still answer on every network the laptop joins, with its pre-authentication code, advertised
  over Bonjour. The author's own logins to this Mac would stop too.
- **Remote Login with a `pf` rule that drops port 22 except on `lo0`:** `/etc/pf.conf` is a
  system file macOS updates may rewrite, and Remote Login stays advertised.
- **`sudo -u dist` through a sudoers rule:** no listener at all. But the build would run in
  the author's login session, on the author's terminal, and in their audit session, where how
  the keychain behaves is untested. The forced command would become a glob in sudoers. 0210
  rejected it for the Mac mini.
- **A root daemon on a Unix socket that starts the build as `dist`:** new code doing what sshd
  already does: authentication, a terminal, a forced command.
- **The Mac mini kept as a standing fallback:** decision 5.
- **Moving the existing `.p12` from the Mac mini:** the tooling exists, but the key would cross
  a drive or the author's account as a file, protected by its export password alone.
- **Building as the author's user with the key in a separate keychain:** the author's decision
  excludes it: the user agents run as never holds the key.
- **Tools from Homebrew, with Homebrew moved to a root-owned prefix:** it changes the author's
  daily tooling for three binaries.

## As built (2026-12-11)

Built on the branch that holds this ADR, from its plan below. What the build adds to the
decisions, and what it found:

- **Remote Login is kept from `dist` too:** `/etc/ssh/sshd_config.d/oso-dist.conf` now holds
  `DenyUsers dist`, so if Remote Login is ever turned on, the system's sshd cannot let `dist` in
  with keys from its own home and no forced command. When `com.apple.access_ssh` exists (Remote
  Login limited to some users, the admins by default), the setup adds `dist` to it for the
  build's sshd; the denial keeps that from reaching Remote Login.
- **The tools' pins are stronger than decision 2 said:** Zig 0.17.1's tarball was checked
  against its minisign signature with Zig's key and against ziglang.org's index, and minisign
  0.12's zip against its author's signature. Only just 1.52.0's SHA-256 came from the same
  server as the file. Each key and source is in `dist-tools.lock`'s header.
- **`--last N` is needed the first time,** so the setup cannot leave `last-build` at 0. It is
  written as `dist` (`sudo -u`), so a link in that home cannot lead root elsewhere.
- **`dist-keychain-setup csr` and `finish`:** the key is made by `/usr/bin/openssl` in
  `~/oso-dist-key` (700). `finish` checks that the certificate is a Developer ID Application
  one for that key (`check cert`), joins them in a `.p12` whose password guards nothing (the
  file lives a moment in that folder), imports it for codesign alone, and removes the folder.
  The `.p8` stays in `/Users/Shared` for the author to remove, as only its owner can.
- **The setup** shows both keys' fingerprints, for the signing key to be compared with
  GitHub's settings, since the `.pub` files come from the author's user. It installs the
  daemon last and loads it again when its file changed. It checks `sshd -T` for the build's
  sshd, the system's denial, the daemon, and the tools and toolchain run as `dist`.
- **Tests:** `dist-setup-test.sh` checks `dist-sshd_config` as this Mac's `sshd -T` reads it,
  with a host key made there; the plist as `plutil` reads it (127.0.0.1:2222, no Bonjour); the
  tools lock and broken ones; `root-tree`, `homes`, `port`, `last` and `cert`.
  `dist-build-test.sh` checks `root-tree` (a link is refused), the build's `PATH` and
  `DEVELOPER_DIR`. `dist-release-test.sh` runs a copy of the script whose CEF folder is
  temporary and whose `sudo` is a stand-in, never `/usr/bin/sudo`. It checks one `sudo -k` per
  install, root installing its own checked copy, no other ssh, `caffeinate -i -s`, a refused
  `sudo` building nothing, and `OSO_DIST_ADMIN` in `dist.env` refused with its reason.
- **After a security review** of the change, before it was committed:
  - Root's git and `dist`'s `notarytool` come from the Command Line Tools by path, with
    `DEVELOPER_DIR` set, never through `xcode-select`: an Xcode the author's user can replace
    would otherwise run as root during the setup, or as `dist` while the new key is on disk.
  - As root, the setup sets `HOME=/var/root` and `TMPDIR=/private/tmp`, runs git with no hook
    and no fsmonitor, and refuses a clone whose `.git/config` holds a key that runs a command or
    reads a file (`check git-config`). dist-build.md's clone uses the Command Line Tools' git
    with `env -i`, so `sudo` does not hand it the author's `~/.gitconfig`.
  - Before it writes or runs anything, the setup checks that each folder it installs into, if
    there, is root's alone with all in it and every folder above, so a `rustup` or a tool
    planted in a `/usr/local` the author's user can write never runs as root. It checks again
    at the end, and the build checks `/usr/local`, `/usr/local/libexec` and `/usr/local/etc`.
  - `clean-home` moves only what `dist` owns, with no hard link (which could be a second name
    of a file of root's, handed to the admin by a `chown`), and changes the owner of nothing
    else (`check movable`).
  - Archives are unpacked with no owner or mode of their own and made root's before they are
    moved into place. `dist`'s home is kept out of Time Machine by the setup, before any key is
    made there. `finish` removes the key's file right after the import.
  - The CEF tarball reaches root on its standard input, opened as the author, so root opens no
    path the author's user can change. `csr` makes its request file anew (`set -C`), and
    `clean-home` moves files through a folder of root's, the last move made as the admin.
    Printed commands name the root-owned clone, never the author's checkout.
- **After the first dist built here** (dist-4, the author, 2026-12-11, through the
  orchestrator):
  - `tmutil addexclusion -p` needs Full Disk Access for the terminal. Without it the setup
    makes the sticky exclusion, kept in the home's own attributes, and warns if that fails
    too.
  - The publish's ssh asked for the login key's passphrase some minutes in, unwatched, and
    the build's sshd closed the connection (`LoginGraceTime`). So `just dist-release` now
    asks everything near the start: it drops 0267 decision 5's `Go on? [y/N]` for the line
    that names N and the commit, checks the signing key before anything is done, and puts
    the login key into ssh-agent for an hour (`ssh-add -t`), taking it out on every exit. The
    signing key stays out of the agent (0267's rule).
  - The first setup used one key to log in and to sign. The author decided (2026-12-11,
    through the orchestrator) to split them: a login key of its own, with no passphrase,
    which `authorized_keys` limits to `restrict,pty,from="127.0.0.1"` on top of the forced
    command, `AllowUsers dist@127.0.0.1` and the loopback socket. It can start the build of a
    tag the author signed, which still waits for the keychain password, or take a finished
    zip; code running as the author could read it, as it could any key of that user, and do
    no more. `just dist-release` refuses a login key that is the signing key, naming the
    switch in dist-build.md ("The login key"), and signs the tag before the `sudo` and the
    build, so a normal release asks for two things at its start: the signing key's touch or
    passphrase and the keychain password, with `sudo` between them only for a new CEF. A
    login key with a passphrase still works: it goes into ssh-agent for the run.
- **The keychain held for the build (2026-12-14):** dist-6 failed at its first `codesign` with
  `errSecInternalComponent`. The keychain, unlocked at the build's start, locked itself after
  its 10 minutes without use while the compile took 16 minutes on a Mac loaded with other
  builds (dist-4 and dist-5 took 5 to 8). `dist-build.sh` now sets it to lock after 2 hours
  without use, and on sleep, right after the unlock, and puts the 10 minutes back before each
  lock, its EXIT trap's too. The password is still asked at the start; compiling before
  asking would ask minutes in. A build killed before its trap leaves the 2 hours until the
  next build sets them back; the next build's lock at its start still holds.
- **Not tried, as the author runs every admin step:** the setup as root, the daemon under
  launchd, Apple's sshd with `UsePAM` from this plist, the keychain steps, and a build with the
  Command Line Tools alone.

## Implementation plan (after acceptance)

1. `dist-build.sh`: `PATH` with the tools' folder, no Homebrew; `DEVELOPER_DIR` and its
   `root_only` checks; comments. `dist-build-test.sh` gains the checks it can run without root.
2. `packaging/macos/dist-tools.lock` and `dist-setup.sh`: install the tools from it; the
   LaunchDaemon, `sshd_config` and host key in place of `sshd_config.d`; check homes, the
   Command Line Tools, a root-owned clone and its own `PATH`; `--port`, `--last N`; print the
   ssh lines; drop the Remote Login and `ci` text. `dist-setup-test.sh` covers the new checks.
3. `dist-keychain-setup.sh`: `csr` and `finish`, with the keychain password apart; the `.p12`
   path stays for a re-import.
4. `dist-release.sh`: decision 4 (local `sudo -k` install, `caffeinate`), `OSO_DIST_ADMIN`
   gone from `dist-env.sh`; the tests' fakes for `sudo` and `caffeinate`.
5. `dist-publish.sh`, the Justfile's `dist-*` comments: wording.
6. `docs/dev/dist-build.md` rewritten for this Mac with the steps below. `security.md`'s dist
   paragraph and `ci-runner.md`'s note about dists updated.
7. 0205, 0210, 0211, 0266 and 0267 status lines: "amended by 0272".

The steps dist-build.md will give, for the author, once:

```sh
chmod 700 ~
rgit() { sudo /usr/bin/env -i PATH=/usr/bin:/bin HOME=/var/root GIT_CONFIG_NOSYSTEM=1 \
    /Library/Developer/CommandLineTools/usr/bin/git -c core.hooksPath=/dev/null \
    -c core.fsmonitor=false "$@"; }
d=$(sudo mktemp -d /tmp/oso-dist-setup.XXXXXX)
rgit clone -q https://github.com/wakamenod/oso.git "$d/oso"
rgit -C "$d/oso" checkout -q COMMIT                        # the commit you reviewed
sudo "$d/oso/packaging/macos/dist-setup.sh" --dry-run --signer-key ~/.ssh/SIGNING_KEY.pub \
    --login-key ~/.ssh/LOGIN_KEY.pub --last N              # N: dists.txt's last
sudo "$d/oso/packaging/macos/dist-setup.sh" --signer-key ~/.ssh/SIGNING_KEY.pub \
    --login-key ~/.ssh/LOGIN_KEY.pub --last N
# paste the printed Host block into ~/.ssh/config and the host key line into
# ~/.ssh/known_hosts.oso-dist; in dist.env: OSO_DIST_HOST=dist@oso-dist, no OSO_DIST_ADMIN
ssh oso-dist get dist-1 > /dev/null        # "error: no build dist-1 on this Mac": it answers
nc -z -w 2 "$(ipconfig getifaddr en0)" 2222 || echo "not on the network: good"
```

Then switch to `dist` at the console (fast user switching) and in Terminal run
`/usr/local/libexec/oso-dist/dist-keychain-setup csr`. Switch back. In the Apple Developer site,
make a Developer ID Application certificate from `/Users/Shared/oso-dist.csr`. In App Store
Connect, make a Developer-role API key. Then:

```sh
cp ~/Downloads/developerID_application.cer ~/Downloads/AuthKey_KEYID.p8 /Users/Shared/
chmod 644 /Users/Shared/developerID_application.cer /Users/Shared/AuthKey_KEYID.p8
```

Switch to `dist` again and run `/usr/local/libexec/oso-dist/dist-keychain-setup finish`. It asks
for the key ID, the issuer and the new keychain password. Log `dist` out, and back as yourself:

```sh
sudo "$d/oso/packaging/macos/dist-setup.sh" settings SHA1 PROFILE   # as finish printed it
sudo "$d/oso/packaging/macos/dist-setup.sh" clean-home
rm ~/Downloads/AuthKey_KEYID.p8 && sudo rm -rf "$d" /Users/Shared/oso-dist.csr \
    /Users/Shared/developerID_application.cer /Users/Shared/AuthKey_KEYID.p8
just dist-release
```
