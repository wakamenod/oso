# Building a dist on the Mac mini

A dist (`just dist`: oso with the browser, signed with the Developer ID, notarized and
stapled) is built on the Mac mini that hosts the CI runners, by a macOS user kept for it alone
([ADR 0210](adr/0210-building-the-distribution-on-the-mac-mini.md),
[ADR 0205](adr/0205-developer-id-signing-and-notarization.md)). That user alone holds the
Developer ID key and the notarytool profile. It builds only a `dist-N` tag that you signed, and
only when you ask it to over ssh.

This page sets it up, makes a dist, and resets what builds share. You do all of it by hand. No
step is run by CI or by an agent.

Placeholders: `dist` is the user's name; any other name works if you use it everywhere.
`HOST` is the Mac mini's name on your network. `PROFILE` is the name you give the notarytool
profile. `N` is the dist's number. None of these, nor the identity or the Team ID, go into the
repository.

## What it needs

- The Mac mini, set up as in [ci-runner.md](ci-runner.md) step 1, with every home `chmod 700`.
- `just`, `minisign` and Zig 0.17 (the version `crates/oso-term/ghostty-vt.lock` names),
  installed by an admin in `/opt/homebrew/bin` or `/usr/local/bin`, where `dist` cannot change
  them.
- Remote Login on (System Settings → General → Sharing).
- On your own Mac: an ssh key to log in with, and an ssh key that signs your git tags. They
  can be one key.

## 1. Create the user (as an admin)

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

macOS makes a user's login keychain at its first login at the console, and the key's password
is typed here, so do this at the Mac mini itself:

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
6. Install Rust as ci-runner.md step 3.1 does, checking rustup-init's checksum.
7. Log out, log `ci` back in at the console and start both runners again.

Then, as an admin, write the settings (no one else may write them):

```sh
sudo tee /usr/local/etc/oso-dist/settings <<'EOF'
identity SHA1_FROM_STEP_5
profile PROFILE
EOF
sudo chmod 644 /usr/local/etc/oso-dist/settings
```

The identity is upper-case hex, as `find-identity` prints it.

## 4. Make a dist

On your own Mac, from your checkout, sign a tag for the commit, one above the last dist's
number, and push it:

```sh
git tag -s -m dist-N dist-N COMMIT     # with gpg.format=ssh and your signing key
git push origin dist-N
ssh -t dist@HOST dist-N
```

The command takes the tag from GitHub, checks it (an annotated tag that names itself
`dist-N`, signed by a key in `allowed_signers`, N above the last build), checks out its commit
and runs `just ghostty-vt`. Then it asks for `dist`'s keychain password and runs `just dist`,
which takes a while: CEF, notarization and the zip. At the end it prints the commit, the zip's
path in `~/oso-dist/out/dist-N/` and its SHA-256. Whatever ends it, the keychain is locked and
the work directory goes.

If it stops, read the error: a refused tag builds nothing, and after a failed `just dist` N is
still unused, so run it again, or tag a fixed commit with a higher N. If it says another build holds
`~/oso-dist/lock` and none runs, remove that folder as an admin.

## Emptying what builds share

Builds share `dist`'s Cargo home (`~/.cargo`), its toolchains (`~/.rustup`) and the vendor
directory (`~/.cache/oso/vendor`), so a build's code could leave a change there that a later
dist then signs (ADR 0210). To start clean, as an admin, with no build running:

```sh
sudo rm -rf /Users/dist/.cargo /Users/dist/.rustup /Users/dist/.cache/oso
```

Then install Rust again for `dist` without reading its start files:

```sh
sudo -u dist -H /bin/sh -c 'cd && /path/to/checked/rustup-init -y --default-toolchain none --profile minimal'
```

Take `rustup-init` and check its checksum as ci-runner.md step 3.1 does. The next build fetches
every crate, the toolchain and libghostty-vt's tarballs again. Do this when an advisory names a
crate oso builds, when you have run something odd as `dist`, and now and then.

## Removing it

As an admin: remove `/etc/ssh/sshd_config.d/oso-dist.conf`, `/usr/local/libexec/oso-dist` and
`/usr/local/etc/oso-dist`, then the user with
`sudo sysadminctl -deleteUser dist`. Revoke the API key in App Store Connect. The Developer ID
certificate goes with the user's keychain; revoke it in the Apple Developer site only if it may
have been copied.
