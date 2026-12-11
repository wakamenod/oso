#!/usr/bin/env bash
# Tests the nightly CEF job's launcher and its launchd plist (ADR 0267): launch.sh against a
# temporary origin and a stand-in nightly.py, and install.sh's plist through plutil. Loads
# nothing into launchd and reaches no network. `just script-tests` runs it, and so `just ci`.
set -euo pipefail

[ "$(uname -s)" = Darwin ] || { echo "skip nightly-test.sh: the job runs on a Mac"; exit 0; }

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
failed=0
runs=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

check() {
    runs=$((runs + 1))
    if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; failed=1; fi
}

# --- The plist.

launcher="$tmp/Application Support/a & b/launch.sh"
bash "$here/install.sh" plist test.oso.cef-nightly "$launcher" "$tmp/root" > "$tmp/agent.plist"
check "the plist lints" "plutil -lint -s '$tmp/agent.plist'"
value() { plutil -extract "$1" raw -o - "$tmp/agent.plist"; }
check "its label" "[ \"\$(value Label)\" = test.oso.cef-nightly ]"
check "at 02:00" "[ \"\$(value StartCalendarInterval.Hour)\" = 2 ] && [ \"\$(value StartCalendarInterval.Minute)\" = 0 ]"
check "a standard process, not a background one" "[ \"\$(value ProcessType)\" = Standard ]"
check "the launcher, by bash with no profile" \
    "[ \"\$(value ProgramArguments.0)\" = /bin/bash ] && [ \"\$(value ProgramArguments.1)\" = --noprofile ] && [ \"\$(value ProgramArguments.3)\" = \"\$launcher\" ]"
check "its root" "[ \"\$(value ProgramArguments.4)\" = '$tmp/root' ]"
check "no run at load" "! plutil -extract RunAtLoad raw -o - '$tmp/agent.plist' >/dev/null 2>&1"

# --- The launcher.

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
git init -q --bare -b main "$tmp/origin.git"
git init -q -b main "$tmp/seed"
mkdir -p "$tmp/seed/packaging/cef/nightly"
cat > "$tmp/seed/packaging/cef/nightly/nightly.py" <<'EOF'
import os, sys
print("argv", " ".join(sys.argv[1:]))
print("isolated", sys.flags.isolated)
# The xcrun shim of /usr/bin/python3 adds its SDK's variables; nothing else may come in.
shim = {"CPATH", "LIBRARY_PATH", "MANPATH", "SDKROOT"}
print("env", " ".join(sorted(k for k in os.environ if not k.startswith("__CF") and k not in shim)))
print("version", open(os.path.join(os.path.dirname(__file__), "version")).read().strip())
EOF
echo one > "$tmp/seed/packaging/cef/nightly/version"
git -C "$tmp/seed" add -A
git -C "$tmp/seed" -c user.name=t -c user.email=t@example.com commit -q -m one
git -C "$tmp/seed" push -q "$tmp/origin.git" main
mkdir -p "$tmp/root"
git clone -q "$tmp/origin.git" "$tmp/root/oso"
# main moves after the clone, and the clone holds a stray file and a local edit.
echo two > "$tmp/seed/packaging/cef/nightly/version"
git -C "$tmp/seed" -c user.name=t -c user.email=t@example.com commit -q -am two
git -C "$tmp/seed" push -q "$tmp/origin.git" main
echo stray > "$tmp/root/oso/packaging/cef/nightly/json.py"
echo edited >> "$tmp/root/oso/packaging/cef/nightly/nightly.py"

out=$(HOME=$tmp FOO=leak GOROOT=/nowhere CLAUDECODE=1 bash --noprofile --norc "$here/launch.sh" "$tmp/root" --anytime 2>&1) \
    || { echo "FAIL the launcher ran: $out"; failed=1; }
check "it runs main's commit" "grep -qx 'version two' <<< \"\$out\""
check "it passes the root and --anytime" "grep -qx 'argv run --root $tmp/root --anytime' <<< \"\$out\""
check "with python3 -I" "grep -qx 'isolated 1' <<< \"\$out\""
check "in a clean environment" "grep -qx 'env HOME LANG LOGNAME PATH USER' <<< \"\$out\""
check "a stray file is removed" "[ ! -e '$tmp/root/oso/packaging/cef/nightly/json.py' ]"
check "a local edit is undone" "! grep -q edited '$tmp/root/oso/packaging/cef/nightly/nightly.py'"

refused() {
    runs=$((runs + 1))
    local name=$1 part=$2 got
    shift 2
    if got=$(bash --noprofile --norc "$here/launch.sh" "$@" 2>&1); then
        echo "FAIL $name: it ran"
        failed=1
    elif [[ "$got" != *"$part"* ]]; then
        echo "FAIL $name: [$got]"
        failed=1
    else
        echo "ok   $name"
    fi
}
refused "a relative root" "absolute path" root
refused "no clone" "no clone of oso" "$tmp"
refused "an unknown option" "the only option" "$tmp/root" --force
refused "no root" "usage"

echo "$runs checks"
exit "$failed"
