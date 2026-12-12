# 0205. Developer ID signing and notarization

- Status: Accepted (the author, 2026-11-30), amended by 0206, by the author on 2026-12-01
  (`just install-devid`) and on 2026-12-02 (`just dist` with the browser), and by
  [ADR 0212](0212-a-dist-updates-itself.md) (`OSO_DIST_NUMBER`) and by
  [ADR 0266](0266-shipping-a-cef-we-build-ourselves.md) (a self-built CEF) and by
  [ADR 0272](0272-building-the-dist-on-the-authors-macbook.md) (the build on the author's MacBook), and by the author on
  2026-12-12 (a smoke run of the zip); step 1 (the hardened runtime on every install) built;
  step 2 (`just dist`) built
- Date: 2026-11-30

## Context

`just install` signs `~/Applications/oso.app` with `oso local signing`, a self-signed
certificate the person makes once, or ad hoc (`OSO_SIGN_IDENTITY=-`), with no hardened runtime
and no entitlements ([ADR 0187](0187-oso-starts-as-a-macos-app.md)). That keeps Files & Folders
grants across rebuilds on one Mac, but nothing else trusts the signature: Gatekeeper refuses
the app on another Mac, and programs that check who signed an app, such as a password
manager's list of browsers, cannot tell oso from any program signed the same way.

The author is in the Apple Developer Program, so oso can be signed with a Developer ID and
notarized. Notarization needs the hardened runtime, a secure timestamp and no
`get-task-allow` entitlement.

What the hardened runtime would forbid, oso does not do. The bundle holds one Mach-O,
`Contents/MacOS/oso`; libghostty-vt and the grammars' C are linked in statically
([ADR 0120](0120-the-terminal.md)), and the binary links only `/usr/lib` and `/System`
libraries. Nothing in it makes code at run time (the `regex` crate, tree-sitter and
libghostty-vt have no JIT; Metal compiles shaders in a system service). oso receives Apple
Events (the reason for a quit, in the window layer) but never sends one, and it never opens the
microphone ([ADR 0175](0175-dictation-through-typewhisper.md); the audio-input entitlement that
[ADR 0129](0129-dictation.md) foresaw went with it). Children are programs with signatures of
their own, so the parent's runtime does not bind them.

## Decision

### Signing

- Every signature `just install` makes has the hardened runtime (`--options runtime`), whatever
  signs it: the local certificate, a Developer ID or ad hoc. So the person's, another
  machine's and a session's ad-hoc check run under the same rules.
- **No entitlements.** The install checks that the signature has the runtime flag and no
  entitlements, and fails otherwise. Adding one needs an amendment of this ADR.
- The identity is still `OSO_SIGN_IDENTITY`, by default `oso local signing`; `-` signs ad hoc.
  The author sets it to their Developer ID Application identity (its name or its SHA-1) in
  their own shell profile. Nothing looks through the keychain for a Developer ID on its own.
- **The bundle is signed once, as a whole, without `--deep`,** as it holds one Mach-O. If a
  helper, an XPC service or a framework is ever added, each is signed by itself from the inside
  out, and the bundle last.
- An install has no timestamp (`--timestamp=none`): it is not notarized and signs offline. A
  binary built on the person's Mac has no quarantine, so Gatekeeper does not look at it.
- Nothing printed names the identity. A Developer ID's name holds the person's name and Team
  ID, so the install says only the kind of signature (ad hoc, a Developer ID or a certificate of
  the person's own), read from the bundle's signature. When the identity is missing, the error
  names `OSO_SIGN_IDENTITY`, not its value.
- The repository holds no identity name and no Team ID.

### Distribution (step 2)

- `just dist` makes `target/dist/oso-<version>-arm64.zip`, for Apple silicon only. It shares
  the bundle's assembly with `just install`, never touches the installed app, and refuses a
  dirty tree.
- It needs a Developer ID identity, and signs with `--options runtime --timestamp`.
- It notarizes with `xcrun notarytool submit --keychain-profile "$OSO_NOTARY_PROFILE" --wait`.
  The profile holds an App Store Connect API key, which the author stores once with
  `xcrun notarytool store-credentials`. Credentials are passed only by profile name, never on a
  command line or in the environment. If notarization fails, its log is saved under
  `target/dist`, not printed.
- It staples the ticket to the app, checks it with `xcrun stapler validate` and
  `spctl --assess`, zips the stapled app again with `ditto`, and prints the SHA-256.
- The author runs `just dist` by hand. A session never runs it, nor a Developer ID
  `just install`, since both use the author's keychain. A session checks with `OSO_SIGN_IDENTITY=-`
  and a scratch directory and app.

#### As built (step 2, 2026-12-01)

- **Without the browser** (superseded on 2026-12-02 by the amendment below): `just dist` builds oso as `just release` does, with no `browser`
  feature, and refuses `OSO_BROWSER`. Giving a browser build to other people needs decisions of
  its own (the CEF builds list, signing CEF's updates on a Mac without the author's key), which
  the author has put off.
- **Shared assembly:** `packaging/macos/app-bundle.sh` holds what the install and the dist
  share: the build's prerequisites (`needs`), the bundle (`assemble`), signing it as a whole
  (`sign`, with no timestamp or a secure one), the check (`check`: a strict verify, one Mach-O,
  the runtime, no entitlements) and the kind of signature (`kind`). An install with the browser
  still signs and checks through `browser-bundle.sh`.
- **Refusals first:** the recipe refuses a Mac that is not Apple silicon, `OSO_BROWSER`, an
  unset, ad-hoc or `oso local signing` identity, an unset `OSO_NOTARY_PROFILE` and a tree with
  changes, all before it reads the keychain. As `OSO_SIGN_IDENTITY` may be a SHA-1, whether it
  is a Developer ID is read from the signature it made, which must be one.
- **Checks on the way:** the binary must be arm64 alone (`lipo -archs`), and the tree still
  clean after the build. After stapling, `xcrun stapler validate` and `spctl --assess` must
  pass, and spctl must call the app's source "Notarized Developer ID"; spctl's output names the
  identity, so only that line is read.
- **Notarization:** `notarytool submit --wait --output-format json`, its answer kept in the
  work directory. Unless its status is `Accepted`, Apple's log is saved as
  `target/dist/notary-<id>.json`, or what notarytool said as `target/dist/notary-submit.err`
  when nothing was submitted, and the recipe fails naming the file.
- **Output:** `target/dist/oso-<version>-arm64.zip` and `<zip>.sha256`; the work directory goes.
- **The install's keychain check** now reads `security find-identity` into a variable before
  `grep -q`, as `grep -q` ending a pipeline early under `pipefail` could make a present identity
  read as missing.

### Amendment: `just install-devid` (the author, 2026-12-01)

- `just install-devid [DIR] [APP]` is the author's one command for their own install: it runs
  `just install` with `OSO_BROWSER=1` and the identity below, on macOS only.
- Only when the author types it does it look through the keychain: it reads
  `security find-identity -v -p codesigning` and takes the one "Developer ID Application"
  identity listed, by its SHA-1. With none, or more than one, it stops; for more than one it
  lists their SHA-1s and asks for `OSO_SIGN_IDENTITY`. An `OSO_SIGN_IDENTITY` that is set is
  used as it is, and the keychain is not searched. `just install` and `just dist` still never
  search it.
- It prints the SHA-1 it signs with, never the name, which holds the author's name and Team ID.
  The SHA-1 also tells apart two identities of the same name, which a renewed certificate leaves.
- The picking is `packaging/macos/developer-id.sh pick`, which reads that output on stdin, so
  `just script-tests` (part of `just ci`) tests it on sample text, with no keychain.

### Amendment: `just dist` with the browser (the author, 2026-12-02)

The author's work Mac is managed: it cannot hold the Developer ID key, and 1Password's desktop
app refuses a browser signed any other way, so it needs a notarized oso with CEF made on another
Mac. The author chose that every `just dist` has the browser; a dist without it is no longer
made.

- **Always with the browser:** `just dist` builds `oso` and `oso-browser-helper` with the
  `browser` feature, as `OSO_BROWSER=1 just install` does, and puts CEF's framework and the two
  helpers in the bundle through `browser-bundle.sh`. `OSO_BROWSER` unset or `1` changes nothing;
  any other value is refused. A dist must hold a framework.
- **Its CEF, fetched afresh:** never one from the state directory. `browser-bundle.sh fetch
  WORK` fetches the builds list as `verified` does, takes the newest build whose API range holds
  oso's API version, and warns when the newest stable build no longer serves it (oso then needs
  a raised pin). It fetches that build's tarball from the list's address, which must be the
  one made from its version, with `/usr/bin/curl` under the list's rules (HTTPS only, no
  redirect followed, at most the size the list gives, 15 minutes). It checks the size and
  SHA-256 against the line, and takes the framework out as `verified` does. The recipe reads and
  writes no state directory, so the Mac that builds it needs no oso state, and a `bad` mark
  there decides nothing.
- **Signing:** `browser-bundle.sh sign` takes `none` or `secure`, as `app-bundle.sh sign`
  does. `just dist` signs with `secure`, so every Mach-O has the hardened runtime and a secure
  timestamp. The order is from the inside out, still without `--deep`: the framework's
  libraries, the framework, both helpers, then the app. The entitlements are the Developer ID
  column of ADR 0206's table: none for `oso` and `oso Helper`, `allow-jit` for
  `oso Helper (Renderer)`, and never `disable-library-validation`. When codesign fails, what it
  says is printed with the identity left out, in both scripts.
- **Checks:** both binaries are arm64 alone. After signing come `codesign --verify --strict
  --deep` and `browser-bundle.sh check`: every Mach-O is one of those signed, and each has the
  runtime and exactly its entitlements. The kind read from the app's and the framework's
  signatures must be a Developer ID. Notarizing, stapling, `stapler validate`, spctl's
  "Notarized Developer ID" and the zip with its SHA-256 are as before.
- **A dist marks itself:** `Contents/Resources/distribution`, one line, `1`, sealed with the
  bundle. Only `just dist` writes it; `just install` and `just dev-bundle` never do.
- **oso's CEF updater in a dist** (ADR 0206, "Updates and signing"): it could sign a new
  framework only with the key that signed the app, which a Mac running a dist does not hold,
  and that signature would have neither a timestamp nor a ticket. So in a bundle that holds
  `distribution`, the daily check and `browser-update-check` read the list only: no build is
  fetched or kept, nothing is asked, and `browser-update-install` says that this install is
  updated as a whole app. The report goes by the bundle's `cef-version`. When a newer build
  serves oso's API version, `*Messages*` says that a newer oso build is needed for it, louder
  from the 7th day after that build was listed, as for a build left behind. When the newest
  build no longer serves it, it says that oso itself needs updating. The extensions are still
  checked, as they live in the state directory, not in the signed bundle.
- **Size:** the bundle is about 400 MB, so zipping, uploading and notarizing take longer than
  without the browser, and the work directory holds about 1 GB while the recipe runs.
- **Who runs it** is unchanged: the author, by hand. Where it is built (a macOS user of its own
  on the author's Mac mini, which alone holds the key) is
  [ADR 0210](0210-building-the-distribution-on-the-mac-mini.md); how a build reaches a dist
  install, and how a dist updates itself, are in new ADRs, to come.

#### As built (2026-12-02)

- `browser-bundle.sh fetch` and `verified` share the list's reading (`listed`: every line in
  its format, exactly one line for the version, its address made from it, its API range holding
  oso's) and the tarball's check (`matches`). `fetch` holds curl to the list's size with
  `ulimit -f` as well as `--max-filesize`, which a body of no length passes.
- In oso, `oso_browser::update::is_distribution` reads the mark: a file, not a link, at
  `Contents/Resources/distribution`. A check made for such a bundle tries no build, `waiting`
  offers none, and `stage` refuses before anything else, so `browser-update-install` says why
  (`update::DISTRIBUTION_SAYS`). `Report::whole_app` tells the UI to word a build left behind as
  one a newer oso build brings.
- **New public items:** `oso_browser::update::{is_distribution, DISTRIBUTION_SAYS}` and
  `Report::whole_app`.

### Amendment: a smoke run of the zip (the author, 2026-12-12)

The signature, the ticket and Gatekeeper's verdict say the zip is the one signed, not that
the app starts: a framework left out or a library named by a path that leads nowhere would
show only on the person's Mac. So `just dist`, after zipping the stapled app and before the
zip goes into `target/dist`, runs `app-bundle.sh smoke` on the zip, and a failure stops the
dist there, so the dist build leaves no zip to publish:

- It checks the zip as `check-zip` does and unpacks it as an install does (`ditto -x -k` with
  no resource forks, extended attributes, quarantine or ACLs) into a new scratch directory,
  which goes whatever the end. The zip must hold `oso.app` alone.
- **Files:** `oso`, the view helper, `Info.plist`, the icon, `cef-version`, `cef-source`,
  `distribution`, both helper apps' executables and `Info.plist`, and the CEF framework's
  library and `Libraries/libcef_sandbox.dylib`, the files oso and the helpers open. Other files
  of the framework are CEF's to name, and Chromium reports their lack only when the browser
  starts.
- **Libraries:** every library each Mach-O names (`otool -l`: `LC_LOAD_DYLIB` and its weak,
  re-export, upward and lazy kinds) is under `/usr/lib/` or `/System/Library/`, or a file
  inside the app, through `@loader_path`, `@executable_path` (oso's or a helper app's folder)
  or `@rpath` (the Mach-O's own `LC_RPATH`s and the executables'). This reaches the framework
  and the helpers, which no run below loads. otool reads each from its input, as it takes a
  path ending in `)`, such as `oso Helper (Renderer)`'s, for a member of an archive.
- **Runs:** `oso --help` must print the usage and end with 0, `oso shell-integration zsh` must
  print a script and end with 0, and the view helper, with no channel at descriptor 3, must end
  with its own status 2, so its code ran before any sandbox. Each runs under `env -i` with only
  a scratch `HOME`, `OSO_STATE_DIR`, `XDG_CONFIG_HOME`, `CLAUDE_CONFIG_DIR` and `TMPDIR`,
  `PATH=/usr/bin:/bin` and `LANG=C`, with no input and descriptor 3 closed, for at most 30 s,
  and the scratch folders must still be empty afterwards. A failure says how the run ended
  (its status, the signal, or the limit) and the first 20 lines of its error output, where
  the loader names a library it cannot find.
- It checks no signature, which the recipe has checked by then, and loads no CEF: oso opens
  the framework only when a browser pane opens. Loading it from no window would take a command
  of oso's own, left to a later decision.
- `dist-publish.sh` runs the same smoke before it publishes (ADR 0211).
- `app-bundle-test.sh` tests it on bundles of stand-ins it compiles with `cc`: a whole app; a
  missing file of four kinds; a library named by `@rpath` and not shipped, by oso and by the
  renderer helper, and shipped; one by
  an absolute path outside the system; `--help` that fails, crashes, or hangs; a view helper
  that does not stop for want of its channel; a run that writes into its home; a zip with more
  than `oso.app`; the caller's environment and descriptor 3, which a run must not see; and the
  scratch directory gone after a pass and a failure. The smoke runs under the system's bash
  3.2, which the dist build's PATH gives. By hand it passed on a zip of a local release
  build (oso, the view helper and the browser helper, signed ad hoc, a stand-in framework), with
  Xcode's otool and the Command Line Tools'.

### CI

- CI neither signs nor notarizes, and no certificate or API key is kept in GitHub secrets. A
  release workflow, if one comes, needs its own decision.

## Changes to accepted ADRs

- [ADR 0187](0187-oso-starts-as-a-macos-app.md), "The bundle (step 2)": "No hardened runtime."
  Now every install has the hardened runtime and no entitlements, and `OSO_SIGN_IDENTITY` may
  name a Developer ID.
- [ADR 0206](0206-a-browser-in-a-pane-through-cef.md), "Updates and signing": "A distribution
  with CEF to others is left for later." Now `just dist` always has CEF, signed as the Developer
  ID column says and with a secure timestamp, and oso's CEF updater in a dist only reads the
  list and says when a newer oso build is needed.

## Consequences

- A Developer ID install keeps one designated requirement that names the Team ID, not one
  certificate, so it survives a renewed certificate and holds on every Mac the author signs on.
  Moving from `oso local signing` to a Developer ID asks the Files & Folders questions once
  more.
- No library can be injected into an installed oso, and no debugger can attach to it. Debugging
  uses dev builds, as before.
- Notarized zips can be given to other people, whom Gatekeeper then lets open oso.
- The signature of a distributed oso names the author and the Team ID, as every Developer ID
  signature does.

## Alternatives considered

- **The hardened runtime only for a Developer ID:** the builds other people and sessions make
  would then run without the rules the author's runs under, and a problem only the runtime
  causes would show up first on the author's Mac.
- **Notarizing every install:** slower, online, and a local build has no quarantine for
  Gatekeeper to check. `OSO_NOTARIZE=1` can be added if a program turns out to need it.
- **A dmg:** a zip needs no extra tool and is what notarytool takes directly. A dmg can come
  later.
- **A universal binary:** needs x86_64 builds of Zig's libghostty-vt and `lipo`; the author's
  Macs are Apple silicon.
- **An app-specific password for notarytool:** an API key is scoped, can be revoked by itself and
  does not stand for the Apple ID.
- **Choosing a Developer ID from the keychain when there is one:** reads the keychain more and
  makes the identity depend on what a Mac holds. The amendment above lets only
  `just install-devid`, which the author types, do so, and only when there is exactly one.
