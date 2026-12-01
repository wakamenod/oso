#!/usr/bin/env bash
# Tests developer-id.sh's `pick` on sample `security find-identity -v -p codesigning` output.
# Reads no keychain; `just script-tests` runs it, and so `just ci`. The names are made up.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
failed=0

dev_a=0123456789ABCDEF0123456789ABCDEF01234567
dev_b=89ABCDEF0123456789ABCDEF0123456789ABCDEF
others='  1) 1111111111111111111111111111111111111111 "Apple Development: Sample Person (AAAAAAAAAA)"
  2) 2222222222222222222222222222222222222222 "oso local signing"
  3) 3333333333333333333333333333333333333333 "Developer ID Installer: Sample Person (BBBBBBBBBB)"
  4) 4444444444444444444444444444444444444444 "Apple Distribution: Sample Person (BBBBBBBBBB)"'

# expect NAME STATUS STDOUT STDERR-PART INPUT
expect() {
    local name=$1 status=$2 out=$3 err=$4 input=$5 got_out got_err got_status=0
    got_out=$(bash "$here/developer-id.sh" pick <<< "$input" 2>"$tmp") || got_status=$?
    got_err=$(cat "$tmp")
    if [ "$got_status" != "$status" ] || [ "$got_out" != "$out" ] \
        || [[ "$got_err" != *"$err"* ]]; then
        echo "FAIL $name: status $got_status, stdout [$got_out], stderr [$got_err]"
        failed=1
    else
        echo "ok   $name"
    fi
}

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT

expect "one among others" 0 "$dev_a" "" "$others
  5) $dev_a \"Developer ID Application: Sample Person (BBBBBBBBBB)\"
     5 valid identities found"

expect "one alone" 0 "$dev_a" "" "  1) $dev_a \"Developer ID Application: Sample Person (BBBBBBBBBB)\"
     1 valid identities found"

expect "lower-case SHA-1" 0 "$dev_a" "" \
    "  1) $(tr '[:upper:]' '[:lower:]' <<< "$dev_a") \"Developer ID Application: Sample Person (BBBBBBBBBB)\""

expect "listed twice" 0 "$dev_a" "" "  1) $dev_a \"Developer ID Application: Sample Person (BBBBBBBBBB)\"
  2) $dev_a \"Developer ID Application: Sample Person (BBBBBBBBBB)\""

expect "none among others" 1 "" "no valid \"Developer ID Application\" identity" "$others
     4 valid identities found"

expect "nothing" 1 "" "no valid \"Developer ID Application\" identity" \
    "     0 valid identities found"

expect "empty input" 1 "" "no valid \"Developer ID Application\" identity" ""

expect "two" 1 "" "2 valid \"Developer ID Application\" identities" "$others
  5) $dev_a \"Developer ID Application: Sample Person (BBBBBBBBBB)\"
  6) $dev_b \"Developer ID Application: Sample Person (BBBBBBBBBB)\"
     6 valid identities found"

expect "two, each SHA-1 listed" 1 "" "  $dev_b" "  1) $dev_a \"Developer ID Application: A (BBBBBBBBBB)\"
  2) $dev_b \"Developer ID Application: B (CCCCCCCCCC)\""

expect "two, names not printed" 1 "" "OSO_SIGN_IDENTITY" "  1) $dev_a \"Developer ID Application: A (BBBBBBBBBB)\"
  2) $dev_b \"Developer ID Application: B (CCCCCCCCCC)\""

# Not a listed identity: a quoted name elsewhere, a short hash, a name that only starts alike.
expect "look-alikes" 1 "" "no valid" "Developer ID Application: Sample Person (BBBBBBBBBB)
  1) 0123456789ABCDEF \"Developer ID Application: Sample Person (BBBBBBBBBB)\"
  2) $dev_b \"Developer ID Applications: Sample Person (BBBBBBBBBB)\"
  3) $dev_b \"Mac Developer ID Application: Sample Person (BBBBBBBBBB)\""

# The names never reach the output, whatever the case.
for input in "  1) $dev_a \"Developer ID Application: Sample Person (BBBBBBBBBB)\"" \
    "  1) $dev_a \"Developer ID Application: Sample Person (BBBBBBBBBB)\"
  2) $dev_b \"Developer ID Application: Sample Person (BBBBBBBBBB)\""; do
    said=$(bash "$here/developer-id.sh" pick <<< "$input" 2>&1 || true)
    if [[ "$said" == *"Sample Person"* || "$said" == *BBBBBBBBBB* ]]; then
        echo "FAIL a name or Team ID was printed: [$said]"
        failed=1
    fi
done

exit "$failed"
