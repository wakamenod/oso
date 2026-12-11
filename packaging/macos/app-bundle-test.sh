#!/usr/bin/env bash
# Tests app-bundle.sh's and browser-bundle.sh's signing and checks on bundles of stand-in
# programs (copies of /usr/bin/true) in a temporary directory, signed ad hoc: no keychain is
# read. Every oso.app holds the view helper beside oso, signed on its own with the hardened
# runtime and no entitlements (ADR 0231). `just script-tests` runs it, and so `just ci`.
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

# A new bundle at `$tmp/$1/oso.app`; with `no-helper`, its view helper taken out again.
bundle() {
    local dir=$tmp/$1
    mkdir -p "$dir/work"
    "$here/app-bundle.sh" assemble "$dir/oso.app" "$stand_in" 1.2.3 "$dir/work" "$stand_in"
    [ "${2:-}" != no-helper ] || rm "$dir/oso.app/Contents/MacOS/oso-view-helper"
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
pass "a signed bundle with its view helper passes" "$here/app-bundle.sh" check "$app"
details=$(codesign --display --verbose=1 "$app/Contents/MacOS/oso-view-helper" 2>&1)
if grep -q '^Identifier=io.github.wakamenod.oso.view-helper$' <<< "$details"; then
    echo "ok: the view helper has an identifier of its own"
else
    echo "FAILED: the view helper's identifier: $details"
    failed=1
fi

refuse "assembling needs the view helper" "no view helper executable" \
    "$here/app-bundle.sh" assemble "$tmp/none.app" "$stand_in" 1.2.3 "$tmp" "$tmp/missing"

app=$(bundle no-helper no-helper)
refuse "signing needs the view helper" "has no view helper" \
    "$here/app-bundle.sh" sign "$app" - none
codesign --force --sign - --options runtime "$app" 2>/dev/null
refuse "a bundle without its view helper fails" "has no view helper" \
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

# With the browser's helper apps and no framework, as a dev bundle before `just cef-unpack`.
app=$(bundle browser)
"$here/browser-bundle.sh" assemble "$app" "$stand_in" 1.2.3
pass "a browser bundle is signed ad hoc" "$here/browser-bundle.sh" sign "$app" - none
pass "a signed browser bundle with its view helper passes" "$here/browser-bundle.sh" check "$app"
app=$(bundle browser-no-helper no-helper)
"$here/browser-bundle.sh" assemble "$app" "$stand_in" 1.2.3
refuse "a browser bundle is not signed without its view helper" "has no view helper" \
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

exit "$failed"
