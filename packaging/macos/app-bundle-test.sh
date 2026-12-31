#!/usr/bin/env bash
# Tests app-bundle.sh's and browser-bundle.sh's signing and checks on bundles of stand-in
# programs (copies of /usr/bin/true) in a temporary directory, signed ad hoc: no keychain is
# read. Every oso.app holds the view helper (ADR 0231), a native session's host (ADR 0312)
# and the device helper (ADR 0357) beside oso, each signed on its own with the hardened runtime and
# no entitlements. The smoke run of a dist's zip is tested on bundles of stand-ins compiled here
# with cc, which act as oso, the helpers and the host do from no window.
# `just script-tests` runs it, and so `just ci`.
set -euo pipefail

case "$(uname -s)" in
    Darwin) ;;
    *) echo "skip app-bundle-test.sh: oso.app is macOS only"; exit 0 ;;
esac

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
failed=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

stand_in=$tmp/true
cp /usr/bin/true "$stand_in"
chmod 755 "$stand_in"

# A new bundle at `$tmp/$1/oso.app`; with `no-helper`, `no-host` or `no-device`, its view
# helper, its session host or its device helper taken out again.
bundle() {
    local dir=$tmp/$1
    mkdir -p "$dir/work"
    "$here/app-bundle.sh" assemble "$dir/oso.app" "$stand_in" 1.2.3 "$dir/work" "$stand_in" \
        "$stand_in" "$stand_in"
    [ "${2:-}" != no-helper ] || rm "$dir/oso.app/Contents/MacOS/oso-view-helper"
    [ "${2:-}" != no-host ] || rm "$dir/oso.app/Contents/MacOS/oso-session-host"
    [ "${2:-}" != no-device ] || rm "$dir/oso.app/Contents/MacOS/oso-device-helper"
    echo "$dir/oso.app"
}

pass() {
    local name=$1
    shift
    if out=$("$@" 2>&1); then
        echo "ok: $name"
    else
        echo "FAILED: $name: $out"
        failed=1
    fi
}

# Passes when the command fails and says `want`.
refuse() {
    local name=$1 want=$2
    shift 2
    if out=$("$@" 2>&1); then
        echo "FAILED: $name: it passed"
        failed=1
    elif grep -qF -- "$want" <<< "$out"; then
        echo "ok: $name"
    else
        echo "FAILED: $name: it said $out"
        failed=1
    fi
}

app=$(bundle plain)
pass "a bundle is signed ad hoc" "$here/app-bundle.sh" sign "$app" - none
pass "a signed bundle with its two helpers and session host passes" \
    "$here/app-bundle.sh" check "$app"
for part in view-helper session-host device-helper; do
    details=$(codesign --display --verbose=1 "$app/Contents/MacOS/oso-$part" 2>&1)
    if grep -q "^Identifier=io.github.wakamenod.oso.$part\$" <<< "$details"; then
        echo "ok: the $part has an identifier of its own"
    else
        echo "FAILED: the $part's identifier: $details"
        failed=1
    fi
done

refuse "assembling needs the view helper" "no view helper executable" \
    "$here/app-bundle.sh" assemble "$tmp/none.app" "$stand_in" 1.2.3 "$tmp" "$tmp/missing" \
    "$stand_in" "$stand_in"
refuse "assembling needs the session host" "no session host executable" \
    "$here/app-bundle.sh" assemble "$tmp/none.app" "$stand_in" 1.2.3 "$tmp" "$stand_in" \
    "$tmp/missing" "$stand_in"
refuse "assembling needs the device helper" "no device helper executable" \
    "$here/app-bundle.sh" assemble "$tmp/none.app" "$stand_in" 1.2.3 "$tmp" "$stand_in" \
    "$stand_in" "$tmp/missing"

app=$(bundle no-helper no-helper)
refuse "signing needs the view helper" "has no view helper" \
    "$here/app-bundle.sh" sign "$app" - none
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a bundle without its view helper fails" "has no view helper" \
    "$here/app-bundle.sh" check "$app"

app=$(bundle no-host no-host)
refuse "signing needs the session host" "has no session host" \
    "$here/app-bundle.sh" sign "$app" - none
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a bundle without its session host fails" "has no session host" \
    "$here/app-bundle.sh" check "$app"

app=$(bundle no-device no-device)
refuse "signing needs the device helper" "has no device helper" \
    "$here/app-bundle.sh" sign "$app" - none
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a bundle without its device helper fails" "has no device helper" \
    "$here/app-bundle.sh" check "$app"

app=$(bundle extra)
cp "$stand_in" "$app/Contents/Resources/other"
"$here/app-bundle.sh" sign "$app" - none >/dev/null
refuse "another Mach-O fails" "holds another Mach-O" "$here/app-bundle.sh" check "$app"

# The helper signed again after the bundle: with entitlements, or with no hardened runtime.
# The bundle is sealed again over it, so only the helper's own signature is wrong.
app=$(bundle entitled)
"$here/app-bundle.sh" sign "$app" - none >/dev/null
cat > "$tmp/entitlements.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>com.apple.security.cs.disable-library-validation</key><true/></dict></plist>
PLIST
codesign --force --sign - --options runtime --entitlements "$tmp/entitlements.plist" \
    "$app/Contents/MacOS/oso-view-helper" 2>/dev/null
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a view helper with entitlements fails" "has entitlements" \
    "$here/app-bundle.sh" check "$app"

app=$(bundle no-runtime)
"$here/app-bundle.sh" sign "$app" - none >/dev/null
codesign --force --sign - "$app/Contents/MacOS/oso-view-helper" 2>/dev/null
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a view helper with no hardened runtime fails" "no hardened runtime" \
    "$here/app-bundle.sh" check "$app"

# The same for the session host.
app=$(bundle host-entitled)
"$here/app-bundle.sh" sign "$app" - none >/dev/null
codesign --force --sign - --options runtime --entitlements "$tmp/entitlements.plist" \
    "$app/Contents/MacOS/oso-session-host" 2>/dev/null
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a session host with entitlements fails" "oso-session-host has entitlements" \
    "$here/app-bundle.sh" check "$app"

app=$(bundle host-no-runtime)
"$here/app-bundle.sh" sign "$app" - none >/dev/null
codesign --force --sign - "$app/Contents/MacOS/oso-session-host" 2>/dev/null
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a session host with no hardened runtime fails" "oso-session-host has no hardened runtime" \
    "$here/app-bundle.sh" check "$app"

# The same for the device helper.
app=$(bundle device-entitled)
"$here/app-bundle.sh" sign "$app" - none >/dev/null
codesign --force --sign - --options runtime --entitlements "$tmp/entitlements.plist" \
    "$app/Contents/MacOS/oso-device-helper" 2>/dev/null
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a device helper with entitlements fails" "oso-device-helper has entitlements" \
    "$here/app-bundle.sh" check "$app"

app=$(bundle device-no-runtime)
"$here/app-bundle.sh" sign "$app" - none >/dev/null
codesign --force --sign - "$app/Contents/MacOS/oso-device-helper" 2>/dev/null
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a device helper with no hardened runtime fails" \
    "oso-device-helper has no hardened runtime" "$here/app-bundle.sh" check "$app"

# With the browser's helper apps and no framework, as a dev bundle before `just cef-unpack`.
app=$(bundle browser)
"$here/browser-bundle.sh" assemble "$app" "$stand_in" 1.2.3
pass "a browser bundle is signed ad hoc" "$here/browser-bundle.sh" sign "$app" - none
pass "a signed browser bundle with its view helper passes" "$here/browser-bundle.sh" check "$app"
app=$(bundle browser-no-helper no-helper)
"$here/browser-bundle.sh" assemble "$app" "$stand_in" 1.2.3
refuse "a browser bundle is not signed without its view helper" "has no view helper" \
    "$here/browser-bundle.sh" sign "$app" - none
app=$(bundle browser-no-host no-host)
"$here/browser-bundle.sh" assemble "$app" "$stand_in" 1.2.3
refuse "a browser bundle is not signed without its session host" "has no session host" \
    "$here/browser-bundle.sh" sign "$app" - none
app=$(bundle browser-no-device no-device)
"$here/browser-bundle.sh" assemble "$app" "$stand_in" 1.2.3
refuse "a browser bundle is not signed without its device helper" "has no device helper" \
    "$here/browser-bundle.sh" sign "$app" - none

# The zip of a signed app whose files carry extended attributes, as on the dist build Mac.
app=$(bundle zip)
"$here/app-bundle.sh" sign "$app" - none >/dev/null
find "$app" -type f -exec xattr -w com.example.provenance x {} \;
pass "zip: an app whose files carry extended attributes" \
    "$here/app-bundle.sh" zip "$app" "$tmp/zip/clean.zip"
pass "zip: no AppleDouble entry" \
    bash -c "! zipinfo -1 '$tmp/zip/clean.zip' | grep -q '\._'"
mkdir "$tmp/zip/out"
ditto -x -k --norsrc --noextattr --noqtn --noacl "$tmp/zip/clean.zip" "$tmp/zip/out"
pass "zip: unpacked with no Mac metadata, it still verifies" \
    codesign --verify --strict --deep "$tmp/zip/out/oso.app"
ditto -c -k --keepParent "$app" "$tmp/zip/plain.zip"
refuse "check-zip: a plain ditto zip, with ._ entries" "AppleDouble or __MACOSX entries" \
    "$here/app-bundle.sh" check-zip "$tmp/zip/plain.zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$tmp/zip/sequestered.zip"
refuse "check-zip: a __MACOSX folder" "AppleDouble or __MACOSX entries" \
    "$here/app-bundle.sh" check-zip "$tmp/zip/sequestered.zip"

# The scripts as they are once a dist holds the device helper, and as they are while it does not:
# `dist_device_helper` alone differs, and both stay tested whichever this checkout has.
for has in yes no; do
    mkdir "$tmp/kit-$has"
    cp "$here"/*.sh "$here"/*.plist "$here"/*.png "$tmp/kit-$has/"
    sed -i '' "s/^dist_device_helper=.*/dist_device_helper=$has/" "$tmp/kit-$has/app-bundle.sh"
    pass "the scripts with dist_device_helper=$has" \
        grep -qx "dist_device_helper=$has" "$tmp/kit-$has/app-bundle.sh"
done

# A bundle with the dist mark, whole, then as `dist-parts` leaves it, from kit $1.
marked() {
    local app
    app=$(bundle "$2")
    printf '1\n' > "$app/Contents/Resources/distribution"
    "$here/browser-bundle.sh" assemble "$app" "$stand_in" 1.2.3
    [ "${3:-}" = whole ] || "$tmp/kit-$1/app-bundle.sh" dist-parts "$app"
    echo "$app"
}
device=Contents/MacOS/oso-device-helper
app=$(marked yes dist-with)
pass "a dist with the helper holds it" test -f "$app/$device"
pass "a dist with the helper is signed" "$tmp/kit-yes/browser-bundle.sh" sign "$app" - none
pass "a dist with the helper passes" "$tmp/kit-yes/browser-bundle.sh" check "$app"
refuse "a dist with the helper fails where it must hold none" "must not hold yet" \
    "$tmp/kit-no/browser-bundle.sh" check "$app"
app=$(marked no dist-without)
pass "a dist without the helper holds none" test ! -e "$app/$device"
pass "a dist without the helper is signed" "$tmp/kit-no/browser-bundle.sh" sign "$app" - none
pass "a dist without the helper passes" "$tmp/kit-no/browser-bundle.sh" check "$app"
refuse "a dist without the helper fails where it must hold it" "has no device helper" \
    "$tmp/kit-yes/browser-bundle.sh" check "$app"
app=$(marked no dist-half whole)
refuse "a dist that must hold no helper is not signed with one" "must not hold yet" \
    "$tmp/kit-no/browser-bundle.sh" sign "$app" - none
app=$(bundle install)
refuse "only a dist leaves the helper out" "is not marked as a dist" \
    "$tmp/kit-no/app-bundle.sh" dist-parts "$app"
"$here/browser-bundle.sh" assemble "$app" "$stand_in" 1.2.3
"$tmp/kit-no/browser-bundle.sh" sign "$app" - none >/dev/null
pass "an install holds the helper while a dist does not" \
    "$tmp/kit-no/browser-bundle.sh" check "$app"
kit=$tmp/kit-yes

# The smoke run of a dist's zip (ADR 0205): stand-ins that act, by the name they are run as, as
# oso, the two helpers and the session host do from no window, compiled here in variants.
smoke=$tmp/smoke
mkdir -p "$smoke/src" "$smoke/bin" "$smoke/tmp"
cat > "$smoke/src/stand-in.c" <<'C'
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#ifndef HELP_STATUS
#define HELP_STATUS 0
#endif
#ifndef VIEW_STATUS
#define VIEW_STATUS 2
#endif
#ifndef HOST_STATUS
#define HOST_STATUS 2
#endif
#ifndef DEVICE_STATUS
#define DEVICE_STATUS 2
#endif
#ifdef NEEDS_GONE
void gone(void);
#endif
int main(int argc, char **argv) {
    const char *name = strrchr(argv[0], '/');
    name = name ? name + 1 : argv[0];
#ifdef NEEDS_GONE
    gone();
#endif
    /* Set by the test around every smoke run: a run must not see the caller's environment. */
    if (getenv("OSO_SMOKE_TEST_LEAK")) return 3;
    if (strcmp(name, "oso-view-helper") == 0) return fcntl(3, F_GETFD) == -1 ? VIEW_STATUS : 0;
    if (strcmp(name, "oso-session-host") == 0) return fcntl(3, F_GETFD) == -1 ? HOST_STATUS : 0;
    if (strcmp(name, "oso-device-helper") == 0) return fcntl(3, F_GETFD) == -1 ? DEVICE_STATUS : 0;
    if (strcmp(name, "oso") != 0) return 0;
#ifdef HANG
    for (;;) pause();
#endif
#ifdef CRASH
    fputs("stand-in: crashing\n", stderr);
    abort();
#endif
#ifdef WRITES_HOME
    {
        char path[1024];
        snprintf(path, sizeof path, "%s/.left", getenv("HOME"));
        FILE *f = fopen(path, "w");
        if (f) fclose(f);
    }
#endif
    if (argc == 2 && strcmp(argv[1], "--help") == 0) {
        puts("usage: oso [--no-config] [FILE]");
        return HELP_STATUS;
    }
    if (argc == 3 && strcmp(argv[1], "shell-integration") == 0) {
        puts("# the zsh script");
        return 0;
    }
    return 1;
}
C
printf 'void gone(void) {}\n' > "$smoke/src/gone.c"
cc -dynamiclib -install_name @rpath/libgone.dylib -o "$smoke/bin/libgone.dylib" "$smoke/src/gone.c"
cc -dynamiclib -install_name '@rpath/Chromium Embedded Framework' -o "$smoke/bin/framework" \
    "$smoke/src/gone.c"
for variant in plain HELP_STATUS=1 VIEW_STATUS=0 HOST_STATUS=0 DEVICE_STATUS=0 CRASH HANG WRITES_HOME; do
    cc -D"$variant" -o "$smoke/bin/$variant" "$smoke/src/stand-in.c"
done
cc -DNEEDS_GONE -o "$smoke/bin/NEEDS_GONE" "$smoke/src/stand-in.c" -L"$smoke/bin" -lgone \
    -Wl,-rpath,@executable_path/../Frameworks

# A dist's oso.app at $smoke/$1, with `oso` the stand-in variant $2, the view helper $3, the
# session host $4 and the device helper $5 (plain by default); prints the app's path.
smoke_app() {
    local dir=$smoke/$1 app framework
    mkdir -p "$dir/work"
    app=$dir/oso.app
    "$kit/app-bundle.sh" assemble "$app" "$smoke/bin/$2" 1.2.3 "$dir/work" \
        "$smoke/bin/${3:-plain}" "$smoke/bin/${4:-plain}" "$smoke/bin/${5:-plain}"
    "$kit/browser-bundle.sh" assemble "$app" "$smoke/bin/plain" 1.2.3
    framework="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
    mkdir -p "$framework/Libraries" "$framework/Resources"
    cp "$smoke/bin/framework" "$framework/Chromium Embedded Framework"
    cp "$smoke/bin/framework" "$framework/Libraries/libcef_sandbox.dylib"
    printf '1.2.3+gabcdef0+chromium-1.2.3.4\n' > "$app/Contents/Resources/cef-version"
    printf 'cdn\n' > "$app/Contents/Resources/cef-source"
    printf '1\n' > "$app/Contents/Resources/distribution"
    echo "$app"
}

# Zips the app made by smoke_app for $1, as `just dist` does, and prints the zip's path.
smoke_zip() {
    "$kit/app-bundle.sh" zip "$smoke/$1/oso.app" "$smoke/$1/oso.zip"
    echo "$smoke/$1/oso.zip"
}

# How long a run that should end may take. Each case starts programs just unpacked, and macOS checks a
# new one at its first start, which takes many seconds on a busy machine: the limit is there only
# for one that hangs, whose own case has 1.
patience=60
smoke_run() {
    OSO_SMOKE_TEST_LEAK=1 TMPDIR=$smoke/tmp "$kit/app-bundle.sh" smoke-with "$@"
}

smoke_app whole plain >/dev/null
zip=$(smoke_zip whole)
pass "smoke: a whole app starts, with descriptor 3 open in the caller" smoke_run "$zip" "$patience" 3</dev/null
pass "smoke: the scratch directory is gone after a pass" \
    bash -c "[ -z \"\$(ls -A '$smoke/tmp')\" ]"
pass "smoke: a whole app passes under the system's bash" \
    env OSO_SMOKE_TEST_LEAK=1 TMPDIR="$smoke/tmp" /bin/bash "$kit/app-bundle.sh" smoke-with "$zip" "$patience"
refuse "smoke: the limit is a number" "the limit is a number" smoke_run "$zip" 0

for need in Contents/Resources/cef-version \
    "Contents/Frameworks/Chromium Embedded Framework.framework/Libraries/libcef_sandbox.dylib" \
    "Contents/Frameworks/oso Helper (Renderer).app/Contents/MacOS/oso Helper (Renderer)" \
    Contents/MacOS/oso-view-helper Contents/MacOS/oso-session-host \
    Contents/MacOS/oso-device-helper; do
    app=$(smoke_app "missing-${need//[^A-Za-z]/}" plain)
    rm "$app/$need"
    refuse "smoke: an app with no $need" "oso.app has no $need" \
        smoke_run "$(smoke_zip "missing-${need//[^A-Za-z]/}")" "$patience"
done

app=$(smoke_app gone-missing NEEDS_GONE)
refuse "smoke: a library named by @rpath and not shipped" \
    "Contents/MacOS/oso needs @rpath/libgone.dylib, which is not in the app" \
    smoke_run "$(smoke_zip gone-missing)" "$patience"
app=$(smoke_app gone-shipped NEEDS_GONE)
cp "$smoke/bin/libgone.dylib" "$app/Contents/Frameworks/libgone.dylib"
pass "smoke: a library named by @rpath and shipped" smoke_run "$(smoke_zip gone-shipped)" "$patience"
app=$(smoke_app gone-absolute NEEDS_GONE)
cp "$smoke/bin/libgone.dylib" "$app/Contents/Frameworks/libgone.dylib"
install_name_tool -change @rpath/libgone.dylib /opt/homebrew/lib/libgone.dylib \
    "$app/Contents/MacOS/oso" 2>/dev/null
codesign --force --sign - "$app/Contents/MacOS/oso" 2>/dev/null
refuse "smoke: a library by an absolute path outside the system" \
    "needs /opt/homebrew/lib/libgone.dylib, which is neither the system's nor in the app" \
    smoke_run "$(smoke_zip gone-absolute)" "$patience"

# A helper app's executable, whose name ends in `)`, which otool alone would read as an
# archive's member: its libraries are checked too.
app=$(smoke_app gone-renderer plain)
renderer="$app/Contents/Frameworks/oso Helper (Renderer).app/Contents/MacOS/oso Helper (Renderer)"
cp "$smoke/bin/NEEDS_GONE" "$renderer"
refuse "smoke: a helper app's library not shipped" \
    "oso Helper (Renderer) needs @rpath/libgone.dylib, which is not in the app" \
    smoke_run "$(smoke_zip gone-renderer)" "$patience"

smoke_app help-fails HELP_STATUS=1 >/dev/null
refuse "smoke: oso --help that fails" "oso --help ended with status 1" \
    smoke_run "$(smoke_zip help-fails)" "$patience"
smoke_app crash CRASH >/dev/null
refuse "smoke: oso that crashes, with what it said" "was ended by signal 6; its error output began:
stand-in: crashing" smoke_run "$(smoke_zip crash)" "$patience"
smoke_app hang HANG >/dev/null
refuse "smoke: oso that hangs" "oso --help ran past the limit and was stopped" \
    smoke_run "$(smoke_zip hang)" 1
smoke_app view plain VIEW_STATUS=0 >/dev/null
refuse "smoke: a view helper that does not stop for want of its channel" \
    "oso-view-helper with no channel ended with status 0" smoke_run "$(smoke_zip view)" "$patience"
smoke_app host plain plain HOST_STATUS=0 >/dev/null
refuse "smoke: a session host that does not stop for want of its channel" \
    "oso-session-host with no channel ended with status 0" smoke_run "$(smoke_zip host)" "$patience"
smoke_app device plain plain plain DEVICE_STATUS=0 >/dev/null
refuse "smoke: a device helper that does not stop for want of its channel" \
    "oso-device-helper with no channel ended with status 0" smoke_run "$(smoke_zip device)" "$patience"
smoke_app writes WRITES_HOME >/dev/null
refuse "smoke: oso that writes into its home" "the runs wrote into the scratch home folder" \
    smoke_run "$(smoke_zip writes)" "$patience"
pass "smoke: the scratch directory is gone after a failure" \
    bash -c "[ -z \"\$(ls -A '$smoke/tmp')\" ]"

mkdir -p "$smoke/two/in"
ditto "$smoke/whole/oso.app" "$smoke/two/in/oso.app"
printf 'x\n' > "$smoke/two/in/extra"
ditto -c -k --norsrc --noextattr --noqtn --noacl "$smoke/two/in" "$smoke/two/two.zip"
refuse "smoke: a zip with more than oso.app" "holds more than oso.app" \
    smoke_run "$smoke/two/two.zip" "$patience"

# The same while a dist holds no device helper: whole without it, refused with it.
smoke_app bridge plain >/dev/null
rm "$smoke/bridge/oso.app/Contents/MacOS/oso-device-helper"
zip=$(smoke_zip bridge)
refuse "smoke: a dist that must hold the device helper and has none" \
    "oso.app has no Contents/MacOS/oso-device-helper" smoke_run "$zip" "$patience"
kit=$tmp/kit-no
pass "smoke: a dist that must hold no device helper" smoke_run "$zip" "$patience"
refuse "smoke: a dist that must hold no device helper and has one" "must not hold yet" \
    smoke_run "$smoke/whole/oso.zip" "$patience"

exit "$failed"
