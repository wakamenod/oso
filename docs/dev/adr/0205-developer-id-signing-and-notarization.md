# 0205. Developer ID signing and notarization

- Status: Accepted (the author, 2026-11-30), amended by 0206 and by the author on 2026-12-01
  (`just install-devid`); step 1 (the hardened runtime on every install) built;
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

- **Without the browser:** `just dist` builds oso as `just release` does, with no `browser`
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

### CI

- CI neither signs nor notarizes, and no certificate or API key is kept in GitHub secrets. A
  release workflow, if one comes, needs its own decision.

## Changes to accepted ADRs

- [ADR 0187](0187-oso-starts-as-a-macos-app.md), "The bundle (step 2)": "No hardened runtime."
  Now every install has the hardened runtime and no entitlements, and `OSO_SIGN_IDENTITY` may
  name a Developer ID.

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
