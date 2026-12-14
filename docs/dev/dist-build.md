# Building a dist

A dist (`just dist`: oso with the browser, signed with the Developer ID, notarized and stapled)
is built on the author's own Mac by a standard macOS user kept for it alone, `dist`
([ADR 0272](adr/0272-building-the-dist-on-the-authors-macbook.md),
[ADR 0210](adr/0210-building-the-distribution-on-the-mac-mini.md),
[ADR 0205](adr/0205-developer-id-signing-and-notarization.md)). That user alone holds the
Developer ID key and the notarytool profile; your own user, where agents run code, never does.
It builds only a `dist-N` tag that you signed, and only when you ask it to, over ssh to an sshd
of its own that listens on 127.0.0.1 alone.

This page sets it up once, makes a dist and publishes it to a private repository of yours,
where your work Mac reads it ([ADR 0211](adr/0211-publishing-a-dist.md)). You do the admin
steps yourself; after a merge, `just dist-release` runs steps 5 and 6 and the self-built CEF's
copy in one command, on your terminal, as your normal user. No step is run by CI or by an agent.

Placeholders: `dist` is the user's name; any other name works if you use it everywhere (`--user`).
`COMMIT` is the commit you reviewed. `SIGNING_KEY` is the ssh key that signs your tags (below).
`N` is a dist's number. `OWNER/DISTS` is the private repository dists are published to. None of
these, nor the identity, the Team ID or a token, go into the repository.

## What it needs

- An Apple silicon Mac with FileVault on, and the Command Line Tools
  (`xcode-select --install`): the build takes clang, git, notarytool and stapler from them, root's,
  never from Xcode in `/Applications`, which an admin can rename without `sudo`.
- Every home in `/Users` at mode 700, yours too (macOS makes them 750, group `staff`, and `dist`
  is in `staff`).
- Remote Login stays off: the build has its own sshd. If you turn Remote Login on for something
  else, the setup's `/etc/ssh/sshd_config.d/oso-dist.conf` keeps `dist` out of it.
- Two ssh keys of yours, never one:
  - the key that signs your git tags, which `just dist-release` takes only when it cannot sign
    without you: a security key, or an encrypted key that is not in ssh-agent;
  - a login key for `dist` alone, made for it with no passphrase (step 2). It reaches nothing
    but the forced command, from this Mac alone (`from="127.0.0.1"`), which builds only a tag
    you signed, and only once you type the keychain password, or hands out a finished zip. So
    no ssh asks for anything during a release.
- `gh`, logged in to your GitHub account, to publish.

The build uses nothing from Homebrew: `just`, `minisign` and Zig come from
`packaging/macos/dist-tools.lock`, installed by the setup as root's into
`/usr/local/oso-dist/tools`, and the Rust toolchain into `/usr/local/oso-dist`.

## 1 to 4. Setting it up, once

Each script says what it will do and asks first; run again, it does only what differs.

1. **Your home, and a clone only root can change.** The setup installs files as root's from the
   clone it runs in, so it refuses one your user, or an agent running as you, could change. Git
   runs as root here, so it is the Command Line Tools' git, with none of your settings (`sudo`
   keeps your `HOME`, and `/usr/bin/git` may lead to an Xcode an admin can replace):

   ```sh
   chmod 700 ~
   rgit() { sudo /usr/bin/env -i PATH=/usr/bin:/bin HOME=/var/root GIT_CONFIG_NOSYSTEM=1 \
       /Library/Developer/CommandLineTools/usr/bin/git -c core.hooksPath=/dev/null \
       -c core.fsmonitor=false "$@"; }
   d=$(sudo mktemp -d /tmp/oso-dist-setup.XXXXXX)
   rgit clone -q https://github.com/wakamenod/oso.git "$d/oso"
   rgit -C "$d/oso" checkout -q COMMIT
   ```

2. **The login key, the user, the command, its sshd, the tools and the toolchain.** `--last` is
   `dists.txt`'s last N (0 for none), so this Mac never builds a tag built elsewhere. Make the
   login key, look first, then do it:

   ```sh
   ssh-keygen -t ed25519 -N '' -C oso-dist-login -f ~/.ssh/id_ed25519_oso_dist_login
   sudo "$d/oso/packaging/macos/dist-setup.sh" --dry-run --last N \
       --signer-key ~/.ssh/SIGNING_KEY.pub --login-key ~/.ssh/id_ed25519_oso_dist_login.pub
   sudo "$d/oso/packaging/macos/dist-setup.sh" --last N \
       --signer-key ~/.ssh/SIGNING_KEY.pub --login-key ~/.ssh/id_ed25519_oso_dist_login.pub
   ```

   Compare the signing key's fingerprint it shows with GitHub → Settings → SSH and GPG keys.
   `sysadminctl` asks for `dist`'s login password: make it long and random, keep it in your
   password manager, and use it only at the console. The setup also keeps `dist`'s home out of
   Time Machine before any key is made there. It ends with three things for you:

   ```text
   # ~/.ssh/config
   Host oso-dist
       HostName 127.0.0.1
       Port 2222
       User dist
       IdentityFile ~/.ssh/id_ed25519_oso_dist_login
       IdentitiesOnly yes
       HostKeyAlias oso-dist
       UserKnownHostsFile ~/.ssh/known_hosts.oso-dist
       StrictHostKeyChecking yes
   # ~/.ssh/known_hosts.oso-dist: the line it prints, "oso-dist ssh-ed25519 AAAA..."
   # ~/.config/oso/dist.env: OSO_DIST_HOST=dist@oso-dist, and no OSO_DIST_ADMIN line
   ```

   Then check that it answers here, and nowhere else:

   ```sh
   ssh oso-dist get dist-1 > /dev/null   # error: no build dist-1 on this Mac
   nc -z -w 2 "$(ipconfig getifaddr en0)" 2222 && echo "REACHABLE: stop" || echo "not on the network"
   ```

3. **The key and the profile, at the console as `dist`.** Switch to `dist` (fast user switching,
   from the menu bar), open macOS's own Terminal and run:

   ```sh
   /usr/local/libexec/oso-dist/dist-keychain-setup csr
   ```

   It makes the key in `dist`'s home, where it stays, and puts the request in
   `/Users/Shared/oso-dist.csr`. Switch back to yourself, and:
   - in the Apple Developer site, Certificates → + → Developer ID Application (G2 Sub-CA): upload
     the request (it needs the Account Holder; a team holds at most five such certificates);
   - in App Store Connect → Users and Access → Integrations, make a team API key with the
     **Developer** role, which can notarize but never sign;
   - put both where `dist` can read them:

   ```sh
   cp ~/Downloads/developerID_application.cer ~/Downloads/AuthKey_KEYID.p8 /Users/Shared/
   chmod 644 /Users/Shared/developerID_application.cer /Users/Shared/AuthKey_KEYID.p8
   ```

   Switch to `dist` again and run:

   ```sh
   /usr/local/libexec/oso-dist/dist-keychain-setup finish
   ```

   Say yes to setting the keychain's password apart: give a new one, not the login password.
   It is the one you type at every build, typed in a terminal of your own user, so it must not
   also log anyone in as `dist`. At a later console login macOS offers to update it: decline.
   `finish` asks for the issuer ID, imports the certificate with the key, stores the profile and
   prints one line. Log `dist` out (Apple menu → Log Out).

4. **As yourself again:**

   ```sh
   sudo "$d/oso/packaging/macos/dist-setup.sh" settings SHA1 PROFILE   # the line finish printed
   sudo "$d/oso/packaging/macos/dist-setup.sh" clean-home --dry-run    # then without --dry-run
   rm ~/Downloads/AuthKey_KEYID.p8
   sudo rm -rf "$d" /Users/Shared/oso-dist.csr /Users/Shared/developerID_application.cer \
       /Users/Shared/AuthKey_KEYID.p8
   ```

   `clean-home` moves what apps left in `dist`'s home while it was logged in, which a build
   refuses, into a `dist-home-<time>` folder of yours. Time Machine keeps no copy of the
   keychain; the key can be made again.

### The login key

It must be a key of its own, not the signing key: `just dist-release` refuses one that is, as
a login key with a passphrase goes into ssh-agent for the run, and the signing key never may.
To change it, without the setup, as yourself:

```sh
ssh-keygen -t ed25519 -N '' -C oso-dist-login -f ~/.ssh/id_ed25519_oso_dist_login
printf 'restrict,pty,from="127.0.0.1" %s\n' "$(cut -d ' ' -f 1,2 ~/.ssh/id_ed25519_oso_dist_login.pub)" \
    | sudo tee /usr/local/etc/oso-dist/authorized_keys > /dev/null
sed -i '' 's|IdentityFile .*id_ed25519_oso_dist$|IdentityFile ~/.ssh/id_ed25519_oso_dist_login|' ~/.ssh/config
ssh oso-dist get dist-1 > /dev/null   # error: no build dist-1 on this Mac, and no passphrase asked
```

The `sed` line changes the `oso-dist` Host's `IdentityFile` when it named
`~/.ssh/id_ed25519_oso_dist`; otherwise edit that line by hand. The old key stays your signing
key; `just dist-release` takes it out of ssh-agent if it is there. A later run of the setup
writes `authorized_keys` from `--login-key` again.

### The signing key, for dist tags alone

The key that signs dist tags must never sit in ssh-agent, where it would sign without you
([ADR 0267](adr/0267-a-nightly-self-built-cef-and-a-one-command-release.md)). Commits are
signed too (`commit.gpgsign`), and agent sessions that commit need their key in the agent, so
commits need a key of their own. `just dist-release` signs with `OSO_DIST_SIGNING_KEY` from
`dist.env`, and with git's `user.signingkey` only when that is unset. Once, as yourself, with
`SIGNING_KEY` the key `allowed_signers` lists:

```sh
git config --unset user.signingkey   # in your checkout: commits take your global key
echo 'OSO_DIST_SIGNING_KEY=~/.ssh/SIGNING_KEY.pub' >> ~/.config/oso/dist.env
```

Commits then use the `user.signingkey` of your `~/.gitconfig`; add that key to GitHub as a
signing key so they show as verified. If the dist key is in ssh-agent at a release anyway, the
release takes it out (`ssh-add -d`), says so, and signs with its passphrase; while commits use
it too, it says that as well.

**When `rust-toolchain.toml`, `dist-tools.lock` or `dist-build.sh` changes,** do steps 1 and 2
again from the new commit (no `--last` needed). Until then a build of a tag with the new pin
stops: rustup cannot install a toolchain into a home it cannot write.

## What the setup makes

For reading, or doing by hand. All of it is root's and no one else can write it.

- **The user:** standard, shell `/bin/sh` (which reads no start files when it runs one command),
  home 700, signed in to no Apple Account, with no ssh private key and no `gh` login. In
  `com.apple.access_ssh` when that group exists, as Apple's sshd checks it.
- **The command:** `packaging/macos/dist-build.sh` as `/usr/local/libexec/oso-dist/dist-build`,
  with `dist-keychain-setup` and `developer-id` beside it. The tag's own copy is never what runs.
- **In `/usr/local/etc/oso-dist`:** `allowed_signers` (your signing key, for git's namespace),
  `authorized_keys` (your login key, `restrict,pty,from="127.0.0.1"`), `settings` (`identity SHA1` and `profile
  NAME`, from step 4), and the build's sshd: `sshd_config` (from `dist-sshd_config`) and its own
  host key, `ssh_host_ed25519_key`.
- **`/Library/LaunchDaemons/io.github.wakamenod.oso.dist-sshd.plist`** (from `dist-sshd.plist`):
  launchd listens on 127.0.0.1:2222 (`--port`), with no Bonjour, and runs
  `sshd -i -f /usr/local/etc/oso-dist/sshd_config` for each connection. That file includes no
  system file: `AllowUsers dist@127.0.0.1`, keys only, `ForceCommand`, no forwarding, no
  `~/.ssh/rc`. Check it with
  `sudo sshd -T -f /usr/local/etc/oso-dist/sshd_config -C user=dist,host=localhost,addr=127.0.0.1`.
- **`/etc/ssh/sshd_config.d/oso-dist.conf`:** `DenyUsers dist`, for the system's sshd.
- **`/usr/local/oso-dist`:** rustup's home (`rustup/`) and proxies (`cargo/bin`) with the
  toolchain `rust-toolchain.toml` names, and `tools/` (`bin/just`, `bin/minisign`, `zig/`), each
  archive checked against its SHA-256 in `dist-tools.lock`.
- **`~dist/oso-dist/last-build`:** from `--last`, raised by each build.

**To install the toolchain and tools again,** for example after you ran something odd as root
there: `sudo rm -rf /usr/local/oso-dist/rustup /usr/local/oso-dist/cargo /usr/local/oso-dist/tools`
and do steps 1 and 2 again.

**An identity as a `.p12`,** to import one again or one made elsewhere:
`/usr/local/libexec/oso-dist/dist-keychain-setup --p12 FILE`, at the console as `dist`. If
`security find-identity -v -p codesigning` lists no valid identity while
`security find-identity -p codesigning` lists the Developer ID one, the keychain lacks Apple's
"Developer ID Certification Authority" (G2) intermediate; both modes fetch it from apple.com and
check it against the SHA-256 written in the script before importing it.

`dist` has no Rust of its own: don't install rustup in its home. A `~/.cargo` there stops every
build (below).

## 5. Make a dist

From your checkout, sign a tag for the commit, with a number above the last dist's, and push it:

```sh
git tag -s -m dist-N dist-N COMMIT     # with gpg.format=ssh and your signing key
git push origin dist-N
caffeinate -i -s ssh -t oso-dist dist-N
```

The command takes the tag from GitHub, checks it (an annotated tag that names itself
`dist-N`, signed by a key in `allowed_signers`, N above the last build), checks out its commit
and runs `just ghostty-vt`. Then it asks for `dist`'s keychain password and runs `just dist`
with N as its build number (`OSO_DIST_NUMBER`, the app's `CFBundleVersion`, ADR 0212). That is
oso's build alone, as CEF comes prebuilt, then notarization, which takes Apple's time, and the
zip, which `just dist` then unpacks afresh and smoke-runs (ADR 0205, amendment of 2026-12-12):
its files and libraries checked, and `oso --help`, `oso shell-integration zsh` and the view
helper started from no window, with scratch folders and no environment of the dist user's. A
failed smoke leaves no zip to publish, and says which run failed and how. At the end it prints the commit, the zip's path in `~/oso-dist/out/dist-N/` and its
SHA-256. Between the password and the end, the keychain locks after 2 hours without use
instead of its usual 10 minutes: the compile before the first `codesign` takes more than 10
minutes on a loaded Mac, and a locked keychain fails `codesign` with `errSecInternalComponent`.
Whatever ends the build, the keychain gets its 10 minutes back, is locked, and the work
directory goes. `caffeinate` keeps the Mac awake on power: sleep locks the keychain and fails
the build.

Each build starts clean. Cargo's home, libghostty-vt's tarballs, Zig's caches and the
temporary files are made in the build's work directory and go with it, a few GB while it runs.
So every build fetches and compiles its crates again, `just ghostty-vt` fetches and checks the
tarballs again, and nothing one build leaves is used by the next. The build refuses while
`~/oso-dist`, `~`, `/Users` or `/` holds a `.cargo`, as cargo would read its settings, and
while `dist`'s home holds a dot file other than `.CFUserTextEncoding`, `.DS_Store`, `.Trash`, a
shell's history and `.lesshst`, as git or curl may read it (`.gitconfig`, `.curlrc`, `.netrc`,
`.config`). Look at what is in one before an admin removes it: a build may have left it. Each
dist's zip stays in `~dist/oso-dist/out/`; remove old ones as an admin.

If it stops, read the error: a refused tag builds nothing, and after a failed `just dist` N is
still unused, so run it again, or tag a fixed commit with a higher N. If it says another build holds
`~/oso-dist/lock` and none runs, remove that folder as an admin.

## 6. Publish a dist

**Once, the private repository:** as yourself, make it private, with a README so that it
has a default branch, and keep nothing else in it but what publishing writes:

```sh
gh repo create OWNER/DISTS --private --add-readme
```

**Each dist,** after step 5 printed its SHA-256, as yourself:

```sh
export OSO_DIST_HOST=dist@oso-dist OSO_DIST_REPOSITORY=OWNER/DISTS   # or in dist.env, below
just dist-publish N
```

It takes the zip with `ssh oso-dist get dist-N`, which writes the zip and nothing else. With a
login key that has a passphrase, ssh may ask for it at a terminal; with no terminal it runs in
BatchMode and does not ask. It refuses a zip that lists an AppleDouble `._` entry or a `__MACOSX`
folder: `just dist` zips with no extended attributes, since every file the dist user
makes carries `com.apple.provenance`, and an unpacker that drops Mac metadata would write each
`._` entry as a file inside the sealed app. It unpacks it into a private folder and checks it
again, as your user rather than the one that built it: the signature
(`codesign --verify --strict --deep`), the stapled ticket, Gatekeeper's "Notarized Developer
ID", the dist mark, the version and the CEF version. It runs the same smoke as the build on
the zip it is about to publish, as your user, with scratch folders: nothing of your home, oso
state or settings is read. Then, with your `gh` login, it makes a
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

`just dist-release`, as yourself, from your checkout, runs a dist from `main` in order
([ADR 0267](adr/0267-a-nightly-self-built-cef-and-a-one-command-release.md), decision 5;
[ADR 0272](adr/0272-building-the-dist-on-the-authors-macbook.md)):

1. It picks N, unless you type one (`just dist-release N`). When the highest `dist-<number>`
   tag on GitHub is above `dists.txt`'s last, that run did not finish, and it resumes that N.
   Otherwise it takes the one above both. It prints `dist-N at commit X (new)` or
   `(resuming)`, and asks nothing. A typed N must be above `dists.txt`'s last (a build never
   published uses up its N). The commit is `origin/main`'s, or, when `dist-N` is on GitHub
   already, its commit. The dist side's installed `dist-build` must be `origin/main`'s
   `packaging/macos/dist-build.sh`, as the build runs the installed copy, never the tag's, also
   for a resumed tag of an older commit; when it is not, the release stops before anything
   asks: do steps 1 and 2 again from `origin/main`.
   Then, before anything is done, it checks that the login key (the
   first `IdentityFile` of the `oso-dist` Host, with its `.pub` beside it) is not the signing
   key, and signs the tag here (step 3), the first thing that asks. A login key with no
   passphrase needs nothing more. One with a passphrase goes into ssh-agent for an hour
   (`ssh-add -t`, the passphrase typed once) unless the agent holds it, and out again
   (`ssh-add -d`) however the run ends: a passphrase asked minutes in, with no one watching,
   would let the build's sshd close the connection.
2. When that commit's `packaging/cef/self-builds.txt` names a self-built CEF that has not
   expired, it puts the tarball in `/usr/local/oso-dist/cef` as in "A self-built CEF" below,
   unless it is there with its SHA-256 already: checked in `OSO_CEF_TARBALLS`, then one
   `sudo -k` in which you type your own password. Root reads the tarball on its standard
   input, checks its own copy, installs it and checks it again. Tarballs the list no longer names are removed. `-k`
   asks every time and leaves no `sudo` ticket on the terminal. Then it runs `just
   cef-self-publish` for the same commit, which puts the tarball in the private repository for
   dev installs, as in "The self-built CEF for dev installs" below, unless it is there
   already. It asks nothing, and a failure stops the release before the tag is pushed.
3. It has signed `dist-N` with the dist key in step 1 (`OSO_DIST_SIGNING_KEY`, as in "The
   signing key, for dist tags alone" above), after checking that the key cannot sign without
   you: a security key (`sk-*`), which asks for a touch, or an encrypted key file, which asks
   for its passphrase. An encrypted key file in ssh-agent is taken out of it first, saying so.
   Any other key stops it before signing, saying why. The tag is checked against that key
   alone, with an allowed-signers file of its own (your `gpg.ssh.allowedSignersFile` is not
   read), then pushed and read back. GitHub's `dist-N` wins over one here. A tag here that
   GitHub does not have was never pushed: it is taken when it is the tag to push, and
   otherwise deleted and signed again, saying so.
4. `caffeinate -i -s ssh -t OSO_DIST_HOST dist-N`: type the keychain password as in step 5,
   once the build has checked the tag and run `just ghostty-vt`. It checks that the build
   names the commit and, for a self-built CEF, that line's SHA-256. When the dist user built
   dist-N already, the build refuses it before asking anything, and the release goes on to
   the publish.
5. `just dist-publish N`, as in step 6, whose SHA-256 must be the build's.

It needs, besides step 6's two variables, where your tarballs are:

```sh
export OSO_CEF_TARBALLS=~/cef-build/dist  # the default
just dist-release
```

Or put them in a settings file instead of your shell profile. `just dist-release` and
`just dist-publish` read `~/.config/oso/dist.env` (under `$XDG_CONFIG_HOME/oso/` when that is
set and absolute) for each setting the environment leaves unset or empty; a variable set in
the environment wins. The first line they print says where each setting came from:

```sh
# ~/.config/oso/dist.env: KEY=VALUE, no quotes, no spaces around the value
OSO_DIST_HOST=dist@oso-dist
OSO_DIST_REPOSITORY=OWNER/DISTS
OSO_CEF_TARBALLS=~/cef-build/dist
OSO_DIST_SIGNING_KEY=~/.ssh/SIGNING_KEY.pub   # the key for dist tags alone
# SSH_SK_PROVIDER=/usr/lib/ssh-keychain.dylib   # a Secure Enclave key's provider, if you use one
```

The file is parsed, never run: only these five keys, each once, blank lines and `#`
comments, with a leading `~/` expanded. Anything else stops the command, saying which line;
`OSO_DIST_ADMIN`, the Mac mini's admin, is no longer one.
It must be a regular file of yours, not a link, with mode 600 or 644 (`chmod 600`).

It stores and passes no password and no key. Each is typed at the prompt that asks for it, all
of them near the start. With a login key that has no passphrase, a release asks for two: the
signing key's touch or passphrase, first, and the keychain password when the build starts.
Your password for `sudo` comes between them only when a new self-built CEF is to be installed.
The build and the publish then ask nothing.
The output of the build and the publish is kept in `target/dist-release/`. If it stops, read
the error and run it again: with no N it resumes that dist, and it skips the tarball and the
tag when they are done. When the dist user built dist-N already, the build refuses it and the
release goes on to the publish, comparing it with the build's output kept from the earlier
run; `just dist-release N publish` still runs the publish alone. A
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

## A self-built CEF

While `packaging/cef/self-builds.txt` names a CEF that the CEF build job made
([ADR 0266](adr/0266-shipping-a-cef-we-build-ourselves.md)), `just dist` takes that build's
tarball from `/usr/local/oso-dist/cef`, and from nowhere else; without it the build stops. The
build checks a copy against the line committed at the tag, so how the file gets there does not
matter, but only root may write the folder. `dist` never builds CEF: the tarball comes from
your own user's `~/cef-build/dist`.

`just dist-release` installs it (step 2 above). By hand, as yourself, with `VERSION` the line's
version, such as `160.0.5+g958fac9+chromium-160.0.8195.7`:

```sh
t=~/cef-build/dist/cef_binary_VERSION_macosarm64_minimal.tar.bz2
shasum -a 256 "$t"     # must be the SHA-256 of its line
sudo install -d -o root -g wheel -m 755 /usr/local/oso-dist/cef
sudo install -o root -g wheel -m 644 "$t" /usr/local/oso-dist/cef/
shasum -a 256 /usr/local/oso-dist/cef/*
```

The folder may hold only files named `cef_binary_*_macosarm64_minimal.tar.bz2`, each root's and
writable by root alone; anything else stops every build. A build that takes one says
`taking the self-built CEF VERSION`, and its last line names the CEF as self-built.

**Once the CDN has a build as new** and a dist with it is published, the line is removed in a
pull request. `just dist-release` then removes the tarball at the next dist; by hand:

```sh
sudo rm /usr/local/oso-dist/cef/cef_binary_VERSION_macosarm64_minimal.tar.bz2
sudo rmdir /usr/local/oso-dist/cef
```

## The self-built CEF for dev installs

A dev install (`just install`, `just install-devid`, `oso dev`) on another Mac fetches the
self-built CEF from the private repository, with the same read-only token a dist uses
([ADR 0271](adr/0271-dev-installs-fetch-the-self-built-cef.md)). It takes a tarball only if
the `self-builds.txt` compiled into it gives the tarball's SHA-256. The repository only says
where the tarball is.

`just dist-release` publishes it (step 2 above). By hand, as yourself, with your `gh` login,
from your checkout:

```sh
just cef-self-publish          # what origin/main lists, fetched now
just cef-self-publish COMMIT   # what COMMIT lists
```

It needs `OSO_DIST_REPOSITORY` and `OSO_CEF_TARBALLS`, from the environment or `dist.env`.
For each line of the commit's `self-builds.txt` that has not expired and that the repository
does not list yet, it:

1. checks the tarball in `OSO_CEF_TARBALLS` against the line's size and SHA-256;
2. creates a draft release `cef-VERSION-SHA12`, with `+` written as `-` and `SHA12` the first
   12 digits of the SHA-256, holding the tarball as its one asset, named with `-` for `+`, as
   GitHub renames assets with special characters;
3. reads the release back: one asset, of that name and size, and GitHub's SHA-256 of it when
   GitHub gives one;
4. adds the line to `cef-self.txt` on the repository's default branch, naming the version it
   read, then makes the release public.

A line published already is skipped. If it stops after the draft, the draft stays, listed
nowhere, and the next run refuses until you delete it (`gh release delete TAG --repo
OWNER/DISTS`). `cef-self.txt` is printable ASCII, at most 64 KiB:

```text
oso-cef-self 1
self VERSION SIZE SHA256 ASSET DATE
```

`ASSET` is the release asset's id, and `DATE` is the day it was published (UTC). A renewal of
the same version is a new line with a new SHA-256. Old releases and lines may stay: a dev
install takes only the SHA-256 its own `self-builds.txt` gives. `dists.txt` does not change.

## The Mac mini, until it is retired

Dists were built on the Mac mini before ADR 0272. Its setup stays as it is until a dist built
on this Mac is published and the work Mac has updated to it. Until then, to build there, run
`just dist-release` from a checkout at the commit before ADR 0272, with
`OSO_DIST_HOST=dist@HOST` and `OSO_DIST_ADMIN=ADMIN@HOST` set in the environment, which wins
over `dist.env`. Then, on the Mac mini, as its admin, remove
`/etc/ssh/sshd_config.d/oso-dist.conf`, `/usr/local/libexec/oso-dist`, `/usr/local/etc/oso-dist`
and `/usr/local/oso-dist`, then the user (`sudo sysadminctl -deleteUser dist`), and revoke its
API key in App Store Connect. Its certificate is not revoked unless it may have been copied.

## Removing it

As an admin:

```sh
sudo launchctl bootout system/io.github.wakamenod.oso.dist-sshd
sudo rm /Library/LaunchDaemons/io.github.wakamenod.oso.dist-sshd.plist \
    /etc/ssh/sshd_config.d/oso-dist.conf
sudo rm -rf /usr/local/libexec/oso-dist /usr/local/etc/oso-dist /usr/local/oso-dist
sudo sysadminctl -deleteUser dist
```

Remove the `oso-dist` Host from `~/.ssh/config` and `~/.ssh/known_hosts.oso-dist`. Revoke the API
key in App Store Connect. The Developer ID certificate's key goes with the user's keychain;
revoke the certificate in the Apple Developer site only if the key may have been copied.
