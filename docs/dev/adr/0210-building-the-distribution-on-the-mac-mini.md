# 0210. Building the distribution on the Mac mini

- Status: Accepted (the author, 2026-12-02); amended by the author on 2026-12-02 (nothing
  shared between builds), by [ADR 0211](0211-publishing-a-dist.md) (`get dist-N`) and by
  [ADR 0212](0212-a-dist-updates-itself.md) (the build number) and by
  [ADR 0266](0266-shipping-a-cef-we-build-ourselves.md) (a root-owned folder of self-built CEF)
  and by [ADR 0272](0272-building-the-dist-on-the-authors-macbook.md) (the author's MacBook instead of the Mac mini)
- Date: 2026-12-02

## Context

[ADR 0205](0205-developer-id-signing-and-notarization.md), as amended on 2026-12-02, makes
`just dist` build a notarized oso with the browser, and leaves where it runs to this ADR. The
author's work Mac is managed and cannot hold the Developer ID key, so the dist is built on
another Mac: the author's Mac mini.

That Mac already runs other people's code in two ways. The two CI runners run as a standard
user, `ci`, that has no keychain items ([ci-runner.md](../ci-runner.md)). `just e2e-remote` and
`just perf-remote` run any branch's build as the author's own user there, over ssh. Neither
may reach the key.

The author chose (2026-12-02): the author runs one command by hand, as a macOS user kept for
it alone; it builds only a tag the author signed, checked against an allowed-signers file; one
such user both builds and signs. GitHub holds no key, and no workflow builds a dist (0205's
CI section stands).

## Decision

### The `dist` user

- A standard macOS user of its own, `dist` here (any name works if used everywhere). It is not
  an admin, is signed in to no Apple Account, has no ssh private keys and no GitHub
  credentials, and its home is `chmod 700`, as every other home on that Mac already is.
- Only its login keychain holds the Developer ID Application key and the notarytool profile.
  The key is imported with only `/usr/bin/codesign` allowed to use it, and its partition list
  set so codesign can use it without a dialog. The notary profile holds an App Store Connect
  API key with the Developer role, which can notarize but never sign. The `.p12` and `.p8`
  files are deleted after the import.
- The keychain is locked whenever no build runs: it locks after 10 minutes and on sleep, and
  the command below locks it on every way out.
- `ci` and the author's own user on the Mac mini never run anything as `dist`, and `dist` runs
  no runner, `e2e-remote` or `perf-remote`.

### What `dist` runs, and who can change it

- The author reaches `dist` only by ssh from their own Mac, with a key listed in a root-owned
  file. sshd's settings for that user (root-owned) force one command, the build, take the tag
  from what the author typed, and turn off forwarding and `~/.ssh/rc`. `dist`'s login shell
  is `/bin/sh`, which reads no files when it runs one command. So nothing `dist` can write
  (its home, its shell's start files, its own `authorized_keys`) changes what runs or which
  tags it takes.
- The command is `packaging/macos/dist-build.sh`, copied by an admin from a reviewed commit to
  `/usr/local/libexec/oso-dist/dist-build`. Its settings (the identity's SHA-1 and the notary
  profile's name) and the allowed-signers file are in `/usr/local/etc/oso-dist`, not in
  environment variables. Before anything else, the command checks that root owns itself, its
  folder, those files and their folder, and that no one else can write them. It runs no code
  from the checkout until the tag is verified.

### What it builds

- Only a tag named `dist-N`, N a decimal number from 1 with no leading zero, of at most 9
  digits. The author makes it on their own Mac with `git tag -s` and an ssh signing key, and
  pushes it.
- The command fetches that one tag from the public repository over HTTPS, with a depth of
  one and nothing else, into a new directory (mode 700). git reads none of the system's or
  `dist`'s settings and runs no hooks, and only ssh-keygen checks signatures, never gpg. It
  checks:
  - the ref is an annotated tag, its `tag` header is the name asked for (so a signed tag cannot
    be moved to another name), and it points at a commit;
  - the tag has an ssh signature, and `git verify-tag` passes with the root-owned
    allowed-signers file, which holds only the author's signing key, for the `git` namespace;
  - N is greater than the last N this Mac built, kept in `dist`'s home and written only after a
    build succeeds. So no N is ever signed for two commits. A later ADR, on a dist install
    updating itself, uses N as the build number it compares.
- Then it checks out that commit, detached, and runs, in the checkout: `just ghostty-vt`, an
  unlocked keychain (`security unlock-keychain`, whose password the author types), and
  `just dist` with the identity and profile from its settings.
- **Nothing is shared between builds** (amended, below): Cargo's home, the vendor directory,
  Zig's caches and the temporary files are new in each build's work directory, and the Rust
  toolchain is root-owned, where `dist` cannot change it.
- On success it moves `oso-<version>-arm64.zip` and its `.sha256` to `~/oso-dist/out/dist-N/`,
  writes N, and prints the commit id, the zip's path and its SHA-256. On every way out it locks
  the keychain and removes the work directory. One build runs at a time. Publishing the zip is
  a later ADR.

### The repository

- `packaging/macos/dist-build.sh` holds the command. Its checks of a tag are a subcommand of
  their own, `check-tag`, which takes the repository, the name, the allowed-signers file and
  the last N as arguments, so `packaging/macos/dist-build-test.sh`, in `just script-tests`,
  tests them on a temporary repository with throwaway ssh keys. The build itself, with no
  subcommand, takes only the tag, from what the author typed.
- `docs/dev/dist-build.md` sets the user up, as `ci-runner.md` does the runners, with
  placeholders for every name, and says how an admin installs the toolchain and installs it
  again. The repository holds no identity, Team ID, profile name, host name, user name or
  signing key.

#### As built (2026-12-02)

- `check-tag` is tested on: a tag signed by the author, as the first build and above the last
  one; the same and a lower N; a tag signed by another key; an empty allowed-signers file and a
  missing one; a gpg-signed, an unsigned and a lightweight tag; a signed tag under another name;
  a signed tag of a tree; a tag not in the repository; malformed names (N 0, a leading zero,
  ten digits, another name, two words, an option); a malformed last N; a directory already
  there; and a tag signed by another key while the person's git settings name a stand-in
  ssh-keygen that passes any signature.
- The test runs on macOS and Linux and skips elsewhere, as the build runs on macOS only.
- The build needs a terminal (`ssh -t`), for the keychain's password, and refuses to run as
  root. Settings are `identity` (an upper-case SHA-1) and `profile`, one per line.

### Amendment: nothing shared between builds (the author, 2026-12-02)

The author first chose to share Cargo's home, the toolchains and the vendor directory in
`dist`'s home, accepting that what one build's code left there would carry over into later
builds and be signed unseen. On 2026-12-02 the author changed this: a build shares nothing a
build can write.

- **New in each work directory:** `CARGO_HOME`, `OSO_VENDOR_DIR` (so `just ghostty-vt` fetches
  libghostty-vt's tarballs and checks their signature and SHA-256 each time),
  `ZIG_GLOBAL_CACHE_DIR`, `ZIG_LOCAL_CACHE_DIR` and `TMPDIR`. oso-term's build script already
  gives Zig a new global cache; the variables cover any other Zig run. All of it goes with the
  work directory.
- **The toolchain, root-owned and read-only:** an admin installs rustup's home in
  `/usr/local/oso-dist/rustup`, with the toolchain `rust-toolchain.toml` names and its
  components, and rustup's proxies in `/usr/local/oso-dist/cargo/bin`. The build sets
  `RUSTUP_HOME` there and puts the proxies first on `PATH`, and checks, as for its own files,
  that root owns those folders and no one else can write them. rustup runs from a read-only
  home once the toolchain is there; it cannot install a missing one, so after the pin changes
  the build stops until an admin installs the new toolchain.
- **No `.cargo` above the work directory:** cargo reads `.cargo/config.toml` in every folder
  above the one it runs in, whatever its home, so one a build left in `~/oso-dist`, `~`,
  `/Users` or `/` would change the next build (a `rustc` wrapper, for one). The build refuses
  while any of them has a `.cargo`.
- **No dot files in `dist`'s home but macOS's and a shell's:** tools read settings from the
  home (git's `~/.gitconfig`, which can run a program, curl's `~/.curlrc`, `~/.netrc`,
  `~/.config`), so one a build left would change the next. The build refuses while the home
  holds a name starting with `.` other than `.CFUserTextEncoding`, `.DS_Store`, `.Trash`, a
  shell's history (`.sh_history`, `.bash_history`, `.zsh_history`, `.zsh_sessions`) and
  `.lesshst`. git reads no global or system settings during the build either.

## Consequences

- A stolen GitHub account, or a change merged to `main`, is not signed: a dist needs a tag the
  author's own key signed on the author's Mac.
- What the author's mini user and `ci` run cannot reach the key, and what `dist`'s own files
  hold cannot change which tags are built.
- Code that runs during a build (a dependency's build script) runs as `dist` while the keychain
  is unlocked, and could sign with the key. The author accepted this with one user for building
  and signing. Cargo.lock's checksums and the tag's signature are what bound that code.
- **What a build leaves does not reach the next by the ways known:** Cargo's home, the vendor
  directory, Zig's caches and the temporary files are new each time, the toolchain is
  root-owned, and a `.cargo` above the work directory or a dot file in the home stops the
  build. A build's code can still write elsewhere in `dist`'s home, such as `~/Library`;
  something left there that a later build reads would carry over.
- Each build fetches every crate and libghostty-vt's tarballs again, so it takes longer and
  needs that much more disk while it runs. A new Rust pin needs an admin before the next dist.
- A dist waits for the author: each one needs a tag, an ssh session and the keychain password.

## Alternatives considered

- **Builds by a timer, or after CI on `main`:** the keychain would stay unlocked unattended,
  and GitHub would decide what is signed. The author chose by hand.
- **`main`'s head after CI, with no tag:** no step of the author's own; GitHub becomes the root
  of trust.
- **Building as one user and signing as another:** a dependency's build script could not reach
  the key, but it doubles the setup. The author chose one user.
- **`sudo -u dist` from the author's mini user:** that user runs any branch's code through
  `e2e-remote`, which could see the keychain password typed there.
- **Screen Sharing as `dist`:** a second console session can put `ci`'s in the background,
  where the e2e runner's windows stop drawing.
- **Cargo's home, the toolchains and the vendor directory shared in `dist`'s home:** faster,
  but cargo does not check sources it has already unpacked and a toolchain is not checked once
  installed, so one build's code could change what later builds compile and sign. The author
  chose this first and changed it on 2026-12-02.
- **The toolchain installed in each work directory:** no admin step when the pin changes, but
  rustup-init and the toolchain, about 300 MB, fetched for every build.
- **`v<version>` tags:** they would match the version oso shows, but each dist would need a
  pull request that raises the crate's version. `dist-N` needs none.
