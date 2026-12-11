# Building a dist on the Mac mini

A dist (`just dist`: oso with the browser, signed with the Developer ID, notarized and
stapled) is built on the Mac mini that hosts the CI runners, by a macOS user kept for it alone
([ADR 0210](adr/0210-building-the-distribution-on-the-mac-mini.md),
[ADR 0205](adr/0205-developer-id-signing-and-notarization.md)). That user alone holds the
Developer ID key and the notarytool profile. It builds only a `dist-N` tag that you signed, and
only when you ask it to over ssh.

This page sets it up, installs the Rust toolchain it builds with, makes a dist and publishes
it to a private repository of yours, where your work Mac reads it
([ADR 0211](adr/0211-publishing-a-dist.md)). You do all of it yourself; after a merge,
`just dist-release` runs steps 5 and 6 and the self-built CEF's copy in one command, on your
terminal. No step is run by CI or by an agent.

Placeholders: `dist` is the user's name; any other name works if you use it everywhere.
`HOST` is the Mac mini's name on your network. `PROFILE` is the name you give the notarytool
profile. `N` is the dist's number. `OWNER/DISTS` is the private repository dists are published
to. None of these, nor the identity, the Team ID or a token, go into the repository.

## What it needs

- The Mac mini, set up as in [ci-runner.md](ci-runner.md) step 1, with every home `chmod 700`.
- `just`, `minisign` and Zig 0.17 (the version `crates/oso-term/ghostty-vt.lock` names),
  installed by an admin in `/opt/homebrew/bin` or `/usr/local/bin`, where `dist` cannot change
  them.
- The Rust toolchain, installed by an admin in `/usr/local/oso-dist` (step 4).
- Remote Login on (System Settings → General → Sharing).
- On your own Mac: an ssh key to log in with, and an ssh key that signs your git tags. Keep
  them two keys: `just dist-release` signs only with a key that cannot sign without you (a
  security key, or an encrypted key that is not in ssh-agent), while the login key may sit in
  ssh-agent for the session. `gh`, logged in to your GitHub account, to publish.

## Steps 1 to 4 with two scripts

Steps 1, 2 and 4 are one script an admin runs from a clone of the repository, and step 3 one
that `dist` runs at the console. Each says what it will do and asks first; run again, it does
only what differs. The steps below say the same by hand.

1. On the Mac mini, as an admin, in a clone at the commit you reviewed (no changes, at
   `origin/main` or a `dist-N` tag you signed: the script shows which, and asks if neither),
   look first, then do it:

   ```sh
   sudo packaging/macos/dist-setup.sh --dry-run --signer-key SIGNING_KEY.pub --login-key LOGIN_KEY.pub
   sudo packaging/macos/dist-setup.sh --signer-key SIGNING_KEY.pub --login-key LOGIN_KEY.pub
   ```

   Copy the two `.pub` files from your own Mac first, or leave the options out and paste each
   key's line when asked; never a private key. It checks `just`, `minisign`, Zig and Remote
   Login and stops if one is missing, creates `dist` (`sysadminctl` asks for its password),
   installs the command and its files as root's, writes sshd's settings, installs the
   toolchain, and checks sshd and the toolchain. It ends with what it leaves to you, such as
   adding `dist` to Remote Login's "Allow access for".
2. Pause both runners, log `ci` out, log in as `dist` at the console, and run:

   ```sh
   /usr/local/libexec/oso-dist/dist-keychain-setup
   ```

   It asks for the `.p12`, the `.p8`, its key ID and issuer; `security` asks for the
   passwords. It ends with one line for an admin:
   `sudo packaging/macos/dist-setup.sh settings SHA1 PROFILE`, and asks whether to delete the
   `.p12` and the `.p8`.
3. Log `dist` out, log `ci` back in and start the runners; then, as the admin, type that line,
   and move away what apps left in `dist`'s home while it was logged in, which a build
   refuses (below): `sudo packaging/macos/dist-setup.sh clean-home --dry-run`, then without
   `--dry-run`.

## 1. Create the user (as an admin)

`dist-setup.sh` does this step (above).

```sh
sudo sysadminctl -addUser dist -fullName "oso dist" -password -
sudo chmod 700 /Users/dist
sudo dscl . -create /Users/dist UserShell /bin/sh
```

It is a standard user. Don't sign it into an Apple Account and don't give it an ssh private key
or a `gh` login. In Remote Login's "Allow access for", add `dist`.

`/bin/sh` reads no start files when it runs one command, so nothing in `dist`'s home changes
what sshd runs for it.

## 2. Install the command and its files (as an admin)

`dist-setup.sh` does this step (above), from the clone it runs in.

Take `packaging/macos/dist-build.sh` from a commit you have reviewed, and install it so that
only root can change it:

```sh
sudo install -d -o root -g wheel -m 755 /usr/local/libexec/oso-dist /usr/local/etc/oso-dist
sudo install -o root -g wheel -m 755 dist-build.sh /usr/local/libexec/oso-dist/dist-build
```

The tag's own copy is never what runs: install it again when it changes.

**The allowed signers:** the public half of your tag-signing key, for git's namespace. On your
own Mac, print the line:

```sh
printf 'you namespaces="git" %s\n' "$(cat ~/.ssh/SIGNING_KEY.pub)"
```

and on the Mac mini, put it in the file:

```sh
sudo tee /usr/local/etc/oso-dist/allowed_signers   # paste the line, then Ctrl-D
sudo chmod 644 /usr/local/etc/oso-dist/allowed_signers
```

**The login key:** the public half of the key you log in to `dist` with, restricted to a
terminal:

```sh
sudo tee /usr/local/etc/oso-dist/authorized_keys   # restrict,pty ssh-ed25519 AAAA... you
sudo chmod 644 /usr/local/etc/oso-dist/authorized_keys
```

**sshd:** `/etc/ssh/sshd_config.d/oso-dist.conf`, owned by root:

```text
Match User dist
    AuthorizedKeysFile /usr/local/etc/oso-dist/authorized_keys
    ForceCommand /usr/local/libexec/oso-dist/dist-build
    PasswordAuthentication no
    KbdInteractiveAuthentication no
    AllowAgentForwarding no
    AllowTcpForwarding no
    AllowStreamLocalForwarding no
    X11Forwarding no
    PermitTunnel no
    PermitUserRC no
```

Check that sshd reads it: `sudo sshd -T -C user=dist,host=localhost,addr=127.0.0.1` lists
`forcecommand /usr/local/libexec/oso-dist/dist-build` and
`authorizedkeysfile /usr/local/etc/oso-dist/authorized_keys`.

The settings file comes in step 3, once the identity's SHA-1 is known.

## 3. The key and the profile (as `dist`, at the console)

`dist-keychain-setup` does this step (above).

macOS makes a user's login keychain at its first login at the console, and the key's password
is typed here, so do this at the Mac mini itself. Use macOS's own Terminal there: other apps,
such as iTerm2 and what it starts, leave settings in `dist`'s home (`.config/iterm2`,
`.claude`), which the build refuses. After any login to `dist`'s desktop, step 3 or Screen
Sharing, log it out, and an admin moves those files away, never deleting them, into a new
`dist-home-<time>` folder in the admin's home:

```sh
sudo packaging/macos/dist-setup.sh clean-home --dry-run   # lists them
sudo packaging/macos/dist-setup.sh clean-home             # asks, then moves them
```

It refuses while `dist` is logged in to the desktop or a build runs. macOS's per-user
background processes (`cfprefsd`, `distnoted`, `trustd` and the like) stay after a logout, and
start for every ssh build too; with no desktop and no build, it lists them and asks to end them
first with `launchctl bootout user/UID`, `dist`'s numeric id. To do that by hand:
`sudo launchctl bootout user/$(id -u dist)`.


1. Pause both runners and log `ci` out (ci-runner.md, "Pausing them"), then log in as `dist`.
2. Bring the Developer ID Application certificate with its private key as a `.p12`
   (Keychain Access → Export on the Mac that holds it), by a way that leaves no other copy.
   Import it so that only codesign may use the key, and let codesign use it without a dialog:

   ```sh
   security import ~/DeveloperID.p12 -k ~/Library/Keychains/login.keychain-db -T /usr/bin/codesign
   security set-key-partition-list -S apple-tool:,apple:,codesign: -s ~/Library/Keychains/login.keychain-db
   rm ~/DeveloperID.p12
   ```

   The second command asks for the keychain's password, which is `dist`'s login password.

   If `security find-identity -v -p codesigning` then lists no valid identity, while
   `security find-identity -p codesigning` lists the Developer ID one, the keychain lacks
   Apple's intermediate certificate, "Developer ID Certification Authority" (G2), as a new user
   with no Xcode does. Fetch it from Apple, check it, and import it:

   ```sh
   curl --proto '=https' --tlsv1.2 -fsSO https://www.apple.com/certificateauthority/DeveloperIDG2CA.cer
   shasum -a 256 DeveloperIDG2CA.cer   # f16cd3c54c7f83cea4bf1a3e6a0819c8aaa8e4a1528fd144715f350643d2df3a
   security import DeveloperIDG2CA.cer -k ~/Library/Keychains/login.keychain-db
   ```

   `dist-keychain-setup` does this itself, with that SHA-256 written in it. The SHA-256 is of
   the file at that address on 2026-12-02, which is signed by Apple Root CA; the certificate
   is valid until 2031-09-17.
3. In App Store Connect → Users and Access → Integrations, make a team API key with the
   **Developer** role: it can notarize but cannot sign. Store it and delete the `.p8`:

   ```sh
   xcrun notarytool store-credentials PROFILE --key ~/AuthKey_KEYID.p8 --key-id KEYID --issuer ISSUER
   rm ~/AuthKey_KEYID.p8
   ```

4. Lock the keychain after 10 minutes and on sleep:

   ```sh
   security set-keychain-settings -l -u -t 600 ~/Library/Keychains/login.keychain-db
   ```

5. Read the identity's SHA-1: `security find-identity -v -p codesigning` lists one
   "Developer ID Application" line.
6. Log out, log `ci` back in at the console and start both runners again.

`dist` has no Rust of its own: don't install rustup in its home. A `~/.cargo` there stops
every build (below).

Then, as an admin, write the settings (no one else may write them):

```sh
sudo tee /usr/local/etc/oso-dist/settings <<'EOF'
identity SHA1_FROM_STEP_5
profile PROFILE
EOF
sudo chmod 644 /usr/local/etc/oso-dist/settings
```

The identity is upper-case hex, as `find-identity` prints it.

## 4. The Rust toolchain (as an admin)

`dist-setup.sh` does this step (above), and again when `rust-toolchain.toml` changes.

Builds use one toolchain that root owns, so no build can change it for the next one
(ADR 0210, "Nothing shared between builds"). rustup's home is `/usr/local/oso-dist/rustup`
and its proxies (`cargo`, `rustc`) are in `/usr/local/oso-dist/cargo/bin`.

1. Fetch rustup-init and check its checksum:

   ```sh
   mkdir -p ~/Downloads/rustup && cd ~/Downloads/rustup
   curl --proto '=https' --tlsv1.2 -sSfO https://static.rust-lang.org/rustup/dist/aarch64-apple-darwin/rustup-init
   curl --proto '=https' --tlsv1.2 -sSf https://static.rust-lang.org/rustup/dist/aarch64-apple-darwin/rustup-init.sha256 \
       | sed 's|  .*|  rustup-init|' | shasum -a 256 -c -
   chmod +x rustup-init
   ```

   The SHA-256 comes from the same server as rustup-init, over HTTPS, so it only catches a
   download that went wrong on the way; what vouches for rustup-init is that server, and
   HTTPS's check that it is that server. `dist-setup.sh` checks it the same way.

2. Install rustup there, with no toolchain and without touching any shell profile:

   ```sh
   sudo env RUSTUP_HOME=/usr/local/oso-dist/rustup CARGO_HOME=/usr/local/oso-dist/cargo \
       ./rustup-init -y --no-modify-path --default-toolchain none --profile minimal
   ```

3. Install the toolchain `rust-toolchain.toml` names, with its components, at the commit you
   will tag. With the file as it is now:

   ```sh
   sudo env RUSTUP_HOME=/usr/local/oso-dist/rustup CARGO_HOME=/usr/local/oso-dist/cargo \
       /usr/local/oso-dist/cargo/bin/rustup toolchain install CHANNEL --profile minimal \
       --component COMPONENTS
   ```

   `CHANNEL` is the file's `channel` and `COMPONENTS` its `components`, joined by commas
   (`clippy,rustfmt,rust-analyzer`).

4. Let no one but root write it, and check that `dist` can run it:

   ```sh
   sudo chown -R root:wheel /usr/local/oso-dist
   sudo chmod -R go-w /usr/local/oso-dist
   sudo -u dist /bin/sh -c 'cd / && RUSTUP_HOME=/usr/local/oso-dist/rustup /usr/local/oso-dist/cargo/bin/rustc +CHANNEL --version'
   ```

**When `rust-toolchain.toml` changes,** install the new channel as in the third step above,
run the fourth step's `chown` and `chmod` again, and remove the old one:

```sh
sudo env RUSTUP_HOME=/usr/local/oso-dist/rustup CARGO_HOME=/usr/local/oso-dist/cargo \
    /usr/local/oso-dist/cargo/bin/rustup toolchain uninstall OLD_CHANNEL
```

Until then, a build of a tag with the new pin stops: rustup cannot install the toolchain into
a home it cannot write.

**To install it all again,** for example after you ran something odd as root there:
`sudo rm -rf /usr/local/oso-dist` and do this section again.

## 5. Make a dist

On your own Mac, from your checkout, sign a tag for the commit, with a number above the last
dist's, and push it:

```sh
git tag -s -m dist-N dist-N COMMIT     # with gpg.format=ssh and your signing key
git push origin dist-N
ssh -t dist@HOST dist-N
```

The command takes the tag from GitHub, checks it (an annotated tag that names itself
`dist-N`, signed by a key in `allowed_signers`, N above the last build), checks out its commit
and runs `just ghostty-vt`. Then it asks for `dist`'s keychain password and runs `just dist`
with N as its build number (`OSO_DIST_NUMBER`, the app's `CFBundleVersion`, ADR 0212),
which takes a while: CEF, notarization and the zip. At the end it prints the commit, the zip's
path in `~/oso-dist/out/dist-N/` and its SHA-256. Whatever ends it, the keychain is locked and
the work directory goes.

Each build starts clean. Cargo's home, libghostty-vt's tarballs, Zig's caches and the
temporary files are made in the build's work directory and go with it. So every build fetches
its crates again, `just ghostty-vt` fetches and checks the tarballs again, and nothing one
build leaves is used by the next. The build refuses while `~/oso-dist`, `~`, `/Users` or `/`
holds a `.cargo`, as cargo would read its settings, and while `dist`'s home holds a dot file
other than `.CFUserTextEncoding`, `.DS_Store`, `.Trash`, a shell's history and `.lesshst`, as
git or curl may read it (`.gitconfig`, `.curlrc`, `.netrc`, `.config`). Look at what is in one
before an admin removes it: a build may have left it.

If it stops, read the error: a refused tag builds nothing, and after a failed `just dist` N is
still unused, so run it again, or tag a fixed commit with a higher N. If it says another build holds
`~/oso-dist/lock` and none runs, remove that folder as an admin.

## 6. Publish a dist

**Once, the private repository:** on your own Mac, make it private, with a README so that it
has a default branch, and keep nothing else in it but what publishing writes:

```sh
gh repo create OWNER/DISTS --private --add-readme
```

**Each dist,** after step 5 printed its SHA-256, on your own Mac:

```sh
export OSO_DIST_HOST=dist@HOST OSO_DIST_REPOSITORY=OWNER/DISTS   # in your shell profile
just dist-publish N
```

It takes the zip with `ssh dist@HOST get dist-N`, which writes the zip and nothing else. At a
terminal, ssh may ask for the login key's passphrase; with no terminal it runs in BatchMode
and does not ask. It refuses a zip that lists an AppleDouble `._` entry or a `__MACOSX`
folder: `just dist` zips with no extended attributes, since every file the dist build Mac
makes carries `com.apple.provenance`, and an unpacker that drops Mac metadata would write each
`._` entry as a file inside the sealed app. It unpacks it into a private folder and checks it
again: the signature
(`codesign --verify --strict --deep`), the stapled ticket, Gatekeeper's "Notarized Developer
ID", the dist mark, the version and the CEF version. Then, with your `gh` login, it makes a
draft release `dist-N` with the zip, reads it back, adds the line to `dists.txt` (the first
publish makes the file), and makes the release public. It prints the SHA-256: it is the one
step 5 printed.

If it stops after the draft, the draft stays and `dists.txt` does not list it: delete the draft
(`gh release delete dist-N --repo OWNER/DISTS`) and run it again. If it says `dists.txt` lists
`dist-N` but the release is still a draft, publish it with
`gh release edit dist-N --repo OWNER/DISTS --draft=false`.

**The work Mac's token:** in GitHub → Settings → Developer settings → Fine-grained tokens,
make one with `OWNER/DISTS` as its only repository, Contents read-only as its only permission,
and an expiry of at most a year. It goes into the work Mac's keychain, as "Another Mac"
below does. Make a new one before it expires, and revoke a token you no longer use.

## Steps 5 and 6 in one command

`just dist-release`, on your own Mac, from your checkout, runs a dist from `main` in order
([ADR 0267](adr/0267-a-nightly-self-built-cef-and-a-one-command-release.md), decision 5):

1. It picks N, unless you type one (`just dist-release N`). When the highest `dist-<number>`
   tag on GitHub is above `dists.txt`'s last, that run did not finish, and it resumes that N.
   Otherwise it takes the one above both. It prints
   `dist-N at commit X (new)` or `(resuming)`, and asks `Go on? [y/N]` when it picked N. A
   typed N must be above `dists.txt`'s last (a build never published uses up its N). The
   commit is `origin/main`'s, or, when `dist-N` is on GitHub already, its commit.
2. When that commit's `packaging/cef/self-builds.txt` names a self-built CEF that has not
   expired, it puts the tarball on this Mac as in "A self-built CEF" below, unless it is there
   with its SHA-256 already: checked on your Mac, copied with `scp`, then one `ssh -t` in which
   you type the admin password for `sudo`. Tarballs the list no longer names are removed.
3. It signs `dist-N` with your key, after checking that the key cannot sign without you: a
   security key (`sk-*`), which asks for a touch, or an encrypted key file that is not in
   ssh-agent, which asks for its passphrase. Any other key stops it before signing, saying
   why. Then it pushes the tag and reads it back.
4. `ssh -t dist@HOST dist-N`: type the keychain password as in step 5. It checks that the
   build names the commit and, for a self-built CEF, that line's SHA-256.
5. `just dist-publish N`, as in step 6, whose SHA-256 must be the build's.

It needs, besides step 6's two variables, the admin on this Mac when a tarball is to be
installed, and where your tarballs are:

```sh
export OSO_DIST_ADMIN=ADMIN@HOST          # in your shell profile
export OSO_CEF_TARBALLS=~/cef-build/dist  # the default
just dist-release
```

Or put them in a settings file instead of your shell profile. `just dist-release` and
`just dist-publish` read `~/.config/oso/dist.env` (under `$XDG_CONFIG_HOME/oso/` when that is
set and absolute) for each setting the environment leaves unset or empty; a variable set in
the environment wins. The first line they print says where each setting came from:

```sh
# ~/.config/oso/dist.env: KEY=VALUE, no quotes, no spaces around the value
OSO_DIST_HOST=dist@HOST
OSO_DIST_REPOSITORY=OWNER/DISTS
OSO_DIST_ADMIN=ADMIN@HOST
OSO_CEF_TARBALLS=~/cef-build/dist
# SSH_SK_PROVIDER=/usr/lib/ssh-keychain.dylib   # a Secure Enclave key's provider, if you use one
```

The file is parsed, never run: only these five keys, each once, blank lines and `#`
comments, with a leading `~/` expanded. Anything else stops the command, saying which line.
It must be a regular file of yours, not a link, with mode 600 or 644 (`chmod 600`).

It stores and passes no password and no key. Each is typed at the prompt that asks for it.
The output of the build and the publish is kept in `target/dist-release/`. If it stops, read
the error and run it again: with no N it resumes that dist, and it skips the tarball and the
tag when they are done. When the dist build Mac built dist-N already, `just dist-release N
publish` runs the publish alone: the build refuses an N it has built. A
build that failed leaves N unused, as in step 5.

## Another Mac

The first install on another Mac, such as the work Mac, is one command there
([ADR 0270](adr/0270-a-dist-s-first-install-in-one-command.md)). Take N from the newest
`dist-N` tag, and run in Terminal:

```sh
curl -fsSLo /tmp/oso-install.sh https://raw.githubusercontent.com/wakamenod/oso/dist-N/packaging/macos/dist-install.sh && bash /tmp/oso-install.sh OWNER/DISTS
```

It downloads the script whole before running it, so a cut download runs nothing. It asks
once for the token of "The work Mac's token" above, without showing it, and then:

1. reads `dists.txt` with it, takes the newest dist, and downloads that zip from GitHub's
   assets host, without the token, checking its size and SHA-256 against the line;
2. refuses `._` and `__MACOSX` entries, unpacks with no extended attributes, and checks what
   `just dist-publish` checks: the signature, strictly and as notarized oso's; the stapled
   ticket, when the developer tools are installed; Gatekeeper's "Notarized Developer ID"; the
   dist mark, the build number, the version and the CEF;
3. installs it as `~/Applications/oso.app`. One there already must be an older dist; quit it
   first (`C-x C-c`). A newer one updates itself, and anything else stays as it is;
4. stores the token in your login keychain as the item oso's updater reads (ADR 0212), which
   oso alone reads without asking.

The token is in no command line, no environment of another program, no file and no log. If
macOS asks before oso reads it, the command it prints at the end allows oso's team once. It
asks for your keychain's password. From then on, oso updates itself.

## A self-built CEF (as an admin)

While `packaging/cef/self-builds.txt` names a CEF that a maintainer built
([ADR 0266](adr/0266-shipping-a-cef-we-build-ourselves.md)), `just dist` takes that build's
tarball from `/usr/local/oso-dist/cef` on this Mac, and from nowhere else; without it the build
stops. The build checks a copy against the line committed at the tag, so how the file gets here
does not matter, but only root may write the folder.

`VERSION` below is the line's version, such as `160.0.5+g958fac9+chromium-160.0.8195.7`;
`ADMIN` is your admin user on this Mac.

**Once, after the pull request that added this step is merged:** the installed command must be
that commit's. In a clone at that commit, reviewed, on this Mac:

```sh
sudo install -o root -g wheel -m 755 packaging/macos/dist-build.sh /usr/local/libexec/oso-dist/dist-build
```

**For each self-built build,** before the first dist that takes it:

1. On the maintainer's Mac, copy the tarball:

   ```sh
   scp "cef_binary_VERSION_macosarm64_minimal.tar.bz2" ADMIN@HOST:/tmp/
   ```

2. On this Mac, as the admin, check it against the SHA-256 of its line in
   `packaging/cef/self-builds.txt`, put it in the folder as root's, and remove the copy in
   `/tmp`:

   ```sh
   shasum -a 256 "/tmp/cef_binary_VERSION_macosarm64_minimal.tar.bz2"
   sudo install -d -o root -g wheel -m 755 /usr/local/oso-dist/cef
   sudo install -o root -g wheel -m 644 "/tmp/cef_binary_VERSION_macosarm64_minimal.tar.bz2" /usr/local/oso-dist/cef/
   rm "/tmp/cef_binary_VERSION_macosarm64_minimal.tar.bz2"
   ls -l /usr/local/oso-dist/cef
   ```

   The folder may hold only files named `cef_binary_*_macosarm64_minimal.tar.bz2`, each root's
   and writable by root alone; anything else stops every build.

3. Make the dist as in step 5. Its output says `taking the self-built CEF VERSION`, and its last
   line names the CEF as self-built.

**Once the CDN has a build as new** and a dist with it is published, the line is removed in a
pull request, and you remove the tarball (and the folder, when it is empty):

```sh
sudo rm "/usr/local/oso-dist/cef/cef_binary_VERSION_macosarm64_minimal.tar.bz2"
sudo rmdir /usr/local/oso-dist/cef
```

## Removing it

As an admin: remove `/etc/ssh/sshd_config.d/oso-dist.conf`, `/usr/local/libexec/oso-dist`,
`/usr/local/etc/oso-dist` and `/usr/local/oso-dist`, then the user with
`sudo sysadminctl -deleteUser dist`. Revoke the API key in App Store Connect. The Developer ID
certificate goes with the user's keychain; revoke it in the Apple Developer site only if it may
have been copied.
