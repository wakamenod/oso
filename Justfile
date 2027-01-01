# oso Editor — Justfile
# Usage: just <recipe>  /  List all recipes: just (no arguments)

# Nightly toolchain for rustdoc JSON, used only by the public API snapshots
# (ADR 0038). cargo-public-api 0.52 needs nightly-2025-11-22 or later; CI
# pins both. `just ci` never needs nightly.
nightly := "nightly-2026-05-25"
cargo_public_api := "0.52.0"
# Snapshots are taken for one target so that they read the same on every OS.
api_target := "x86_64-unknown-linux-gnu"
api_crates := "oso-core oso-platform oso-render oso-syntax oso-term oso-lsp oso-dap oso-browser oso-view oso-device oso-session-host"
# oso's own macOS window layer and the browser exist only there, so oso-platform and
# oso-browser also have a snapshot taken for macOS, on macOS (ADR 0070, ADR 0206).
api_macos_target := "aarch64-apple-darwin"
api_macos_crates := "oso-platform oso-browser"
# Benchmarks build with the dev feature, so they keep out of target/release,
# where the release binary lives (ADR 0046).
perf_target := "target/perf-build"
# `perf-remote` builds both sides here, apart from those, with the features asked for, the
# base's own if given.
perf_remote_target := "target/perf-remote"
# The view helper, built beside oso in a cargo invocation of its own, so that its decoders
# never unify into oso (ADR 0231): oso looks for it next to its own executable. `just dev`'s
# rebuilds are oso's alone, so a change to the helper needs `just dev` started again.
view_helper_build := "cargo build --locked --quiet -p oso-view-helper --features oso-view-helper/helper"
# A native session's host, built beside a dev oso in a cargo invocation of its own, as the view
# helper is (ADR 0312, step 3b): for `[sessions] host`, on unless false (step 7b), and the e2e
# flows that start native sessions. `just dev`'s rebuilds are oso's alone, so a change to the host needs
# `just dev` started again.
session_host_build := "cargo build --locked --quiet -p oso-session-host"
# This just, for a recipe that runs another one: a word for the shell, as the path may hold a
# space or a quote. On Windows its `\` become `/`, which Git Bash surely takes for a path.
just := quote(if os_family() == "windows" { replace(just_executable(), '\', '/') } else { just_executable() })
# `e2e-remote` builds here, apart from target/debug, which the hook's `just ci` rebuilds
# without the dev feature, so builds may go on during a run.
e2e_remote_target := "target/e2e-remote"
# Says how many Mach ports macOS's WindowServer holds, and with `check` refuses a run that opens
# windows when they are too many, as macOS would then kill it and end every login (ADR 0049).
# It does nothing on other systems.
window_server_ports := ".github/scripts/window-server-ports.sh"
# The whole test run stays within this on the author's Mac (ADR 0037).
test_budget_s := "30"
# The design health report lists this many surviving mutants.
mutants_listed := "100"

# Default: show the recipe list
default:
    @just --list --unsorted

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# Build
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Debug build
build:
    cargo build --locked --workspace

# Release build (with optimizations)
release:
    cargo build --locked --workspace --release

# The copy is renamed into place, so a running oso keeps the binary it started with
# (docs/user/daily-use.md). Shell profiles are left alone. On macOS the binary goes into
# `app`, by default ~/Applications/oso.app, signed, and `dir`/oso links to it (ADR 0187).
# With OSO_BROWSER=1, on macOS, it builds the browser too, and puts its helpers and the newest
# CEF kept in the state directory into the bundle, extracted afresh from a copy of its tarball
# once the builds list, fetched now, has its size and SHA-256 (ADR 0206).
# Build the release binary as `just release` does and install it in `dir`, on macOS as `app`
install dir="" app="":
    #!/usr/bin/env bash
    set -euo pipefail
    os=$(uname -s)
    case "$os" in
        Darwin|Linux) ;;
        *) echo "error: just install supports macOS and Linux only, for now"; exit 1;;
    esac
    dir="{{dir}}"
    dir="${dir:-$HOME/.local/bin}"
    app="{{app}}"
    if [ "$os" = Darwin ]; then
        app="${app:-$HOME/Applications/oso.app}"
        case "$app" in
            *.app) ;;
            *) echo "error: $app does not end in .app"; exit 1;;
        esac
        [ ! -L "$app" ] || { echo "error: $app is a symbolic link"; exit 1; }
        [ ! -e "$app" ] || [ -d "$app/Contents" ] || [ -z "$(ls -A "$app")" ] \
            || { echo "error: $app is there and is not an app bundle"; exit 1; }
        [ ! -d "$app/Contents/MacOS/oso" ] && [ ! -d "$app/Contents/Info.plist" ] \
            || { echo "error: $app holds a directory where a file goes"; exit 1; }
        # The copy oso keeps to roll back a CEF update (ADR 0206, B7b) would hold an older oso
        # once this install replaces the bundle: it goes only when asked, and only if it is oso's.
        if [ -e "$app.new" ] || [ -L "$app.new" ]; then
            if [ "${OSO_DROP_ROLLBACK:-}" != 1 ]; then
                echo "error: $app.new is there: the copy oso keeps to roll back a CEF update"
                echo "  Move it away, or set OSO_DROP_ROLLBACK=1 to delete it."
                exit 1
            fi
            id=""
            if [ ! -L "$app.new" ] && [ -f "$app.new/Contents/Info.plist" ]; then
                id=$(plutil -extract CFBundleIdentifier raw -o - "$app.new/Contents/Info.plist" 2>/dev/null || true)
            fi
            [ "$id" = io.github.wakamenod.oso ] \
                || { echo "error: $app.new is not an oso bundle, so it is left alone"; exit 1; }
            rm -rf "$app.new"
            echo "deleted $app.new, the copy kept to roll back a CEF update"
        fi
        # `-` signs ad hoc (CI, other machines). Anything else, the local certificate or a
        # Developer ID (ADR 0205), must be in the keychain now, before the long build; this only
        # lists identities. A name that is set is not printed: a Developer ID's holds the Team ID.
        identity="${OSO_SIGN_IDENTITY:-oso local signing}"
        identities=""
        [ "$identity" = - ] || identities=$(security find-identity -v -p codesigning)
        if [ "$identity" != - ] && ! grep -qF -- "$identity" <<< "$identities"; then
            if [ -n "${OSO_SIGN_IDENTITY:-}" ]; then
                echo "error: no code signing identity that OSO_SIGN_IDENTITY names in the keychain"
            else
                echo "error: no code signing identity \"$identity\" in the keychain"
            fi
            echo "  Make the self-signed certificate once, as \"Install\" in docs/user/daily-use.md says:"
            echo "  Keychain Access › Certificate Assistant › Create a Certificate…, name \"oso local signing\","
            echo "  Self-Signed Root, Code Signing, 3650 days; then Trust › Code Signing: Always Trust."
            echo "  Or set OSO_SIGN_IDENTITY to another identity, or to - to sign ad hoc."
            exit 1
        fi
        # Before the long build too: a session's host that runs from the app must be kept aside
        # (ADR 0320), or the install stops.
        packaging/macos/kept-host.sh check "$app"
    elif [ -n "$app" ]; then
        echo "error: an app bundle is macOS only"; exit 1
    fi
    browser="${OSO_BROWSER:-}"
    case "$os:$browser" in
        *:) ;;
        Darwin:1) ;;
        Darwin:*) echo "error: OSO_BROWSER is 1 or unset"; exit 1;;
        *) echo "error: the browser is macOS only (ADR 0206)"; exit 1;;
    esac
    unset identities
    # The tarballs and the Zig that oso-term's build script needs (ADR 0120); it says the same,
    # but only after a long build.
    packaging/macos/app-bundle.sh needs
    if [ -n "$browser" ]; then
        # Only these two crates, so that no other crate's feature unifies with the browser's.
        built=$(cargo build --locked --release -p oso -p oso-browser-helper \
            --features oso/browser,oso-browser-helper/browser --message-format=json-render-diagnostics)
        helper=$(sed -n 's|.*"executable":"\([^"]*/oso-browser-helper\)".*|\1|p' <<< "$built" | tail -n 1)
        [ -f "$helper" ] || { echo "error: cargo reported no oso-browser-helper binary"; exit 1; }
        bin=$(sed -n 's|.*"executable":"\([^"]*/oso\)".*|\1|p' <<< "$built" | tail -n 1)
        unset built
        cef=$(packaging/macos/browser-bundle.sh newest)
    else
        bin=$(cargo build --locked --workspace --release --message-format=json-render-diagnostics \
            | sed -n 's|.*"executable":"\([^"]*/oso\)".*|\1|p' | tail -n 1)
    fi
    [ -f "$bin" ] || { echo "error: cargo reported no oso binary"; exit 1; }
    # The view helper that decodes pictures in its sandbox, in a cargo invocation of its own, so
    # that its decoders' features never reach oso's build (ADR 0231): on macOS, and on Linux on
    # x86_64 and aarch64, where it has a sandbox (ADR 0251). Elsewhere none is installed, and oso
    # starts none.
    view_helper=""
    case "$os:$(uname -m)" in
        Darwin:* | Linux:x86_64 | Linux:aarch64)
            view_helper=$(cargo build --locked --release -p oso-view-helper \
                --features oso-view-helper/helper --message-format=json-render-diagnostics \
                | sed -n 's|.*"executable":"\([^"]*/oso-view-helper\)".*|\1|p' | tail -n 1)
            [ -f "$view_helper" ] || { echo "error: cargo reported no oso-view-helper binary"; exit 1; }
            ;;
    esac
    # A native session's host (ADR 0312), in a cargo invocation of its own too, so that what oso
    # asks of oso-platform never reaches it: on macOS alone, as nothing starts one on Linux
    # before it has its sandbox (ADR 0312, step 8).
    session_host=""
    if [ "$os" = Darwin ]; then
        session_host=$(cargo build --locked --release -p oso-session-host \
            --message-format=json-render-diagnostics \
            | sed -n 's|.*"executable":"\([^"]*/oso-session-host\)".*|\1|p' | tail -n 1)
        [ -f "$session_host" ] || { echo "error: cargo reported no oso-session-host binary"; exit 1; }
        # The device helper (ADR 0357), in one of its own as well, with its framework calls.
        device_helper=$(cargo build --locked --release -p oso-device-helper \
            --features oso-device-helper/helper --message-format=json-render-diagnostics \
            | sed -n 's|.*"executable":"\([^"]*/oso-device-helper\)".*|\1|p' | tail -n 1)
        [ -f "$device_helper" ] || { echo "error: cargo reported no oso-device-helper binary"; exit 1; }
    fi
    commit=$(git describe --always --dirty 2>/dev/null || echo unknown)
    crate=$(cargo pkgid --locked -p oso | sed 's/.*[#@]//')
    mkdir -p "$dir"
    dir=$(cd "$dir" && pwd)
    # `mv` would move into a directory, or through a link to one, instead of replacing it.
    [ ! -d "$dir/oso" ] || { echo "error: $dir/oso is a directory"; exit 1; }
    if [ "$os" = Darwin ]; then
        mkdir -p "$(dirname "$app")"
        app="$(cd "$(dirname "$app")" && pwd)/$(basename "$app")"
        # The new bundle is put together beside the old one, so each part is renamed in.
        stage=$(mktemp -d "$(dirname "$app")/.oso.install.XXXXXX")
        trap 'rm -rf "$stage"' EXIT
        new=$stage/oso.app
        # Shared with `just dist` (ADR 0205).
        packaging/macos/app-bundle.sh assemble "$new" "$bin" "$crate" "$stage" "$view_helper" \
            "$session_host" "$device_helper"
        if [ -n "$browser" ]; then
            framework=""
            if [ -n "$cef" ]; then
                framework=$(packaging/macos/browser-bundle.sh verified "$cef" "$stage/cef")
            fi
            packaging/macos/browser-bundle.sh assemble "$new" "$helper" "$crate" ${framework:+"$framework"}
        fi
        # The hardened runtime with no entitlements, whatever signs it (ADR 0205). No timestamp:
        # an install is not notarized, and signs offline. With the browser, the bundle is signed
        # from the inside out, each Mach-O with the entitlements of ADR 0206's table.
        if [ -n "$browser" ]; then
            # Extended attributes, such as Finder information, make codesign refuse the bundle.
            xattr -cr "$new"
            packaging/macos/browser-bundle.sh sign "$new" "$identity" none >/dev/null
            codesign --verify --strict "$new"
            details=$(codesign --display --verbose=1 "$new" 2>&1)
            grep -Eq '^CodeDirectory .* flags=0x[0-9a-f]+\([^)]*runtime' <<< "$details" \
                || { echo "error: the signature has no hardened runtime"; exit 1; }
            packaging/macos/browser-bundle.sh check "$new"
        else
            packaging/macos/app-bundle.sh sign "$new" "$identity" none >/dev/null
            packaging/macos/app-bundle.sh check "$new"
        fi
        # Part by part, so a running oso keeps its binary (the old file stays while it runs)
        # and the Dock keeps the bundle's path. Directories are swapped through an aside name,
        # since `mv` onto a directory would move into it. A bundle without the browser has no
        # Frameworks, so one left by a browser install goes.
        mkdir -p "$app/Contents/MacOS"
        # First, so that an install that cannot keep the old host stops with nothing replaced. A
        # host that runs must keep the file it started from on disk, or the new oso cannot prove
        # and attach it (ADR 0312), so the file is moved aside, not written over (ADR 0320). The
        # view helper needs none of this: no one proves it, and it ends with the oso it draws for.
        kept=$(packaging/macos/kept-host.sh keep "$app")
        mv -f "$new/Contents/MacOS/oso-session-host" "$app/Contents/MacOS/oso-session-host"
        # A running oso keeps its own binary but starts this helper at its next picture. If the
        # protocol changed between the two builds, the helper refuses or breaks off each request,
        # and oso shows no picture until it is started again (ADR 0231).
        mv -f "$new/Contents/MacOS/oso-view-helper" "$app/Contents/MacOS/oso-view-helper"
        # The same holds for the device helper and a device's next live picture (ADR 0357).
        mv -f "$new/Contents/MacOS/oso-device-helper" "$app/Contents/MacOS/oso-device-helper"
        mv -f "$new/Contents/MacOS/oso" "$app/Contents/MacOS/oso"
        mv -f "$new/Contents/Info.plist" "$app/Contents/Info.plist"
        for part in Resources Frameworks _CodeSignature; do
            rm -rf "$app/Contents/.$part.old"
            [ ! -e "$app/Contents/$part" ] || mv "$app/Contents/$part" "$app/Contents/.$part.old"
            [ ! -e "$new/Contents/$part" ] || mv "$new/Contents/$part" "$app/Contents/$part"
            rm -rf "$app/Contents/.$part.old"
        done
        rm -rf "$stage"
        trap - EXIT
        # LaunchServices caches the Info.plist, LSEnvironment included.
        frameworks=/System/Library/Frameworks/CoreServices.framework/Frameworks
        "$frameworks/LaunchServices.framework/Support/lsregister" -f "$app"
        plutil -lint -s "$app/Contents/Info.plist"
        codesign --verify --strict "$app" \
            || { echo "error: $app does not verify; remove what the install did not put there"; exit 1; }
        # One binary: `oso` from a shell runs the bundle's, so both are the same program.
        tmp=$(mktemp "$dir/.oso.install.XXXXXX")
        trap 'rm -f "$tmp"' EXIT
        ln -sf "$app/Contents/MacOS/oso" "$tmp"
        mv -f "$tmp" "$dir/oso"
        trap - EXIT
        # What kind of signature, read from the bundle; never the name, which for a Developer ID
        # holds the person's name and Team ID.
        case "$(packaging/macos/app-bundle.sh kind "$app")" in
            ad-hoc) signed="ad hoc" ;;
            developer-id) signed="with a Developer ID" ;;
            *) signed="with a certificate of your own" ;;
        esac
        echo "installed oso $crate ($commit) as $app, signed $signed, linked from $dir/oso"
        # Those of earlier installs that no session uses any more.
        packaging/macos/kept-host.sh sweep
        if [ -n "$kept" ]; then
            echo "native sessions run on from the oso before ($kept of its session hosts); its session host is kept until they end"
            if [ "$signed" = "ad hoc" ]; then
                echo "  but an oso signed ad hoc cannot attach them after a restart or a crash: end them first"
            else
                echo "  the new oso attaches them if the same certificate signed both"
            fi
        fi
        if [ -n "$browser" ] && [ -n "$cef" ]; then
            echo "with the browser and CEF $(basename "$cef")"
        elif [ -n "$browser" ]; then
            echo "with the browser but no CEF: the browser says it needs one; \`just cef-unpack\` puts one where this takes it"
        fi
    else
        # The helper first, beside oso, where oso looks for it (ADR 0251): a running oso starts
        # this one at its next picture, as on macOS.
        if [ -n "$view_helper" ]; then
            [ ! -d "$dir/oso-view-helper" ] || { echo "error: $dir/oso-view-helper is a directory"; exit 1; }
            tmp=$(mktemp "$dir/.oso-view-helper.install.XXXXXX")
            trap 'rm -f "$tmp"' EXIT
            cp "$view_helper" "$tmp"
            chmod 755 "$tmp"
            mv -f "$tmp" "$dir/oso-view-helper"
            trap - EXIT
        fi
        tmp=$(mktemp "$dir/.oso.install.XXXXXX")
        trap 'rm -f "$tmp"' EXIT
        cp "$bin" "$tmp"
        chmod 755 "$tmp"
        mv -f "$tmp" "$dir/oso"
        trap - EXIT
        echo "installed oso $crate ($commit) at $dir/oso${view_helper:+, with oso-view-helper beside it}"
    fi
    case ":$PATH:" in
        *":$dir:"*) ;;
        *) echo "note: $dir is not on PATH; add it there, or run $dir/oso";;
    esac

# The author's install (ADR 0205): `just install` with OSO_BROWSER=1, signed with the one
# "Developer ID Application" identity in the keychain, or the one OSO_SIGN_IDENTITY names. Only
# the person runs it: it reads their keychain. It prints the SHA-1, never the name.
# Install as `just install DIR APP` does, with the browser, signed with your Developer ID
[positional-arguments]
install-devid dir="" app="":
    #!/usr/bin/env bash
    set -euo pipefail
    [ "$(uname -s)" = Darwin ] || { echo "error: just install-devid is macOS only"; exit 1; }
    identity="${OSO_SIGN_IDENTITY:-}"
    if [ -n "$identity" ]; then
        echo "signing with the identity OSO_SIGN_IDENTITY names"
    else
        identities=$(security find-identity -v -p codesigning)
        identity=$(packaging/macos/developer-id.sh pick <<< "$identities")
        unset identities
        echo "signing with the Developer ID Application identity $identity"
    fi
    OSO_SIGN_IDENTITY="$identity" OSO_BROWSER=1 {{just}} install "$1" "$2"

# The author's step after the dist user built dist-N (ADR 0211, ADR 0272): takes its zip over
# ssh from OSO_DIST_HOST (dist@oso-dist, the build's own sshd on 127.0.0.1), checks it again
# here, and publishes it to the private repository OSO_DIST_REPOSITORY (OWNER/NAME) with the
# person's own gh login, adding it to dists.txt.
# Publish dist-N, built by the dist user, to the private repository of dists
[positional-arguments]
dist-publish n:
    packaging/macos/dist-publish.sh publish "$1"

# The author's step for dev installs (ADR 0271): the self-built CEF tarballs that COMMIT's
# packaging/cef/self-builds.txt lists (origin/main, fetched now, by default) from
# OSO_CEF_TARBALLS to the private repository OSO_DIST_REPOSITORY as release assets, each
# checked against its line and added to cef-self.txt, with the person's own gh login. It
# skips what is published already; `just dist-release` runs it too.
# Publish the self-built CEF that main lists to the private repository, for dev installs
[positional-arguments]
cef-self-publish commit="":
    packaging/macos/dist-publish.sh cef "$1"

# The author's one command after a merge (ADR 0267, ADR 0272): dist-N from main, in order: the
# tag signed with the author's key (the first prompt), a login key with a passphrase into
# ssh-agent for the run, the self-built CEF the commit lists into /usr/local/oso-dist/cef (one
# `sudo -k`, the author's own password) and into the private repository for dev installs
# (ADR 0271), the tag pushed, `ssh -t OSO_DIST_HOST dist-N` under
# caffeinate (the keychain password), and dist-publish, checking the SHA-256 at each hop. Every
# prompt comes near the start. With no N it picks one and says why; `just dist-release N publish` starts at the
# publish, for a dist-N built already. No password or key is stored or passed.
# Build, sign and publish dist-N from main in one go: CEF install, signed tag, build, publish
[positional-arguments]
dist-release *args:
    packaging/macos/dist-release.sh release "$@"

# For Macs without the author's key: oso.app with the browser and the newest CEF of the builds
# list, signed with the Developer ID that OSO_SIGN_IDENTITY names and a secure timestamp,
# notarized through the notarytool keychain profile OSO_NOTARY_PROFILE names, stapled and
# zipped, the zip then unpacked afresh and started from no window (ADR 0205), with
# OSO_DIST_NUMBER as its build number (ADR 0212). Only the person runs
# it, or the dist user's dist-build.sh for them: it uses their keychain.
# Make target/dist/oso-VERSION-arm64.zip with the browser from a clean tree, signed with a Developer ID and notarized
dist:
    #!/usr/bin/env bash
    set -euo pipefail
    [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] \
        || { echo "error: just dist runs on an Apple silicon Mac only"; exit 1; }
    case "${OSO_BROWSER:-}" in
        "" | 1) ;;
        *) echo "error: just dist always builds oso with the browser (ADR 0205); unset OSO_BROWSER"; exit 1;;
    esac
    # Never ad hoc, never the local certificate: only a Developer ID is notarized. A name or a
    # SHA-1 is taken; the signature says below whether it is a Developer ID.
    identity="${OSO_SIGN_IDENTITY:-}"
    case "$identity" in
        "" | - | "oso local signing")
            echo "error: just dist signs only with a Developer ID: set OSO_SIGN_IDENTITY to your"
            echo "  \"Developer ID Application\" identity's name or SHA-1 (docs/user/daily-use.md)"
            exit 1;;
    esac
    profile="${OSO_NOTARY_PROFILE:-}"
    [ -n "$profile" ] || {
        echo "error: set OSO_NOTARY_PROFILE to the notarytool keychain profile to notarize with"
        echo "  (\`xcrun notarytool store-credentials\`, with an App Store Connect API key)"
        exit 1
    }
    # The build number, the N of the dist-N tag the dist user builds from: a dist install takes
    # only a build whose number is above its own (ADR 0212).
    number="${OSO_DIST_NUMBER:-}"
    [[ "$number" =~ ^[1-9][0-9]{0,8}$ ]] || {
        echo "error: set OSO_DIST_NUMBER to the dist's number, the N of its dist-N tag (ADR 0212)"
        exit 1
    }
    [ -z "$(git status --porcelain)" ] \
        || { echo "error: the tree has changes; just dist builds only a commit"; exit 1; }
    # The keychain is read only now, after every check that needs it not.
    identities=$(security find-identity -v -p codesigning)
    grep -qF -- "$identity" <<< "$identities" \
        || { echo "error: no code signing identity that OSO_SIGN_IDENTITY names in the keychain"; exit 1; }
    unset identities
    packaging/macos/app-bundle.sh needs
    out=target/dist
    mkdir -p "$out"
    work=$(mktemp -d "$out/.work.XXXXXX")
    trap 'rm -rf "$work"' EXIT
    # CEF first, as it may fail: the newest build serving oso's API version, fetched afresh and
    # checked against the builds list, or a newer self-built one that the checkout's
    # packaging/cef/self-builds.txt names, taken from OSO_CEF_SELF_DIR (ADR 0266). No state
    # directory is read, so a `bad` mark decides nothing here.
    framework=$(packaging/macos/browser-bundle.sh fetch "$work/cef")
    # As `OSO_BROWSER=1 just install` builds it: only these two crates, so that no other
    # crate's feature unifies with the browser's, and no dev features.
    built=$(cargo build --locked --release -p oso -p oso-browser-helper \
        --features oso/browser,oso-browser-helper/browser --message-format=json-render-diagnostics)
    bin=$(sed -n 's|.*"executable":"\([^"]*/oso\)".*|\1|p' <<< "$built" | tail -n 1)
    helper=$(sed -n 's|.*"executable":"\([^"]*/oso-browser-helper\)".*|\1|p' <<< "$built" | tail -n 1)
    unset built
    [ -f "$bin" ] && [ -f "$helper" ] || { echo "error: cargo reported no oso or no helper binary"; exit 1; }
    # The view helper in a cargo invocation of its own, so that its decoders' features never
    # reach oso's build (ADR 0231).
    view_helper=$(cargo build --locked --release -p oso-view-helper \
        --features oso-view-helper/helper --message-format=json-render-diagnostics \
        | sed -n 's|.*"executable":"\([^"]*/oso-view-helper\)".*|\1|p' | tail -n 1)
    [ -f "$view_helper" ] || { echo "error: cargo reported no oso-view-helper binary"; exit 1; }
    # The session host in a cargo invocation of its own too (ADR 0312).
    session_host=$(cargo build --locked --release -p oso-session-host \
        --message-format=json-render-diagnostics \
        | sed -n 's|.*"executable":"\([^"]*/oso-session-host\)".*|\1|p' | tail -n 1)
    [ -f "$session_host" ] || { echo "error: cargo reported no oso-session-host binary"; exit 1; }
    # The device helper in a cargo invocation of its own too (ADR 0357).
    device_helper=$(cargo build --locked --release -p oso-device-helper \
        --features oso-device-helper/helper --message-format=json-render-diagnostics \
        | sed -n 's|.*"executable":"\([^"]*/oso-device-helper\)".*|\1|p' | tail -n 1)
    [ -f "$device_helper" ] || { echo "error: cargo reported no oso-device-helper binary"; exit 1; }
    for b in "$bin" "$helper" "$view_helper" "$session_host" "$device_helper"; do
        [ "$(lipo -archs "$b")" = arm64 ] || { echo "error: $b is not for arm64 alone"; exit 1; }
    done
    [ -z "$(git status --porcelain)" ] \
        || { echo "error: the tree changed during the build"; exit 1; }
    commit=$(git rev-parse --short HEAD)
    crate=$(cargo pkgid --locked -p oso | sed 's/.*[#@]//')
    app=$work/oso.app
    packaging/macos/app-bundle.sh assemble "$app" "$bin" "$crate" "$work" "$view_helper" \
        "$session_host" "$device_helper"
    packaging/macos/browser-bundle.sh assemble "$app" "$helper" "$crate" "$framework"
    cef=$(cat "$app/Contents/Resources/cef-version")
    # Where that CEF came from, sealed with the bundle: `cdn`, or `self SHA256` (ADR 0266).
    cp "$work/cef/cef-source" "$app/Contents/Resources/cef-source"
    case $(cat "$app/Contents/Resources/cef-source") in
        cdn) ;;
        # The SHA-256 too, which `just dist-release` checks against the line (ADR 0267).
        self\ *) cef="$cef (self-built, ADR 0266, SHA-256 $(cut -d ' ' -f 2 "$app/Contents/Resources/cef-source"))" ;;
        *) echo "error: the CEF's source is neither cdn nor self"; exit 1;;
    esac
    rm -rf "$work/cef"
    # Only a dist holds this: oso's CEF updater then reads the list only, as a Mac running a
    # dist holds no key to sign a new framework with (ADR 0205).
    printf '1\n' > "$app/Contents/Resources/distribution"
    # The one place a dist's programs differ from an install's: app-bundle.sh says how.
    packaging/macos/app-bundle.sh dist-parts "$app"
    # CFBundleVersion is the build number; CFBundleShortVersionString stays oso's version.
    plutil -replace CFBundleVersion -string "$number" "$app/Contents/Info.plist"
    # Extended attributes, such as Finder information, make codesign refuse the bundle.
    xattr -cr "$app"
    # From the inside out, each Mach-O with the hardened runtime, a secure timestamp and the
    # entitlements of ADR 0206's table for a Developer ID.
    kind=$(packaging/macos/browser-bundle.sh sign "$app" "$identity" secure)
    [ "$kind" = developer-id ] && [ "$(packaging/macos/app-bundle.sh kind "$app")" = developer-id ] \
        || { echo "error: OSO_SIGN_IDENTITY is not a Developer ID Application identity"; exit 1; }
    codesign --verify --strict --deep "$app" 2>/dev/null \
        || { echo "error: $app does not verify"; exit 1; }
    packaging/macos/browser-bundle.sh check "$app"
    # notarytool takes a zip; the ticket is then stapled to the app, which is zipped again.
    packaging/macos/app-bundle.sh zip "$app" "$work/submit.zip"
    echo "notarizing oso $crate ($commit) with CEF $cef; this takes some minutes"
    xcrun notarytool submit "$work/submit.zip" --keychain-profile "$profile" --wait \
        --output-format json > "$work/submit.json" 2> "$work/submit.err" || true
    status=$(plutil -extract status raw -o - "$work/submit.json" 2>/dev/null || true)
    if [ "$status" != Accepted ]; then
        id=$(plutil -extract id raw -o - "$work/submit.json" 2>/dev/null || true)
        if [[ "$id" =~ ^[0-9a-f-]{36}$ ]]; then
            log=$out/notary-$id.json
            xcrun notarytool log "$id" --keychain-profile "$profile" "$log" >/dev/null 2>&1 || true
            echo "error: notarization ended as ${status:-unknown}; its log is in $log"
        else
            cp "$work/submit.err" "$out/notary-submit.err"
            echo "error: notarytool could not submit; what it said is in $out/notary-submit.err"
        fi
        exit 1
    fi
    xcrun stapler staple -q "$app"
    xcrun stapler validate -q "$app"
    # spctl names the identity, so only its verdict is read.
    said=$(spctl --assess --type execute -vv "$app" 2>&1) \
        || { echo "error: Gatekeeper refuses the stapled app"; exit 1; }
    grep -q '^source=Notarized Developer ID$' <<< "$said" \
        || { echo "error: Gatekeeper does not take the app as a notarized Developer ID one"; exit 1; }
    unset said
    name=oso-$crate-arm64.zip
    # No extended attribute goes into the zip, nor an AppleDouble `._` file for one.
    packaging/macos/app-bundle.sh zip "$app" "$work/$name"
    # Unpacked afresh and started with scratch folders, as on a person's Mac: a missing file or
    # a library the loader cannot find stops the dist here, with no zip in target/dist.
    packaging/macos/app-bundle.sh smoke "$work/$name"
    mv -f "$work/$name" "$out/$name"
    sum=$(shasum -a 256 "$out/$name" | cut -d ' ' -f 1)
    printf '%s  %s\n' "$sum" "$name" > "$out/$name.sha256"
    echo "made $out/$name: oso $crate, build $number ($commit) with CEF $cef, signed with a Developer ID, notarized and stapled"
    echo "SHA-256 $sum"

# A CEF build fetched by hand, from Spotify's index, until oso's updater fetches them (ADR 0206).
# An install checks it again against the builds list before it signs anything from it.
# Check a CEF tarball against its SHA-256 and keep it where `OSO_BROWSER=1 just install` takes it
[positional-arguments]
cef-unpack tarball sha256:
    packaging/macos/browser-bundle.sh unpack "$1" "$2"

# The nightly self-built CEF (ADR 0267) on the CEF build Mac, for the account that runs it:
# a launchd user agent at 02:00 that builds CEF when the pin moves and opens a pull request
# with the author's gh. ROOT keeps the sources and output between builds (some 170 GB).
# Install the nightly CEF build job as a launchd user agent of this account
[positional-arguments]
cef-nightly-install root=(env_var("HOME") / "cef-build"):
    packaging/cef/nightly/install.sh install "$1"

# Remove the nightly CEF build job's launchd agent; the CEF build folder stays
cef-nightly-uninstall:
    packaging/cef/nightly/install.sh uninstall

# One run of the nightly CEF build job now, by hand: no start window and no idle wait (ADR 0267)
[positional-arguments]
cef-nightly-run root=(env_var("HOME") / "cef-build"):
    /bin/bash --noprofile --norc "$HOME/Library/Application Support/oso-cef-nightly/launch.sh" "$1" --anytime

# A bare binary has no bundle for Chromium's sandbox to read (ADR 0206, E2), so a dev build with
# the browser runs from this one. CEF's framework, some 355 MB, is checked against the builds
# list, extracted and signed again only when the newest kept is another.
# Build a dev oso with the browser as target/dev-bundle/oso.app, signed ad hoc, with the newest CEF
dev-bundle:
    #!/usr/bin/env bash
    set -euo pipefail
    [ "$(uname -s)" = Darwin ] || { echo "error: the browser is macOS only (ADR 0206)"; exit 1; }
    built=$(cargo build --locked -p oso -p oso-browser-helper \
        --features oso/dev,oso/browser,oso-browser-helper/browser --message-format=json-render-diagnostics)
    bin=$(sed -n 's|.*"executable":"\([^"]*/oso\)".*|\1|p' <<< "$built" | tail -n 1)
    helper=$(sed -n 's|.*"executable":"\([^"]*/oso-browser-helper\)".*|\1|p' <<< "$built" | tail -n 1)
    unset built
    [ -f "$bin" ] && [ -f "$helper" ] || { echo "error: cargo reported no oso or no helper binary"; exit 1; }
    # The view helper in a cargo invocation of its own (ADR 0231).
    view_helper=$(cargo build --locked -p oso-view-helper --features oso-view-helper/helper \
        --message-format=json-render-diagnostics \
        | sed -n 's|.*"executable":"\([^"]*/oso-view-helper\)".*|\1|p' | tail -n 1)
    [ -f "$view_helper" ] || { echo "error: cargo reported no oso-view-helper binary"; exit 1; }
    # The session host in a cargo invocation of its own (ADR 0312).
    session_host=$(cargo build --locked -p oso-session-host --message-format=json-render-diagnostics \
        | sed -n 's|.*"executable":"\([^"]*/oso-session-host\)".*|\1|p' | tail -n 1)
    [ -f "$session_host" ] || { echo "error: cargo reported no oso-session-host binary"; exit 1; }
    # The device helper in a cargo invocation of its own too (ADR 0357).
    device_helper=$(cargo build --locked -p oso-device-helper \
        --features oso-device-helper/helper --message-format=json-render-diagnostics \
        | sed -n 's|.*"executable":"\([^"]*/oso-device-helper\)".*|\1|p' | tail -n 1)
    [ -f "$device_helper" ] || { echo "error: cargo reported no oso-device-helper binary"; exit 1; }
    crate=$(cargo pkgid --locked -p oso | sed 's/.*[#@]//')
    cef=$(packaging/macos/browser-bundle.sh newest)
    want=""
    [ -z "$cef" ] || want=$(basename "$cef")
    out=target/dev-bundle
    app=$out/oso.app
    framework="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
    mkdir -p "$app/Contents/MacOS"
    have=""
    [ ! -f "$out/cef-version" ] || have=$(cat "$out/cef-version")
    keep=""
    if [ "$have" = "$want" ] && { [ -z "$want" ] || [ -d "$framework" ]; }; then
        keep=keep-framework
        packaging/macos/browser-bundle.sh assemble "$app" "$helper" "$crate"
    else
        rm -f "$out/cef-version" "$app/Contents/Resources/cef-version"
        rm -rf "$framework" "$out/cef-work"
        verified=""
        if [ -n "$cef" ]; then
            # `self`: a self-built build of the checkout's list is taken too (ADR 0266).
            verified=$(packaging/macos/browser-bundle.sh verified "$cef" "$out/cef-work" self)
        fi
        packaging/macos/browser-bundle.sh assemble "$app" "$helper" "$crate" ${verified:+"$verified"}
        rm -rf "$out/cef-work"
    fi
    for part in "$view_helper:oso-view-helper" "$session_host:oso-session-host" \
        "$device_helper:oso-device-helper" "$bin:oso"; do
        tmp=$(mktemp "$app/Contents/MacOS/.oso.XXXXXX")
        cp "${part%:*}" "$tmp"
        chmod 755 "$tmp"
        mv -f "$tmp" "$app/Contents/MacOS/${part##*:}"
    done
    sed "s/@VERSION@/$crate/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
    xattr -cr "$app"
    packaging/macos/browser-bundle.sh sign "$app" - none $keep >/dev/null
    codesign --verify --strict "$app"
    packaging/macos/browser-bundle.sh check "$app"
    printf '%s\n' "$want" > "$out/cef-version"
    if [ -n "$want" ]; then
        echo "built $app with CEF $want"
    else
        echo "built $app without CEF: run \`just cef-unpack\` first"
    fi

# Pack your extension in DIR as OUT, a CRX3 package signed with your key KEY, a PEM whose
# passphrase openssl asks for, and print the ID it gives (ADR 0311). The key is never packed,
# printed or kept; paths are taken from where you run it.
[no-cd]
[positional-arguments]
pack-extension dir key out:
    python3 -I -B "{{justfile_directory()}}/crates/oso-browser/tools/pack-extension.py" "$1" "$2" "$3"

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# Run
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Run with standard logging (wgpu warnings, oso at debug level); `just run FILE` opens FILE
[positional-arguments]
run *args:
    {{view_helper_build}}
    RUST_LOG="wgpu=warn,oso=debug" cargo run --locked -p oso -- "$@"

# Run with verbose logging (includes wgpu GPU init logs / backtraces enabled)
[positional-arguments]
run-verbose *args:
    {{view_helper_build}}
    RUST_LOG="wgpu=debug,oso=debug" RUST_BACKTRACE=1 cargo run --locked -p oso -- "$@"

# Run a dev build with the control socket; drive it with `oso ctl` (ADR 0023)
[positional-arguments]
run-dev *args:
    {{view_helper_build}}
    {{session_host_build}}
    RUST_LOG="wgpu=warn,oso=debug" cargo run --locked -p oso --features dev -- "$@"

# Run a dev build and restart it on source changes, keeping its state (ADR 0023)
[positional-arguments]
dev *args:
    {{view_helper_build}}
    {{session_host_build}}
    RUST_LOG="wgpu=warn,oso=info" cargo run --locked -p oso --features dev -- dev "$@"

# Run the release build
[positional-arguments]
run-release *args:
    {{view_helper_build}} --release
    RUST_LOG="wgpu=warn,oso=info" cargo run --locked -p oso --release -- "$@"

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# Verify
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Only what lint cannot see: without --all-targets, no dev-dependency's features are on, so a
# feature that a crate's own dependencies lack shows here. Clippy checks all the rest.
# Type-check as a build without tests does (faster than a full build)
check:
    cargo check --locked --workspace

# Lint with Clippy (warnings treated as errors), with and without dev features
lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings

# Lint for Windows from any OS, before every push. The grammars' C is not compiled here:
# `cc` gets the stubs below, so only Rust is checked, and CI's Windows job builds the C
# (ADR 0111). The `std::os::unix::net` entries of clippy.toml warn there, as expected.
clippy-windows:
    #!/usr/bin/env bash
    set -euo pipefail
    stubs=$(just c-stubs)
    CC_x86_64_pc_windows_msvc="$stubs/cc" AR_x86_64_pc_windows_msvc="$stubs/ar" \
        cargo clippy --locked --workspace --all-targets --all-features \
        --target x86_64-pc-windows-msvc -- -D warnings

# Write a C compiler and an archiver that compile nothing, for checks of a target whose C
# headers this machine lacks, and print their directory (ADR 0111). Each writes empty files
# where it is told to write, so build scripts that compile C finish and nothing links them.
c-stubs:
    #!/usr/bin/env bash
    set -euo pipefail
    dir="$PWD/target/c-stubs"
    mkdir -p "$dir"
    printf '%s\n' '#!/bin/sh' \
        'while [ $# -gt 0 ]; do case "$1" in -o) shift; : > "$1";; -Fo*) : > "${1#-Fo}";; esac; shift; done' \
        > "$dir/cc"
    printf '%s\n' '#!/bin/sh' \
        'for a in "$@"; do case "$a" in -out:*) printf "!<arch>\n" > "${a#-out:}"; exit 0;; *.a|*.lib) printf "!<arch>\n" > "$a"; exit 0;; esac; done' \
        > "$dir/ar"
    chmod +x "$dir/cc" "$dir/ar"
    echo "$dir"

# Format code
fmt:
    cargo fmt --all

# Check formatting without modifying files (for CI)
fmt-check:
    cargo fmt --all -- --check

# Nothing here accepts a snapshot: a new, changed or pending one fails (ADR 0045).
# oso-core and oso-syntax have no features, so `--all-features` builds the very same test
# binaries for them: they run once (ADR 0032, ADR 0050). On macOS, `git` on PATH is often
# /usr/bin/git, xcrun's shim, which more than doubles each git the tests start; they get the
# git it would run instead, the same binary, and the shim where xcrun finds none (ADR 0050).
# Apple's git finds its templates and its own programs beside the bin folder it was started
# from, or else in /Applications/Xcode.app, which a Mac may lack: there a repository gets no
# hooks folder. So the link sits in a bin folder whose libexec and share link to the real ones.
# Each run is built first, so that the time it prints leaves out compiling. With TEST_LIMIT_S set,
# as in CI on Linux and by `test-time`, a longer time warns, and never fails (ADR 0050).
# `passes` is for CI's Windows job, which runs in two parts (just-ci.yml): `plain`, `dev` or both.
# Both run at once (`test-both`), as most of a run's time is waiting. What each says is kept apart
# and comes at the end, a failed one's last. On CI (`CI` set) they run one after the other, as its
# machines were not measured so (ADR 0050).
# Run tests, with and without dev features (the control socket)
test passes="plain dev": snapshots-pending
    set -e; \
    if [ "$(uname -s)" = Darwin ] && [ "$(command -v git || true)" = /usr/bin/git ] \
        && xcode-select -p >/dev/null 2>&1 && real=$(xcrun --find git 2>/dev/null) \
        && [ -x "$real" ] && [ "$real" != /usr/bin/git ]; then \
        git_dir=$(mktemp -d); trap 'rm -rf "$git_dir"' EXIT; \
        prefix=$(dirname "$(dirname "$real")"); mkdir "$git_dir/bin"; \
        ln -s "$real" "$git_dir/bin/git"; \
        ln -s "$prefix/libexec" "$git_dir/libexec"; ln -s "$prefix/share" "$git_dir/share"; \
        PATH="$git_dir/bin:$PATH"; export PATH; \
    fi; \
    export INSTA_UPDATE=no INSTA_FORCE_PASS=0; \
    [ -n "{{passes}}" ] || { echo "error: no pass named: plain, dev or both"; exit 1; }; \
    for pass in {{passes}}; do {{just}} test-pass "$pass" --no-run; done; \
    from=$(date +%s); \
    case "${CI:+CI} {{passes}} " in \
        " plain dev "|" dev plain ") \
            logs=$(mktemp -d); echo "both runs at once: what they say comes at the end"; \
            TEST_LOGS="$logs" {{just}} test-both && failed=0 || failed=$?; \
            for log in "$logs"/*.ok "$logs"/*.log; do [ ! -f "$log" ] || cat "$log"; done; \
            rm -rf "$logs"; [ "$failed" = 0 ] || exit "$failed";; \
        *) for pass in {{passes}}; do {{just}} test-pass "$pass"; done;; \
    esac; \
    took=$(($(date +%s) - from)); \
    echo "test time: $took s, without the builds; the budget is {{test_budget_s}} s on the author's Mac (ADR 0037)"; \
    if [ -n "${TEST_LIMIT_S:-}" ] && [ "$took" -gt "$TEST_LIMIT_S" ]; then \
        message="the test runs took $took s, past the limit of $TEST_LIMIT_S s (ADR 0037)"; \
        if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::warning::$message"; else echo "warning: $message"; fi; \
    fi

# `just` starts them, not a shell's `&`, whose children ignore SIGINT, which a test needs.
[parallel]
[private]
test-both: (test-pass "plain") (test-pass "dev")

# With TEST_LOGS set, what it says goes to a file there, which ends in `.ok` once it passed.
[private]
test-pass pass *args:
    @case "{{pass}}" in \
        plain) set --;; \
        dev) set -- --all-features --exclude oso-core --exclude oso-syntax;; \
        *) echo "error: no such pass: {{pass}} (plain or dev)"; exit 1;; \
    esac; \
    [ -n "${TEST_LOGS:-}" ] || exec cargo test --locked --workspace "$@" {{args}}; \
    log="$TEST_LOGS/{{pass}}"; \
    cargo test --locked --workspace "$@" {{args}} >"$log.log" 2>&1 && mv "$log.log" "$log.ok"

# Fail if a snapshot is waiting for review. git also lists ignored files here.
snapshots-pending:
    @if [ -n "$(git ls-files --cached --others -- 'crates/*.snap.new' 'crates/*.pending-snap')" ]; then echo "error: pending snapshots; run 'just snapshots' or delete them:"; git ls-files --cached --others -- 'crates/*.snap.new' 'crates/*.pending-snap'; exit 1; fi

# The packaging scripts' tests, on sample text and throwaway ssh keys: nothing here reads a
# keychain, only the bundle test signs, ad hoc, stand-in programs in a temporary directory, and
# compiles some with cc for the smoke run of a dist's zip, the
# dist build's tag check fetches from a temporary repository, the dists index is written to
# temporary files, the one-command release runs against stand-in ssh, sudo, caffeinate, gh and
# just and a temporary repository, the nightly CEF job runs against a stand-in host and loads
# nothing into launchd, and the CEF lists' tests and a self-built CEF's choice fetch nothing
# Eight at once: each says only that it passed, or was skipped, and what a failed one printed
# comes last.
# Test the bundle's signing, check and smoke run, the packaging scripts that read what other programs print, the dist tag check, the dists index, the one-command release, the dist setup's checks, the CEF lists and the nightly CEF job, a self-built CEF's choice, the pre-commit hook's match for git commit and its check of the work tree, the check of WindowServer's Mach ports, and the page scripts' objects
script-tests: page-scripts opencode-plugin
    @dir=$(mktemp -d); trap 'rm -rf "$dir"' EXIT; \
    printf '%s\n' \
        'bash .claude/hooks/git-commit-test.sh' \
        'bash .claude/hooks/pre-commit-test.sh' \
        'sh .github/scripts/window-server-ports-test.sh' \
        'bash packaging/macos/app-bundle-test.sh' \
        'bash packaging/macos/browser-bundle-test.sh' \
        'python3 -I -B -m unittest discover -s packaging/cef' \
        'python3 -I -B -m unittest discover -s crates/oso-browser/tools' \
        'python3 -I -B -m unittest discover -s crates/oso/src/app/debug/rust' \
        'python3 -I -B -m unittest discover -s crates/oso/src/app/debug/objc' \
        'bash packaging/macos/developer-id-test.sh' \
        'bash packaging/macos/kept-host-test.sh' \
        'bash packaging/macos/dist-build-test.sh' \
        'bash packaging/macos/dist-install-test.sh' \
        'bash packaging/macos/dist-publish-test.sh' \
        'bash packaging/macos/dist-release-test.sh' \
        'bash packaging/cef/nightly/nightly-test.sh' \
        'bash packaging/macos/dist-setup-test.sh' \
        | DIR="$dir" xargs -P 8 -I{} sh -c 'if sh -c "$1" >"$DIR/$$" 2>&1; \
            then echo "ok: $1"; sed -n "/^skip /p" "$DIR/$$"; rm "$DIR/$$"; else echo "FAILED: $1" >>"$DIR/$$"; exit 1; fi' _ {} \
        || { cat "$dir"/*; exit 1; }

# The scripts oso runs in a page (crates/oso-browser/src/scripts) are text to Rust, so no build
# reads them. node evaluates each one, in an empty context, and checks that its object has the
# members scripts/members.txt names, each a function; scripts.rs's tests check the calls against
# the same list. Without node it only says so, except on CI (`CI` set), where that fails.
# Evaluate the page scripts with node and check each object's members
page-scripts:
    @if command -v node >/dev/null 2>&1; then \
        node crates/oso-browser/tools/check-page-scripts.mjs; \
    elif [ -n "${CI:-}" ]; then \
        echo "error: no node, which CI needs to check the page scripts"; exit 1; \
    else \
        echo "note: no node, so the page scripts are not checked"; \
    fi

# oso's plugin for opencode is text to Rust too. node runs its hook with a stand-in for opencode and
# checks which reads it makes a question (ADR 0341). Without node it only says so, except on CI's Linux,
# whose image has it: "just ci (ubuntu-latest)", after a push to main, is the job that surely runs it.
# Windows starts no opencode.
# Run the opencode plugin's hook with node and check what it asks
opencode-plugin:
    @if command -v node >/dev/null 2>&1; then \
        node crates/oso/tools/check-opencode-plugin.mjs; \
    elif [ -n "${CI:-}" ] && [ "$(uname -s)" = Linux ]; then \
        echo "error: no node, which CI needs to check the opencode plugin"; exit 1; \
    else \
        echo "note: no node, so the opencode plugin is not checked"; \
    fi

# Rewrite the text-grid snapshots; review the result with `git diff`, like code
snapshots:
    INSTA_UPDATE=always INSTA_FORCE_PASS=0 cargo test --locked -p oso grid_tests

# prune-target repeats the builds of check, lint and test: keep it in step.

# CI's Windows job is this in two parts, `just ci dev` and `just test plain`: a new check goes in
# here or in `ci-tests`, never in just-ci.yml, and so runs in the first part.
# Run check and lint, then fmt-check, script-tests and test at once (equivalent to CI)
ci passes="plain dev": check lint (ci-tests passes)

# At once, as the first two take a few cores at most and end long before the tests. `just`
# starts them, not a shell's `&`, whose children ignore SIGINT, which a test needs. A failure's
# output may be far above the end; the last line names its recipe.
[parallel]
[private]
ci-tests passes: fmt-check script-tests (test passes)

# The commit hook runs this in place of `ci` when only docs/**/*.md is staged, as
# .claude/hooks/docs-only.sh decides (ADR 0342). A new check in `ci` that reads docs/ goes
# here too.
# Run the checks that read documentation, without a build
ci-docs: markers

# Run the tests, and warn if the runs, without their builds, took longer than the limit (ADR 0037, ADR 0050)
test-time limit=test_budget_s:
    TEST_LIMIT_S={{limit}} {{just}} test

# Record what the local Emacs does with the Emacs probes, which `just test` replays (ADR 0273):
# `emacs -Q --batch` in a scratch home. Not part of `just ci`, which needs no Emacs
emacs-probes:
    #!/usr/bin/env bash
    set -euo pipefail
    dir=crates/oso/src/dispatch/emacs_probes
    command -v emacs >/dev/null || { echo "error: no emacs on PATH"; exit 1; }
    home=$(mktemp -d)
    trap 'rm -rf "$home"' EXIT
    if ! HOME="$home" XDG_CONFIG_HOME="$home" emacs -Q --batch -l "$dir/record.el" "$dir/probes.txt" \
        > "$home/recorded.json" 2> "$home/messages"; then
        cat "$home/messages"
        exit 1
    fi
    mv "$home/recorded.json" "$dir/recorded.json"
    echo "emacs-probes: $(grep -c '"name":' "$dir/recorded.json") probes, $(emacs --version | head -1)"

# Fail if a release build contains dev-only code (ADR 0016, ADR 0032)
release-safety:
    #!/usr/bin/env bash
    # Each check first proves on a dev build that it can see the dev code,
    # so it cannot pass vacuously. The release side checks what `just
    # release` builds: the whole workspace, with features unified.
    set -euo pipefail
    # serde_json ships for the agent channel (ADR 0085), and miniz_oxide for its picture of
    # the window (ADR 0259). No crate is dev-only now; one that becomes so is listed here.
    dev_crates=""
    # Dev method names too: with serde_json shipping, they show that no dev method got into
    # the agent channel (ADR 0085). `oso dev`'s supervisor has a marker of its own, as
    # spawning ships (ADR 0120). The restart's dev methods stay out though its code ships for
    # `oso-restart`, whose pair has names of its own (ADR 0133).
    markers="oso-dev-control-socket oso-dev-supervisor send-keys export-state"
    markers="$markers export-text import-state hand-over-terminals import-terminals"
    # The dev hooks that stop an `oso-restart` short, give its terminals less room (ADR 0133),
    # name a stand-in `gh`, `just`, `cargo`, `rustc`, `node`, `swift`, `cmake`, `cabal`, `android`, `lldb-dap`, `dlv`, `debugpy-adapter`, `go`, `uv` or `poetry`, delay the configuration's first look, make dictation's watches
    # quick and hide stand-in commands, for end-to-end flows; and the stand-in judge page
    # jejeje's submit fills (ADR 0227).
    markers="$markers OSO_DEV_RESTART_FAIL OSO_DEV_CARRIED_ROOM OSO_DEV_GH OSO_DEV_JUST"
    markers="$markers OSO_DEV_CARGO OSO_DEV_RUSTC OSO_DEV_NODE OSO_DEV_SWIFT OSO_DEV_CMAKE OSO_DEV_CABAL"
    markers="$markers OSO_DEV_ANDROID OSO_DEV_LLDB_DAP"
    markers="$markers OSO_DEV_GO OSO_DEV_DLV OSO_DEV_DEBUGPY OSO_DEV_UV OSO_DEV_POETRY"
    markers="$markers OSO_DEV_CONFIG_DELAY_MS"
    markers="$markers OSO_DEV_DICTATION_QUICK OSO_DEV_HIDDEN_COMMANDS OSO_DEV_JUDGE_ORIGIN"
    # The dev hooks that have an instance, or only the ones a restart starts, say no
    # `native_pipes`, and the one that ends a carried `claude -p` in the gap (ADR 0281).
    markers="$markers OSO_DEV_NO_NATIVE_PIPES OSO_DEV_NEXT_NO_NATIVE_PIPES OSO_DEV_CARRIED_ENDED"
    # The hosted flows' hooks: a shorter orphan timeout, versions the hosts do not share, and a
    # late look for the hosts to attach (ADR 0312).
    markers="$markers OSO_DEV_HOST_ORPHAN_MS OSO_DEV_HOST_VERSIONS OSO_DEV_HOST_ATTACH_DELAY_MS"
    markers="$markers OSO_DEV_HOST_PAST_DELAY_MS"
    # The dev socket's keys and clicks posted to oso's own event queue, through a web page's keys
    # and into its view (ADR 0206).
    markers="$markers post-native-keys post-native-click"
    # The browser's dev-only probe extension, by its name in `[browser] extensions`; and, in a
    # build with the browser, by its ID, which comes with the stand-in publisher that proves it
    # (ADR 0206, B5b).
    markers="$markers oso-probe"
    browser_markers="igeikjelcenconobjbglhikgaennhdee"
    # The one host on the person's own machine a check in the app lets agents show unasked,
    # in a build with the browser only (ADR 0206).
    browser_markers="$browser_markers OSO_DEV_SHOW_KEEP_HOST"
    # On macOS, the window layer's dev-only Carbon import, for the dev socket's secure input
    # check (ADR 0070, ADR 0073); and, also in macOS's window layer, a dev instance that shows its
    # window without taking the keyboard from the app in front, for checks that run beside the
    # person's own apps. The SwiftUI previews' stand-in `xcrun` too, as only macOS draws them (ADR 0360).
    if [ "$(uname -s)" = Darwin ]; then
        markers="$markers IsSecureEventInputEnabled OSO_DEV_NO_ACTIVATE OSO_DEV_XCRUN"
        # A dev instance that shows no window, and its branch that counts a frame nobody saw as shown,
        # by its log: in a release, a question could take an answer unread (ADR 0381).
        markers="$markers OSO_DEV_NO_WINDOW oso-dev-frame-not-shown"
        # And the stand-ins of a device's flows for `simctl` and the device helper (ADR 0357).
        markers="$markers OSO_DEV_SIMCTL OSO_DEV_DEVICE_HELPER"
    fi
    tree() {
        cargo tree --locked --workspace --target all -e normal,build --prefix none \
            --format '{p} [{f}]' "$@" | sort -u
    }
    # Builds, and prints the path of the oso executable cargo reports.
    oso_bin() {
        cargo build --locked --message-format=json-render-diagnostics "$@" \
            | sed -n 's|.*"executable":"\([^"]*/oso\)".*|\1|p' | tail -n 1
    }
    dev_feature='^oso(-[a-z]+)? v.*\[([^]]*,)?dev(,[^]]*)?\]$'
    fail=0

    dev_tree=$(tree --features oso/dev)
    release_tree=$(tree)
    grep -Eq "$dev_feature" <<<"$dev_tree" \
        || { echo "error: the dev tree shows no dev feature; fix this check"; exit 1; }
    if grep -E "$dev_feature" <<<"$release_tree"; then
        echo "error: the release build enables a dev feature (above)"; fail=1
    fi
    for crate in $dev_crates; do
        grep -q "^$crate v" <<<"$dev_tree" \
            || { echo "error: $crate is not in the dev tree; fix this check"; exit 1; }
        if grep -q "^$crate v" <<<"$release_tree"; then
            echo "error: the release build depends on the dev-only crate $crate"; fail=1
        fi
    done

    dev_bin=$(oso_bin -p oso --features dev)
    release_bin=$(oso_bin --workspace --release)
    [ -f "$release_bin" ] \
        || { echo "error: cargo reported no release binary; fix this check"; exit 1; }
    for marker in $markers; do
        [ -f "$dev_bin" ] && grep -qaF "$marker" "$dev_bin" \
            || { echo "error: no dev binary with the marker $marker; fix this check"; exit 1; }
        if grep -qaF "$marker" "$release_bin"; then
            echo "error: the release binary contains the dev marker $marker"; fail=1
        fi
    done

    # The browser (ADR 0206) is in no build without oso's `browser` feature. Building the whole
    # workspace builds oso-browser too, and must not turn its feature or oso-platform's on for
    # oso through Cargo's unification, nor bring in the keychain, which only the browser reads.
    browser_feature='^oso-(browser|platform) v.*\[([^]]*,)?browser(,[^]]*)?\]$'
    browser_tree=$(tree --features oso/browser)
    grep -Eq "$browser_feature" <<<"$browser_tree" \
        || { echo "error: the browser tree shows no browser feature; fix this check"; exit 1; }
    if grep -E "$browser_feature" <<<"$release_tree"; then
        echo "error: the release build enables the browser's feature (above)"; fail=1
    fi
    if [ "$(uname -s)" = Darwin ]; then
        # Every macOS build links the Security framework, as oso-platform's `signature` is in
        # each (ADR 0312, step 1). The keychain, which reads a dist's token, is the browser's
        # alone: the release binary imports none of it.
        keychain='^_SecItemCopyMatching$'
        browser_imports=$(nm -u "$(oso_bin -p oso --features browser)")
        grep -Eq "$keychain" <<<"$browser_imports" \
            || { echo "error: the browser build imports no keychain function; fix this check"; exit 1; }
        release_imports=$(nm -u "$release_bin")
        if grep -Eq "$keychain" <<<"$release_imports"; then
            echo "error: the release binary imports the keychain, which only the browser reads"
            fail=1
        fi
        # With the browser, as without: a dev build has the dev markers, and a release build
        # none (ADR 0206). On Apple silicon only, as the browser is.
        if [ "$(uname -m)" = arm64 ]; then
            browser_dev_bin=$(oso_bin -p oso --features dev,browser)
            browser_release_bin=$(oso_bin -p oso --release --features browser)
            # The browser reads the Carbon flag to tell a password field (ADR 0206, B3a).
            for marker in $markers $browser_markers; do
                [ "$marker" = IsSecureEventInputEnabled ] && continue
                grep -qaF "$marker" "$browser_dev_bin" \
                    || { echo "error: no dev browser binary with the marker $marker; fix this check"; exit 1; }
                if grep -qaF "$marker" "$browser_release_bin"; then
                    echo "error: the release browser binary contains the dev marker $marker"; fail=1
                fi
            done
        fi
    fi

    # The fake language server, the fake debug adapter, the fake TypeWhisper, the fake enghi, the
    # fake je, the fake flutter and the fake ACP agent are binaries of dev builds only (ADR 0138,
    # step 3; ADR 0371; ADR 0175; ADR 0191; ADR 0343; ADR 0341, step 5): a dev build makes them, and the release build makes no
    # such executable.
    executables() {
        cargo build --locked --message-format=json-render-diagnostics "$@" \
            | sed -n 's|.*"executable":"\([^"]*\)".*|\1|p'
    }
    dev_executables=$(executables -p oso --features dev)
    release_executables=$(executables --workspace --release)
    for fake in fake-lsp-server fake-debug-adapter fake-typewhisper fake-enghi fake-je fake-flutter fake-device-helper fake-acp-agent; do
        grep -q "/$fake\$" <<<"$dev_executables" \
            || { echo "error: the dev build made no $fake; fix this check"; exit 1; }
        if grep "/$fake\$" <<<"$release_executables"; then
            echo "error: the release build makes $fake (above)"; fail=1
        fi
    done
    # The browser's helper is made only with its own `browser` feature (ADR 0206): a build with it
    # makes the helper, and the release build makes no such executable.
    helper_executables=$(executables -p oso-browser-helper --features oso-browser-helper/browser)
    grep -q '/oso-browser-helper$' <<<"$helper_executables" \
        || { echo "error: the browser build made no oso-browser-helper; fix this check"; exit 1; }
    if grep '/oso-browser-helper$' <<<"$release_executables"; then
        echo "error: the release build makes oso-browser-helper (above)"; fail=1
    fi
    # The view helper is made only with its own `helper` feature (ADR 0231): a build with it makes
    # the helper and turns on its decoders' features, and the release build makes no helper, nor
    # turns oso-platform's `view-decoders` or tiny-skia's `png-format` on for oso through Cargo's
    # unification. Only tiny-skia 0.12, oso-render's: winit's window frames bring 0.11 on Linux.
    view_executables=$(executables -p oso-view-helper --features oso-view-helper/helper)
    grep -q '/oso-view-helper$' <<<"$view_executables" \
        || { echo "error: the helper build made no oso-view-helper; fix this check"; exit 1; }
    if grep '/oso-view-helper$' <<<"$release_executables"; then
        echo "error: the release build makes oso-view-helper (above)"; fail=1
    fi
    decoders='^(oso-platform v.*\[([^]]*,)?view-decoders(,[^]]*)?\]|tiny-skia v0\.12\..*\[([^]]*,)?png-format(,[^]]*)?\])$'
    view_tree=$(tree --features oso-view-helper/helper)
    for wanted in view-decoders png-format; do
        grep -E "$decoders" <<<"$view_tree" | grep -q "$wanted" \
            || { echo "error: the helper tree shows no $wanted; fix this check"; exit 1; }
    done
    if grep -E "$decoders" <<<"$release_tree"; then
        echo "error: the release build turns on the view helper's decoders (above)"; fail=1
    fi

    # The device helper is made only with its own `helper` feature (ADR 0357), on macOS, which has
    # its frameworks: a build with it makes the helper and turns on oso-platform's `library`, and
    # the release build makes no helper, nor turns `library` on for oso.
    if grep '/oso-device-helper$' <<<"$release_executables"; then
        echo "error: the release build makes oso-device-helper (above)"; fail=1
    fi
    loader='^oso-platform v.*\[([^]]*,)?library(,[^]]*)?\]$'
    grep -Eq "$loader" <<<"$(tree --features oso-device-helper/helper)" \
        || { echo "error: the device helper's tree shows no library feature; fix this check"; exit 1; }
    if grep -E "$loader" <<<"$release_tree"; then
        echo "error: the release build turns on the loading of frameworks (above)"; fail=1
    fi
    if [ "$(uname -s)" = Darwin ]; then
        device_executables=$(executables -p oso-device-helper --features oso-device-helper/helper)
        grep -q '/oso-device-helper$' <<<"$device_executables" \
            || { echo "error: the helper build made no oso-device-helper; fix this check"; exit 1; }
    fi

    if [ "$fail" -eq 0 ]; then echo "release safety: ok ($release_bin)"; fi
    exit "$fail"

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# End-to-end tests (ADR 0037, ADR 0049)
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Drive real dev builds over the control socket; windows open and take the focus. `just e2e 20` repeats the suite to look for flakiness
e2e runs="1":
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "{{runs}}" =~ ^[0-9]+$ ]] || { echo "error: not a number of runs: {{runs}}"; exit 1; }
    export RUST_LOG=oso=debug,wgpu=warn
    # Before the build too, so that a refused run ends at once.
    sh {{window_server_ports}} check
    trap 'sh {{window_server_ports}} show' EXIT
    # The flows that open pictures need the view helper beside the oso they run, and the hosted
    # flows the session host (ADR 0312, step 7a).
    {{view_helper_build}}
    {{session_host_build}}
    for run in $(seq 1 {{runs}}); do
        [ "$run" = 1 ] || sh {{window_server_ports}} check
        cargo test --locked -p oso --features dev --test e2e -- --ignored --test-threads=1 \
            || { echo "e2e: run $run of {{runs}} failed"; exit 1; }
    done

# Run the e2e flows on macOS in two programs at once: those `crates/oso/tests/e2e/hidden_flows.txt` names with no window, and beside them the others with real windows (ADR 0381)
[macos]
e2e-two:
    #!/usr/bin/env bash
    set -euo pipefail
    export RUST_LOG=oso=debug,wgpu=warn
    # Before the build too, so that a refused run ends at once.
    sh {{window_server_ports}} check
    root="$PWD" own="" hidden="" real=""
    # Prints the processes under those given, and them; and those whose arguments or environment
    # name this run's own folder or a folder of its flows with real windows, as a session's host
    # whose oso is gone is under nothing.
    under() {
        [ -z "$own" ] || ps -axEww -o pid=,command= | O="$own/" R="/oso-rt-${real:-none}-" E="/oso-e2e-${real:-none}-" \
            awk '(index($0, ENVIRON["O"]) || index($0, ENVIRON["R"]) || index($0, ENVIRON["E"])) && !/awk/ { print $1 }'
        ps -axo pid=,ppid= | awk -v of="$*" '
            BEGIN { n = split(of, first, " "); for (i = 1; i <= n; i++) in_it[first[i]] = 1 }
            { parent[$1] = $2 }
            END { do { more = 0; for (p in parent) if (!(p in in_it) && (parent[p] in in_it)) { in_it[p] = 1; more = 1 } } while (more)
                  for (p in in_it) print p }'
    }
    # Every process's number, and when it started.
    started() { ps -axo pid=,lstart= | awk '{ $1 = $1; print }'; }
    # Stopped early, the two programs end with this one, and with them every oso, stand-in and
    # terminal they started, which would else stay behind while their folder goes.
    end() {
        status=$?
        trap - EXIT
        trap '' INT TERM
        if [ -n "$hidden$real" ]; then
            theirs=$(under $hidden $real)
            known=$(started | awk -v of="$(echo $theirs)" 'BEGIN { n = split(of, a, " "); for (i = 1; i <= n; i++) in_it[a[i]] = 1 } $1 in in_it')
            kill $theirs 2>/dev/null || true
            # Not for long: a cancelled job ends this recipe with a KILL 2.5 s after its TERM.
            for _ in $(seq 10); do kill -0 $theirs 2>/dev/null || break; sleep 0.1; done
            # Looked for anew, as some may have started others by now, and a number may be another
            # process's: of those known, only the ones that started when they did.
            left=$(under $(started | grep -xF "$known" | cut -d' ' -f1))
            kill -KILL $left 2>/dev/null || true
        fi
        wait || true
        [ -z "$own" ] || rm -rf "$own"
        cd "$root" && sh {{window_server_ports}} show
        exit "$status"
    }
    trap end EXIT
    trap 'exit 130' INT TERM
    {{view_helper_build}}
    {{session_host_build}}
    exe=$(cargo test --locked --no-run -p oso --features dev --test e2e --message-format=json-render-diagnostics \
        | jq -r 'select(.reason == "compiler-artifact" and .target.name == "e2e" and .profile.test) | .executable // empty' \
        | tail -n 1)
    [ -n "$exe" ] || { echo "error: cargo named no e2e test binary"; exit 1; }
    names=() skips=()
    while IFS= read -r name; do
        names+=("$name") skips+=(--skip "$name")
    done < <(grep -v '^#' crates/oso/tests/e2e/hidden_flows.txt)
    # A name that no flow has would run nothing, and the run would be green.
    found=$("$exe" --ignored --list --format terse --exact "${names[@]}" | grep -c ': test$' || true)
    [ "$found" = "${#names[@]}" ] \
        || { echo "error: hidden_flows.txt names ${#names[@]} flows, and $found are there"; exit 1; }
    # The flows with real windows keep the temporary folder they have in `just e2e`, as some read
    # paths that oso cuts when they are longer. The others get one in it, with a short name.
    tmp="${TMPDIR:-/tmp}"
    own=$(mktemp -d "${tmp%/}/XXXX")
    mkdir -m 700 "$own/r" "$own/w"
    # macOS takes a socket's path of up to 103 bytes, and the longest is a session's in a flow's own
    # folder. Over that, the flows with sessions would fail one by one, each after a long wait.
    longest="$(cd "$own" && pwd -P)/oso-rt-99999-9/oso/99999-session.sock"
    [ "${#longest}" -le 103 ] \
        || { echo "error: TMPDIR is too long by $((${#longest} - 103)) bytes for the flows' sockets"; exit 1; }
    # As cargo starts it: in the crate's folder, which the flows also ask for by this name.
    export CARGO_MANIFEST_DIR="$root/crates/oso"
    cd "$CARGO_MANIFEST_DIR"
    # What bash starts with `&` ignores SIGINT, and so would the stand-ins that a flow interrupts.
    int=(perl -e '$SIG{INT} = "DEFAULT"; exec { $ARGV[0] } @ARGV or die "$ARGV[0]: $!\n"')
    OSO_DEV_NO_WINDOW=1 TMPDIR="$own" XDG_RUNTIME_DIR="$own/r" \
        "${int[@]}" "$exe" --ignored --test-threads=1 --exact "${names[@]}" > >(sed -l 's/^/[no window] /') 2>&1 &
    hidden=$!
    env -u OSO_DEV_NO_WINDOW XDG_RUNTIME_DIR="$own/w" \
        "${int[@]}" "$exe" --ignored --test-threads=1 --exact "${skips[@]}" > >(sed -l 's/^/[window] /') 2>&1 &
    real=$!
    # Both to their end, so that every failure is named.
    failed=""
    wait "$hidden" || failed="$failed [no window]"
    hidden=""
    wait "$real" || failed="$failed [window]"
    real=""
    [ -z "$failed" ] || { echo "e2e-two: failed:$failed"; exit 1; }

# Run the e2e flows TESTS (names, space-separated, as cargo test's filters) on the ssh host OSO_PERF_HOST, from the working tree or REF. It builds here and only runs there, once no e2e job of that Mac's CI runner, perf run or other e2e-remote is running
[positional-arguments]
e2e-remote tests ref="":
    #!/usr/bin/env bash
    set -euo pipefail
    host="${OSO_PERF_HOST:?set OSO_PERF_HOST to an ssh host, a Mac that runs what is built here}"
    ref=${2:-}
    read -r -a filters <<< "$1"
    [ "${#filters[@]}" -gt 0 ] || { echo "error: name at least one flow"; exit 1; }
    for f in "${filters[@]}"; do
        [[ "$f" =~ ^[A-Za-z0-9_:]+$ ]] || { echo "error: not a test name: $f"; exit 1; }
    done
    root="{{e2e_remote_target}}"
    run=$(date +%Y%m%d-%H%M%S)
    out="$root/runs/$run"
    mkdir -p "$out"
    if [ -z "$ref" ]; then
        manifest=Cargo.toml
        target="$root/tree"
        what="the working tree at $(git rev-parse --short HEAD)"
        git diff --quiet HEAD || what="$what with changes"
    else
        rev=$(git rev-parse --verify "$ref^{commit}")
        src="$root/ref-src"
        rm -rf "$src" && mkdir -p "$src"
        git archive "$rev" | tar -x -C "$src"
        # Before it, the flows run the binaries at the paths they were built at, which are here.
        grep -q OSO_E2E_BIN_DIR "$src/crates/oso/tests/e2e/harness.rs" \
            || { echo "error: $ref has no OSO_E2E_BIN_DIR in the e2e harness"; exit 1; }
        manifest="$src/Cargo.toml"
        target="$root/ref"
        what="$ref at ${rev:0:9}"
    fi
    # cargo test builds the flows' bins too: oso, fake-lsp-server, fake-typewhisper,
    # fake-enghi, fake-je, fake-flutter, fake-device-helper and fake-acp-agent.
    exe=$(cargo test --locked --no-run --manifest-path "$manifest" --target-dir "$PWD/$target" \
            -p oso --features dev --test e2e --message-format=json-render-diagnostics \
        | jq -r 'select(.reason == "compiler-artifact" and .target.name == "e2e" and .profile.test) | .executable // empty' \
        | tail -n 1)
    [ -n "$exe" ] || { echo "error: cargo named no e2e test binary"; exit 1; }
    # A filter that selects no flow, such as a misspelt name, would make a passing run of
    # no tests. Listing runs no flow and opens no window.
    for f in "${filters[@]}"; do
        names=$("$exe" --ignored --list --format terse "$f") \
            || { echo "error: the e2e binary could not list its flows"; exit 1; }
        [ -n "$names" ] || { echo "error: no flow matches $f"; exit 1; }
    done
    # The view helper beside oso (ADR 0231), where the ref has its `helper` feature.
    if grep -q '^helper = ' "$(dirname "$manifest")/crates/oso-view-helper/Cargo.toml" 2>/dev/null; then
        {{view_helper_build}} --manifest-path "$manifest" --target-dir "$PWD/$target"
    fi
    # The session host beside oso, for the hosted flows (ADR 0312, step 7a), where the ref has it.
    if [ -f "$(dirname "$manifest")/crates/oso-session-host/Cargo.toml" ]; then
        {{session_host_build}} --manifest-path "$manifest" --target-dir "$PWD/$target"
    fi
    echo "e2e-remote: ${filters[*]} from $what; host: $host; run: $run" | tee "$out/what.txt"
    # Runs there as the ssh user, never as the CI runner's, in a directory of its own (ADR 0166).
    cat > "$out/run.sh" <<'REMOTE'
    set -euo pipefail
    run=$1
    shift
    cd "$HOME/oso-e2e"
    base=$PWD
    dir="$base/$run"
    lock="$base/lock"
    own=0
    # The CI runner that opens windows runs from actions-runner (its second, actions-runner-2,
    # runs just ci). Its job's worker lives as long as the job; processes from its work folder
    # may outlive a job, so they do not count.
    ci_job() { pgrep -f 'actions-runner/bin/Runner\.Worker' >/dev/null; }
    busy() {
        if ci_job; then echo "an e2e job of the CI runner"; return 0; fi
        if pgrep -f 'perf run --oso' >/dev/null; then echo "a perf run"; return 0; fi
        return 1
    }
    cleanup() {
        [ -z "${watcher:-}" ] || kill "$watcher" 2>/dev/null || true
        # Instances a flow left when it was stopped before its own cleanup ran.
        pkill -f "^$dir/bin/" 2>/dev/null || true
        [ "$own" = 0 ] || rm -rf "$lock"
        rm -rf "$dir"
    }
    trap cleanup EXIT
    trap 'exit 129' HUP
    trap 'exit 130' INT
    trap 'exit 143' TERM
    waited=0
    while :; do
        if mkdir "$lock" 2>/dev/null; then
            echo $$ > "$lock/pid"
            own=1
            why=$(busy) || break
            rm -rf "$lock"
            own=0
        else
            pid=$(cat "$lock/pid" 2>/dev/null || true)
            # A run that was stopped hard left its lock.
            if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
                rm -rf "$lock"
                continue
            fi
            why="another e2e-remote run"
        fi
        [ "$waited" -lt 2400 ] || { echo "e2e-remote: gave up after 40 min waiting for $why"; exit 75; }
        [ "$waited" -gt 0 ] || echo "e2e-remote: waiting for $why to end"
        sleep 30
        waited=$((waited + 30))
    done
    sh "$dir/window-server-ports.sh" check
    mkdir -m 700 "$dir/home" "$dir/state" "$dir/tmp"
    # A job cannot be held off once this has started; say so if one ran meanwhile.
    (while sleep 10; do if ci_job; then touch "$dir/overlap"; break; fi; done) &
    watcher=$!
    status=0
    HOME="$dir/home" OSO_STATE_DIR="$dir/state" TMPDIR="$dir/tmp/" OSO_E2E_BIN_DIR="$dir/bin" \
        RUST_LOG=oso=debug,wgpu=warn \
        caffeinate -d "$dir/bin/e2e" --ignored --test-threads=1 "$@" || status=$?
    sh "$dir/window-server-ports.sh" show
    if [ -e "$dir/overlap" ] || ci_job; then
        echo "e2e-remote: an e2e job of the CI runner ran during this run"
    fi
    exit "$status"
    REMOTE
    trap 'ssh "$host" "rm -rf oso-e2e/$run" || true' EXIT
    ssh "$host" "mkdir -p -m 700 oso-e2e && [ ! -L oso-e2e ] && mkdir -m 700 oso-e2e/$run oso-e2e/$run/bin"
    rsync -q "$out/run.sh" "{{window_server_ports}}" "$host:oso-e2e/$run/"
    rsync -q "$exe" "$host:oso-e2e/$run/bin/e2e"
    bins=("$target/debug/oso" "$target/debug/fake-lsp-server" "$target/debug/fake-typewhisper")
    # A ref from before ADR 0191's E1 has no fake-enghi, and one before J2 no fake-je.
    # One before ADR 0343's step 6 has no fake-flutter, and one before ADR 0341's step 5 no
    # fake-acp-agent.
    # Nor has one before ADR 0231's step 3 the view helper, nor one before ADR 0312's step 2 the
    # session host.
    for fake in fake-enghi fake-je fake-flutter fake-device-helper fake-acp-agent oso-view-helper oso-session-host; do
        if [ -f "$target/debug/$fake" ]; then bins+=("$target/debug/$fake"); fi
    done
    rsync -q "${bins[@]}" "$host:oso-e2e/$run/bin/"
    # A terminal there, so that a dropped connection or ^C here hangs the run up and it cleans up.
    status=0
    ssh -tt "$host" "bash oso-e2e/$run/run.sh $run ${filters[*]}" | tr -d '\r' | tee "$out/output.log" \
        || status=${PIPESTATUS[0]}
    echo "e2e-remote: exit status $status; log in $out/output.log"
    exit "$status"

# Draw panes on a real GPU and read the pixels (ADR 0061); needs no window and no text backend
pixel-tests:
    cargo test --locked -p oso-render -- --ignored

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# Performance (ADR 0024, ADR 0025, ADR 0046)
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Benchmark an optimized build with the dev feature; windows open and take the focus. `just perf OUT --quick` tries it out
perf out="target/perf/perf.json" *args="":
    cargo build --locked --release --target-dir {{perf_target}} -p oso --features dev --bin oso --bin fake-lsp-server --example perf
    sh {{window_server_ports}} check
    {{perf_target}}/release/examples/perf run --oso {{perf_target}}/release/oso --out "{{out}}" {{args}}
    sh {{window_server_ports}} show

# Benchmark the working tree against BASE on the ssh host OSO_PERF_HOST, in PAIRS alternating pairs, built with FEATURES, the base with BASE_FEATURES if given. It builds here and only runs there, so builds here may go on meanwhile
perf-remote base="origin/main" pairs="3" features="dev" base_features="" *args="":
    #!/usr/bin/env bash
    set -euo pipefail
    host="${OSO_PERF_HOST:?set OSO_PERF_HOST to an ssh host, a Mac that runs what is built here}"
    [[ "{{pairs}}" =~ ^[1-9][0-9]*$ ]] || { echo "error: not a number of pairs: {{pairs}}"; exit 1; }
    # The base is built with `base_features` if given, as winit against the native layer is.
    base_features="{{ if base_features == "" { features } else { base_features } }}"
    for f in "{{features}}" "$base_features"; do
        [[ "$f" =~ ^dev(,[a-z-]+)*$ ]] || { echo "error: features must start with dev: $f"; exit 1; }
    done
    rev=$(git rev-parse --verify "{{base}}^{commit}")
    new=$(git rev-parse --short HEAD)
    git diff --quiet HEAD || new="$new with changes"
    run=$(date +%Y%m%d-%H%M%S)
    out="target/perf/remote/$run"
    src="{{perf_remote_target}}/base-src"
    mkdir -p "$out"
    rm -rf "$src" && mkdir -p "$src"
    # The base from git alone, built apart; the harness of the working tree runs both sides.
    git archive "$rev" | tar -x -C "$src"
    cargo build --locked --release --manifest-path "$src/Cargo.toml" --target-dir "$PWD/{{perf_remote_target}}/base" -p oso --features "$base_features" --bin oso
    cargo build --locked --release --target-dir {{perf_remote_target}}/new -p oso --features "{{features}}" --bin oso --bin fake-lsp-server --example perf
    echo "base: {{base}} at ${rev:0:7} with $base_features; new: $new with {{features}}; host: $host" | tee "$out/what.txt"
    ssh "$host" sh -s -- check < "{{window_server_ports}}"
    ssh "$host" "mkdir -p oso-perf/$run"
    rsync -q "{{perf_remote_target}}/base/release/oso" "$host:oso-perf/$run/oso-base"
    rsync -q "{{perf_remote_target}}/new/release/oso" "$host:oso-perf/$run/oso-new"
    rsync -q "{{perf_remote_target}}/new/release/examples/perf" "$host:oso-perf/$run/perf"
    # Beside both sides' oso, where the harness looks for it (ADR 0138, step 12).
    rsync -q "{{perf_remote_target}}/new/release/fake-lsp-server" "$host:oso-perf/$run/fake-lsp-server"
    # Base first in each pair. Swapping during a run makes it worth less, so each says how much.
    ssh "$host" bash -s -- "$run" "{{pairs}}" {{args}} <<'REMOTE' | tee -a "$out/what.txt"
    set -euo pipefail
    cd "oso-perf/$1"
    pairs=$2
    shift 2
    swapouts() { vm_stat | awk '/Swapouts/ { gsub(/\./, "", $2); print $2 }'; }
    for pair in $(seq 1 "$pairs"); do
        for side in base new; do
            before=$(swapouts)
            caffeinate -d ./perf run --oso "./oso-$side" --out "$side-$pair.json" "$@" > "$side-$pair.log" 2>&1 \
                || { echo "perf-remote: $side of pair $pair failed"; tail -20 "$side-$pair.log"; exit 1; }
            echo "pair $pair, $side: $(( $(swapouts) - before )) swapouts"
        done
    done
    REMOTE
    ssh "$host" sh -s -- show < "{{window_server_ports}}" | tee -a "$out/what.txt"
    scp -q "$host:oso-perf/$run/*.json" "$host:oso-perf/$run/*.log" "$out/"
    ssh "$host" "rm -rf oso-perf/$run"
    status=0
    for pair in $(seq 1 {{pairs}}); do
        echo "━━ pair $pair"
        {{perf_remote_target}}/new/release/examples/perf compare "$out/base-$pair.json" "$out/new-$pair.json" \
            --summary "$out/summary-$pair.md" || status=1
    done
    echo "results in $out"
    exit $status

# Compare a result with a baseline, and fail on a large regression; a missing baseline passes with a note
perf-compare base new summary="target/perf/summary.md":
    cargo build --locked --release --target-dir {{perf_target}} -p oso --features dev --example perf
    {{perf_target}}/release/examples/perf compare "{{base}}" "{{new}}" --summary "{{summary}}"

# Time the incremental dev build of the tip crate after changing one file (median of 5)
build-time out="target/perf/build-time.json":
    cargo build --locked --release --target-dir {{perf_target}} -p oso --features dev --example perf
    {{perf_target}}/release/examples/perf build-time --out "{{out}}"

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# Test quality (ADR 0037, ADR 0050)
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Mutation-test oso-core (needs cargo-mutants); surviving mutants are listed in mutants.out/missed.txt
[positional-arguments]
mutants *args:
    #!/usr/bin/env bash
    # 2 and 3 say that mutants survived or timed out, which is what a run is
    # for. Anything else, such as tests failing before any mutation, is an error.
    status=0
    cargo mutants --package oso-core --no-shuffle --colors never "$@" || status=$?
    case "$status" in 0|2|3) exit 0 ;; *) exit "$status" ;; esac

# List entries of exclude_re in .cargo/mutants.toml that match no mutant, or more than the one they should; fails if there are any
mutants-exclusions:
    #!/usr/bin/env bash
    set -euo pipefail
    mutants=$(cargo mutants --list --package oso-core --no-config) \
        || { echo "cargo mutants --list failed, so the entries were not checked"; exit 1; }
    fail=0
    while IFS= read -r pattern; do
        count=$(grep -Ec -- "$pattern" <<<"$mutants" || true)
        case "$pattern" in
            *:\[0-9\]+:*) want=1 ;;
            *) want=$count; [ "$count" -gt 0 ] || want=any ;;
        esac
        if [ "$count" != "$want" ]; then
            echo "\`$pattern\` matches $count mutants"
            fail=1
        fi
    done < <(sed -n 's/^ *"\(.*\)",$/\1/p' .cargo/mutants.toml | sed 's/\\\\/\\/g')
    exit "$fail"

# Write a coverage summary as Markdown (needs cargo-llvm-cov and `rustup component add llvm-tools`)
coverage out="target/coverage/summary.md":
    #!/usr/bin/env bash
    set -euo pipefail
    out="{{out}}"
    json="$(dirname "$out")/coverage.json"
    mkdir -p "$(dirname "$out")"
    INSTA_UPDATE=no INSTA_FORCE_PASS=0 cargo llvm-cov --locked --workspace --all-features \
        --json --summary-only --output-path "$json"
    {
        echo "# Coverage"
        echo
        echo "Lines, functions and regions that \`cargo test\` runs, with the dev features, on $(uname -s). It is a"
        echo "map of what no test reaches, not a target (ADR 0037). The window, the event loop and the GPU cannot run"
        echo "here, so \`crates/oso\` and \`crates/oso-render\` read low. Code for other OSes is not counted at all,"
        echo "and neither are the end-to-end tests. Look at \`crates/oso-core\` first."
        echo
        echo "| Crate | Lines | Functions | Regions |"
        echo "|---|---:|---:|---:|"
        jq -r '
            def pct($kind): (map(.summary[$kind].covered) | add) as $hit
                | (map(.summary[$kind].count) | add) as $all
                | if $all == 0 then "-" else "\(($hit * 1000 / $all | round) / 10)%" end;
            .data[0].files
            | map(. + {crate: (.filename | capture("crates/(?<c>[^/]+)/").c)})
            | group_by(.crate)[]
            | "| \(.[0].crate) | \(pct("lines")) | \(pct("functions")) | \(pct("regions")) |"
        ' "$json"
        echo
        echo "<details><summary>By file, least covered first</summary>"
        echo
        echo "| File | Lines | Not run |"
        echo "|---|---:|---:|"
        jq -r '.data[0].files | sort_by(.summary.lines.percent)[]
            | "| \(.filename | sub(".*/crates/"; "crates/")) | \(.summary.lines.percent * 10 | round / 10)% | \(.summary.lines.count - .summary.lines.covered) |"' "$json"
        echo
        echo "</details>"
    } >"$out"
    echo "coverage: $out"

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# Architecture guardrails (ADR 0038)
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Update the public API snapshots in guardrails/public-api
# (needs `rustup toolchain install <nightly>`, `rustup target add` for
# api_target, and `cargo install --locked cargo-public-api@<version>`)
public-api:
    #!/usr/bin/env bash
    set -euo pipefail
    have=$(cargo public-api --version 2>/dev/null || true)
    [ "$have" = "cargo-public-api {{cargo_public_api}}" ] \
        || { echo "error: need cargo-public-api {{cargo_public_api}}, found '${have:-none}'"; exit 1; }
    # oso-syntax's grammars compile C, for which another OS has no Linux headers (ADR 0111).
    if [ "$(uname -s)" != Linux ]; then
        stubs=$(just c-stubs)
        export CC_x86_64_unknown_linux_gnu="$stubs/cc" AR_x86_64_unknown_linux_gnu="$stubs/ar"
    fi
    # rustdoc links nothing, so oso-term's build script skips building libghostty-vt (ADR 0120).
    export OSO_TERM_ENGINE=skip
    for crate in {{api_crates}}; do
        cargo +{{nightly}} public-api --color never -p "$crate" --all-features -ss \
            --target {{api_target}} > "guardrails/public-api/$crate.txt"
    done
    git diff --quiet -- Cargo.lock \
        || { echo "error: generating the snapshots changed Cargo.lock"; exit 1; }
    if [ "$(uname -s)" = Darwin ]; then just public-api-macos; fi

# Update the macOS snapshots: oso-platform's, which holds the native window layer (ADR 0070),
# and oso-browser's, whose browser is on macOS only (ADR 0206). Needs macOS, as their builds
# compile for it.
public-api-macos:
    #!/usr/bin/env bash
    set -euo pipefail
    have=$(cargo public-api --version 2>/dev/null || true)
    [ "$have" = "cargo-public-api {{cargo_public_api}}" ] \
        || { echo "error: need cargo-public-api {{cargo_public_api}}, found '${have:-none}'"; exit 1; }
    for crate in {{api_macos_crates}}; do
        cargo +{{nightly}} public-api --color never -p "$crate" --all-features -ss \
            --target {{api_macos_target}} > "guardrails/public-api/$crate-macos.txt"
    done
    git diff --quiet -- Cargo.lock \
        || { echo "error: generating the snapshots changed Cargo.lock"; exit 1; }

# Fail if a macOS API differs from its committed snapshot
public-api-macos-check: public-api-macos
    #!/usr/bin/env bash
    set -euo pipefail
    snapshots=()
    for crate in {{api_macos_crates}}; do snapshots+=("guardrails/public-api/$crate-macos.txt"); done
    untracked=$(git ls-files --others --exclude-standard -- "${snapshots[@]}")
    if ! git diff --exit-code -- "${snapshots[@]}" || [ -n "$untracked" ]; then
        echo "error: the macOS API differs from its snapshots (above)."
        echo "Run 'just public-api-macos' and commit them (ADR 0038, ADR 0070, ADR 0206)."
        exit 1
    fi
    echo "public API on macOS: matches the snapshots"

# Fail if the public API differs from the committed snapshots
public-api-check: public-api
    #!/usr/bin/env bash
    set -euo pipefail
    untracked=$(git ls-files --others --exclude-standard -- guardrails/public-api)
    if ! git diff --exit-code -- guardrails/public-api || [ -n "$untracked" ]; then
        echo "error: the public API differs from guardrails/public-api (above)."
        echo "Run 'just public-api' and commit the snapshots. A new public trait or"
        echo "module is a structural change and needs an ADR (ADR 0038)."
        exit 1
    fi
    echo "public API: matches the snapshots"

# Write the design health report (ADR 0038) as Markdown. Its clippy run
# uses a changed config, so the next `just lint` re-lints the workspace.
health-report out="target/design-health.md":
    #!/usr/bin/env bash
    set -euo pipefail
    out="{{out}}"
    mkdir -p "$(dirname "$out")"
    tmp=$(mktemp -d)
    since=$(git rev-list -1 --before="7 days ago" HEAD || true)
    # The checkout from 7 days ago, for the growth of files and edges.
    base=
    if [ -n "$since" ]; then
        base="$tmp/base"
        git worktree add -q --detach "$base" "$since"
    fi
    trap '[ -z "$base" ] || git worktree remove --force "$base"; rm -rf "$tmp"' EXIT
    OSO_HEALTH_REPORT="$tmp/tests.md" OSO_HEALTH_BASE="$base" \
        cargo test --locked -q -p oso --test architecture \
        -- --ignored --exact design_health_report >/dev/null
    # Clippy lists every function over 40 lines. Functions with an
    # #[expect(clippy::too_many_lines)] are listed separately below. The top 15
    # are cut with sed, not head: under pipefail, head's early exit kills sort.
    sed 's/^too-many-lines-threshold = .*/too-many-lines-threshold = 40/' clippy.toml >"$tmp/clippy.toml"
    { CLIPPY_CONF_DIR="$tmp" cargo clippy --locked --workspace --all-targets --all-features \
        --message-format=short -- -W clippy::too_many_lines 2>&1 || true; } \
        | sed -n 's|^\([^:]*:[0-9]*\):[0-9]*: .*too many lines (\([0-9]*\)/40).*|\2 \1|p' \
        | sort -rn | sed -n '1,15p' >"$tmp/functions"
    {
        echo "# Design health report"
        echo
        echo "Commit $(git rev-parse --short HEAD). Compared with ${since:+$(git rev-parse --short "$since"), }the state 7 days ago."
        echo
        cat "$tmp/tests.md"
        echo
        echo "## Largest functions (over 40 lines; the limit is 80)"
        echo
        echo "| Lines | Function at |"
        echo "|---:|---|"
        while read -r lines at; do echo "| $lines | \`$at\` |"; done <"$tmp/functions"
        echo
        echo "## Size exceptions"
        echo
        echo "Allowlisted files (guardrails/size-allowlist.txt):"
        echo
        grep -Ev '^[[:space:]]*(#|$)' guardrails/size-allowlist.txt | sed 's/^/- /' || echo "- none"
        echo
        echo "Functions with an \`#[expect]\` for a size or complexity lint:"
        echo
        grep -rnE 'clippy::(too_many_lines|cognitive_complexity)' crates --include='*.rs' \
            | grep -v '^crates/oso/tests/architecture' | cut -d: -f1,2 | sed 's/^/- /' || echo "- none"
        echo
        echo "## Changes in the last 7 days"
        echo
        if [ -z "$since" ]; then
            echo "No history from 7 days ago."
        else
            echo "Commits touching the crate graph or the guardrails:"
            echo
            git log --format='- %h %s' "$since"..HEAD -- Cargo.toml 'crates/*/Cargo.toml' guardrails/ \
                | grep . || echo "- none"
            echo
            echo "New packages in Cargo.lock:"
            echo
            comm -13 <(git show "$since:Cargo.lock" | grep '^name = ' | sort -u) \
                <(grep '^name = ' Cargo.lock | sort -u) | sed 's/^name = /- /' | grep . || echo "- none"
            echo
            echo "Public API size (lines in guardrails/public-api):"
            echo
            for crate in {{api_crates}}; do
                f="guardrails/public-api/$crate.txt"
                now=$(wc -l <"$f" | tr -d ' ')
                if git cat-file -e "$since:$f" 2>/dev/null; then
                    echo "- $crate: $now (was $(git show "$since:$f" | wc -l | tr -d ' '))"
                else
                    echo "- $crate: $now (new)"
                fi
            done
        fi
        echo
        echo "## Surviving mutants"
        echo
        # CI puts the last weekly run's lists here (ADR 0050). The list is
        # capped so that the issue stays within GitHub's limit on its size.
        if [ -f mutants.out/missed.txt ]; then
            if [ -f mutants.out/run.md ]; then cat mutants.out/run.md; echo; fi
            count() { if [ -f "mutants.out/$1.txt" ]; then wc -l <"mutants.out/$1.txt" | tr -d ' '; else echo 0; fi; }
            echo "Missed $(count missed), caught $(count caught), timed out $(count timeout), unviable $(count unviable)."
            echo
            # The lists are data from another job, so nothing in them may leave
            # its code span. Rust signatures hold no backticks.
            span() { tr -d '`' | cut -c1-300 | sed 's/.*/- `&`/'; }
            head -n {{mutants_listed}} mutants.out/missed.txt | span
            more=$(($(count missed) - {{mutants_listed}}))
            if [ "$more" -gt 0 ]; then echo; echo "And $more more, in the run's artifact."; fi
            if [ -s mutants.out/exclusions.txt ]; then
                echo
                echo "Problems with the entries in \`.cargo/mutants.toml\`:"
                echo
                head -n 20 mutants.out/exclusions.txt | span
            fi
        else
            echo "Not collected: no weekly mutation run with results (\`mutants.yml\`, ADR 0050)."
        fi
    } >"$out"
    echo "design health report: $out"

# The cache is outside the repository: $OSO_VENDOR_DIR, by default ~/.cache/oso/vendor. Needs
# curl and minisign. build.rs never downloads; it checks the sha256 again before it unpacks.
# Fetch libghostty-vt's release for oso-term and check its signature and sha256 (ADR 0120)
ghostty-vt:
    #!/usr/bin/env bash
    set -euo pipefail
    lock=crates/oso-term/ghostty-vt.lock
    field() { awk -v k="$1" '$1 == k { print $2 }' "$lock"; }
    sha256() {
        if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi \
            | cut -d' ' -f1
    }
    command -v minisign >/dev/null || { echo "error: needs minisign"; exit 1; }
    version=$(field version)
    url=$(field url)
    key=$(field minisign)
    dir="${OSO_VENDOR_DIR:-$HOME/.cache/oso/vendor}/libghostty-vt-$version"
    mkdir -p "$dir"
    awk '$1 == "source" || $1 == "deps" { print $2, $3 }' "$lock" | while read -r name sum; do
        for file in "$name" "$name.minisig"; do
            [ -f "$dir/$file" ] && continue
            curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 \
                --output "$dir/$file.part" "$url/$file"
            mv "$dir/$file.part" "$dir/$file"
        done
        if ! minisign -V -q -P "$key" -m "$dir/$name" -x "$dir/$name.minisig"; then
            rm -f "$dir/$name" "$dir/$name.minisig"
            echo "error: $name does not match its signature; removed"; exit 1
        fi
        if [ "$(sha256 "$dir/$name")" != "$sum" ]; then
            rm -f "$dir/$name" "$dir/$name.minisig"
            echo "error: $name does not match the sha256 in $lock; removed"; exit 1
        fi
    done
    echo "libghostty-vt $version: ok ($dir)"

# Restarts after each stop. Runs on the Mac mini, never in CI. Each run writes
# target/fuzz-term/<time>-<optimize>/report.txt: SLOW lines, STOP lines naming the input that
# stopped the process, and a summary. More settings pass through the environment
# (OSO_TERM_FUZZ_NO_RESIZE, OSO_TERM_FUZZ_SCROLLBACK; see crates/oso-term/src/terminal/fuzz.rs).
# Fuzz oso-term's engine for `minutes`, libghostty-vt built ReleaseFast or ReleaseSafe (ADR 0120)
fuzz-term minutes="60" optimize="ReleaseFast" seed="":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{optimize}}" in ReleaseFast|ReleaseSafe) ;; *) echo "error: ReleaseFast or ReleaseSafe"; exit 1;; esac
    [[ "{{minutes}}" =~ ^[0-9]+$ ]] || { echo "error: not a number of minutes: {{minutes}}"; exit 1; }
    dir="$PWD/target/fuzz-term/$(date +%Y%m%d-%H%M%S)-{{optimize}}"
    mkdir -p "$dir"
    export OSO_GHOSTTY_VT_OPTIMIZE={{optimize}}
    bin=$(cargo test --locked --release -p oso-term --lib --no-run --message-format=json \
        | sed -n 's|.*"executable":"\([^"]*\)".*|\1|p' | tail -n 1)
    [ -x "$bin" ] || { echo "error: no test binary"; exit 1; }
    seed="{{seed}}"
    seed="${seed:-$(( (RANDOM << 15) | RANDOM ))}"
    first=0
    end=$(( $(date +%s) + {{minutes}} * 60 ))
    report="$dir/report.txt"
    echo "fuzz-term: seed $seed, {{optimize}}, {{minutes}} min, in $dir"
    while [ "$(date +%s)" -lt "$end" ]; do
        OSO_TERM_FUZZ_SECONDS=$(( end - $(date +%s) )) OSO_TERM_FUZZ_SEED="$seed" \
            OSO_TERM_FUZZ_FIRST="$first" OSO_TERM_FUZZ_STATE="$dir/state" \
            OSO_TERM_FUZZ_REPORT="$report" \
            "$bin" --ignored --exact terminal::fuzz::long --test-threads=1 >"$dir/last.log" 2>&1 &
        pid=$!
        # A watchdog: an input that holds the process for 60 s, or 4 GB of memory, is a stop.
        last="" since=$(date +%s) why=""
        while kill -0 "$pid" 2>/dev/null; do
            sleep 2
            now=$(cat "$dir/state" 2>/dev/null || true)
            if [ "$now" != "$last" ]; then last="$now" since=$(date +%s); fi
            rss=$(ps -o rss= -p "$pid" 2>/dev/null | tr -d ' ' || true)
            if [ $(( $(date +%s) - since )) -gt 60 ]; then why="hang"; fi
            if [ -n "$rss" ] && [ "$rss" -gt 4000000 ]; then why="memory ${rss} KB"; fi
            if [ -n "$why" ]; then kill -9 "$pid" 2>/dev/null || true; break; fi
        done
        status=0
        wait "$pid" || status=$?
        if [ "$status" -eq 0 ] && [ -z "$why" ]; then break; fi
        stopped=$(( 10#$(cat "$dir/state") ))
        echo "STOP iteration $stopped seed $seed: ${why:-exit $status}" | tee -a "$report"
        tail -n 20 "$dir/last.log" > "$dir/stop-$stopped.log"
        first=$(( stopped + 1 ))
    done
    grep -c '^STOP' "$report" | sed 's/^/stops: /' || true
    grep -c '^SLOW' "$report" | sed 's/^/slow: /' || true
    echo "report: $report"

# Check dependencies against deny.toml (advisories, licenses, sources, bans)
deny:
    cargo deny check

# Check Cargo.lock against the RustSec advisory database
audit:
    cargo audit

# Scan the full git history for secrets
secrets:
    gitleaks git --redact

# Fail on a conflict marker in a tracked file, as the architecture test does, without a
# build: for CI's docs-only path (ADR 0038)
markers:
    #!/usr/bin/env bash
    set -euo pipefail
    # A line may end in CR LF, as in the architecture test.
    if git grep -nE $'^(<{7}|\\|{7}|>{7})( |\r?$)|^={7}\r?$'; then
        echo "error: conflict markers above; finish resolving the merge, or write a heading with '#'."
        exit 1
    fi
    echo "conflict markers: none"

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# Docs
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Generate documentation and open it in the browser (excludes dependencies)
doc:
    cargo doc --locked --workspace --open --no-deps

# List the ADRs with their status, read from each file; `just adrs Proposed` keeps the
# lines that contain the word (docs/dev/adr/README.md)
[positional-arguments]
adrs filter="":
    #!/usr/bin/env bash
    set -euo pipefail
    for f in docs/dev/adr/[0-9][0-9][0-9][0-9]-*.md; do
        title=$(head -n 1 "$f")
        status=$(grep -m 1 '^- Status:' "$f" || true)
        printf '%s  (%s)\n' "${title#\# }" "${status#- Status: }"
    done | { grep -F -- "${1:-}" || true; }

# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
# Clean
# ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

# Remove all build artifacts
clean:
    cargo clean

# Removes debug objects no binary names, and units and incremental caches no `just ci` build
# uses that nothing touched for --days days (default 3), such as those of a Cargo.lock before
# the last merge, and other targets' directories untouched as long. It first runs the `just ci`
# builds. Removing something still in use costs only a rebuild.

# Remove stale build outputs from this worktree's target/ only (ADR 0139); --dry-run lists them; needs jq and perl
[positional-arguments]
prune-target *args:
    #!/usr/bin/env bash
    set -euo pipefail
    dry=0
    days=3
    while [ $# -gt 0 ]; do
        case "$1" in
            --dry-run) dry=1 ;;
            --days) shift; days=${1:-} ;;
            *) echo "usage: just prune-target [--dry-run] [--days N]" >&2; exit 2 ;;
        esac
        shift
    done
    [[ $days =~ ^[0-9]+$ ]] || { echo "error: --days takes a whole number" >&2; exit 2; }
    target="$(pwd -P)/target"
    debug="$target/debug"
    # A target directory set elsewhere, such as one shared between worktrees, holds builds
    # this worktree does not know about.
    meta=$(cargo metadata --locked --no-deps --format-version 1 \
        | jq -r '.target_directory + "\t" + (.build_directory // .target_directory)')
    if [ "$meta" != "$target"$'\t'"$target" ]; then
        echo "error: cargo builds in ${meta%%$'\t'*}, not $target, so nothing was removed" >&2
        exit 1
    fi
    for dir in "$target" "$debug" "$debug"/{.fingerprint,build,deps,examples,incremental}; do
        if [ -L "$dir" ]; then
            echo "error: ${dir#"$target"/} is a symbolic link, so nothing was removed" >&2
            exit 1
        fi
    done
    [ -d "$debug" ] || { echo "nothing to prune"; exit 0; }
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    : > "$tmp/remove"
    mtime() { stat -c %Y "$1" 2>/dev/null || stat -f %m "$1"; }


    # The units the `just ci` builds use: keep these in step with check, lint, test, e2e and
    # clippy-windows. A failed build would leave the list short, so a failure stops here.
    : > "$tmp/paths"
    : > "$tmp/own"
    units() {
        cargo "$@" > "$tmp/run.json" \
            || { echo "error: a just ci build failed, so nothing was removed" >&2; exit 1; }
        jq -r 'select(.reason == "compiler-artifact" or .reason == "build-script-executed")
            | (.filenames[]?, .executable // empty, .out_dir // empty)' "$tmp/run.json" >> "$tmp/paths"
        # Each unit of oso's own crates, by crate name and hash. A binary or example built
        # for tests is named only by its copy without the hash, which every build refreshes
        # and the next one may take over, so it is matched to its unit now.
        jq -r 'select(.reason == "compiler-artifact" and (.package_id | startswith("path+")))
            | (.target.name | gsub("-"; "_")) + "\t" + .filenames[0]' "$tmp/run.json" \
            | while IFS=$'\t' read -r crate path; do
                if [[ ${path#"$debug"/} =~ -([0-9a-f]{16})(/|\.|$) ]]; then
                    printf '%s\t%s\n' "$crate" "${BASH_REMATCH[1]}"
                    continue
                fi
                for unit in "${path%/*}/${path##*/}"-* "${path%/*}/deps/${path##*/}"-*; do
                    if [[ ${unit##*/} =~ ^.+-[0-9a-f]{16}$ ]] && [ -f "$unit" ] && cmp -s "$path" "$unit"; then
                        printf '%s\t%s\n' "$crate" "${unit##*-}"
                    fi
                done
            done >> "$tmp/own"
    }
    units check -q --locked --workspace --message-format=json
    units clippy -q --locked --workspace --all-targets --message-format=json -- -D warnings
    units clippy -q --locked --workspace --all-targets --all-features --message-format=json -- -D warnings
    units test -q --locked --workspace --no-run --message-format=json
    units test -q --locked --workspace --all-features --exclude oso-core --exclude oso-syntax --no-run --message-format=json
    # And the builds of `just e2e` and, once it has run here, `just clippy-windows`.
    units test -q --locked -p oso --features dev --test e2e --no-run --message-format=json
    if [ -d "$target/x86_64-pc-windows-msvc" ]; then
        stubs=$(just c-stubs)
        (
            export CC_x86_64_pc_windows_msvc="$stubs/cc" AR_x86_64_pc_windows_msvc="$stubs/ar"
            units clippy -q --locked --workspace --all-targets --all-features \
                --target x86_64-pc-windows-msvc --message-format=json -- -D warnings
        ) || exit 1
    fi
    { { grep -oE -- '-[0-9a-f]{16}(/|\.|$)' "$tmp/paths" || true; } | cut -c2-17; cut -f2 "$tmp/own"; } \
        | sort -u > "$tmp/live"
    # When cargo last started each of these units, which is when its incremental cache's
    # newest session started.
    sort -u "$tmp/own" | while IFS=$'\t' read -r crate hash; do
        for stamp in "$debug/.fingerprint"/*-"$hash"/invoked.timestamp; do
            if [ -f "$stamp" ]; then printf '%s\t%s\n' "$crate" "$(mtime "$stamp")"; fi
        done
    done > "$tmp/started"

    # Everything below holds cargo's lock on target/debug, so no build in this worktree runs
    # while outputs are chosen and removed. A build already running is waited for.
    cat > "$tmp/locked.sh" <<'LOCKED'
    set -euo pipefail
    mtime() { stat -c %Y "$1" 2>/dev/null || stat -f %m "$1"; }
    # Touched within $days days. A look that fails counts as touched.
    recent() { local found; found=$(find "$1" -mtime "-$days" -print -quit 2>/dev/null) || return 0; [ -n "$found" ]; }

    # 1. Objects a test binary's debug map no longer names (macOS, split-debuginfo unpacked).
    # Each relink names new ones and leaves the old. Objects of the last hour may belong to a
    # link still running.
    if [ "$(uname)" = Darwin ]; then
        for dir in "$debug/deps" "$debug/examples"; do
            [ -d "$dir" ] || continue
            find "$dir" -maxdepth 1 -type f -name '*.rcgu.o' -mmin +60 > "$tmp/objects"
            sed -E 's|^(.*/[^/.]+)\.[^/]*$|\1|' "$tmp/objects" | sort -u | while IFS= read -r exe; do
                if [ -e "$exe" ]; then
                    nm -ap "$exe" 2>/dev/null | awk '$5 == "OSO" { sub(/.* OSO /, ""); n = split($0, p, "/"); print p[n] }' \
                        | sort -u > "$tmp/named" || true
                    # A binary nm cannot read keeps all its objects.
                    [ -s "$tmp/named" ] || continue
                else
                    : > "$tmp/named"
                fi
                { grep -F -- "$exe." "$tmp/objects" || true; } | awk -v named="$tmp/named" '
                    BEGIN { while ((getline o < named) > 0) kept[o] = 1 }
                    { n = split($0, p, "/"); if (!(p[n] in kept)) print }'
            done >> "$tmp/remove"
        done
    fi
    objects=$(wc -l < "$tmp/remove" | tr -d ' ')

    # 2. Units no just ci build uses and nothing touched for $days days, such as those of a
    # Cargo.lock before the last merge.
    : > "$tmp/stale"
    for fingerprint in "$debug/.fingerprint"/*; do
        unit=${fingerprint##*/}
        hash=${unit##*-}
        [[ $hash =~ ^[0-9a-f]{16}$ ]] || continue
        grep -qxF -- "$hash" "$tmp/live" && continue
        recent "$fingerprint" && continue
        printf '%s\n' "$hash" >> "$tmp/stale"
        printf '%s\n' "$fingerprint" >> "$tmp/remove"
        if [ -e "$debug/build/$unit" ]; then printf '%s\n' "$debug/build/$unit" >> "$tmp/remove"; fi
    done
    stale=$(wc -l < "$tmp/stale" | tr -d ' ')
    for dir in "$debug/deps" "$debug/examples"; do
        [ -d "$dir" ] || continue
        find "$dir" -mindepth 1 -maxdepth 1 | awk -v stale="$tmp/stale" '
            BEGIN { while ((getline h < stale) > 0) gone[h] = 1 }
            { n = split($0, p, "/"); name = p[n]; sub(/\..*/, "", name)
              if (match(name, /-[0-9a-f]+$/) && RLENGTH == 17 && (substr(name, RSTART + 1) in gone)) print }'
    done >> "$tmp/remove"

    # 3. Incremental caches whose newest session no unit above started, untouched for $days
    # days. A session is named after the microsecond it started, in base 36.
    for cache in "$debug/incremental"/*; do
        [ -d "$cache" ] || continue
        name=${cache##*/}
        newest=$(for session in "$cache"/s-*; do
            case $session in *.lock) ;; *) session=${session##*/}; session=${session#s-}; echo "${session%%-*}" ;; esac
        done | awk '{ n = 0; for (i = 1; i <= length($0); i++) n = n * 36 + index("0123456789abcdefghijklmnopqrstuvwxyz", substr($0, i, 1)) - 1
                      if (n > max) max = n } END { printf "%.0f", max / 1e6 }')
        printf '%s\t%s\t%s\n' "${name%-*}" "$newest" "$cache"
    done | awk -F '\t' -v started="$tmp/started" '
        BEGIN { while ((getline line < started) > 0) { split(line, f, "\t"); at[f[1]] = at[f[1]] " " f[2] } }
        { n = split(at[$1], t, " "); used = 0
          for (i = 1; i <= n; i++) if (t[i] - $2 <= 5 && $2 - t[i] <= 5) used = 1
          if (!used) print $3 }' > "$tmp/caches-old"
    while IFS= read -r cache; do
        recent "$cache" || printf '%s\n' "$cache" >> "$tmp/remove"
    done < "$tmp/caches-old"

    # 4. The directories of clippy-windows, public-api and public-api-macos, untouched for
    # $days days.
    for dir in x86_64-pc-windows-msvc {{api_target}} {{api_macos_target}}; do
        dir="$target/$dir"
        [ -d "$dir" ] && [ ! -L "$dir" ] || continue
        recent "$dir" || printf '%s\n' "$dir" >> "$tmp/remove"
    done

    sort -u "$tmp/remove" -o "$tmp/remove"
    if awk -v t="$target/" 'index($0, t) != 1 || index($0, "/../") { bad = 1 } END { exit !bad }' "$tmp/remove"; then
        echo "error: a path outside $target was listed, so nothing was removed" >&2
        exit 1
    fi
    # Each directory that holds a listed path must be where its name says, with no link on
    # the way.
    sed 's|/[^/]*$||' "$tmp/remove" | sort -u | while IFS= read -r dir; do
        if [ "$(cd -P -- "$dir" && pwd -P)" != "$dir" ]; then
            echo "error: $dir leads outside $target, so nothing was removed" >&2
            exit 1
        fi
    done
    if [ ! -s "$tmp/remove" ]; then echo "nothing to prune"; exit 0; fi
    kib=$(tr '\n' '\0' < "$tmp/remove" | xargs -0 du -sk | awk '{ s += $1 } END { print s + 0 }')
    awk -v n="${#target}" '!/\.rcgu\.o$/ { print "target" substr($0, n + 1) }' "$tmp/remove"
    echo "$objects unreferenced objects, $stale stale units, about $((kib / 1024)) MiB in all"
    if [ "$dry" = 1 ]; then echo "dry run: nothing removed"; exit 0; fi
    tr '\n' '\0' < "$tmp/remove" | xargs -0 rm -rf --
    echo "removed"
    LOCKED
    export target debug tmp days dry
    perl -MFcntl=:flock -e 'BEGIN { $^F = 255 } open(my $lock, ">>", shift) or die "lock: $!\n";
        flock($lock, LOCK_EX) or die "lock: $!\n"; exec @ARGV or die "exec: $!\n"' \
        "$debug/.cargo-lock" bash "$tmp/locked.sh"
