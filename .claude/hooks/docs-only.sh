#!/bin/sh
# Exits 0 only if the staged change is documentation alone, so that
# pre-commit.sh may run `just ci-docs` in place of `just ci` (ADR 0342). Any
# other answer, an error included, exits 1, which means the full `just ci`.
# Run from the root of the checkout.
#
# Documentation is a regular file under docs/ that ends in .md, added or
# modified, never deleted, renamed or given another mode. A name with a
# character outside [A-Za-z0-9._-], or a part that starts with a dot or a
# dash, does not count, nor do the files that steer agents, wherever they are.
set -u

# Against HEAD, from the index alone. Without -z, git quotes an odd name, which
# then does not match below; a rename shows as a deletion and an addition.
changes=$(git -c core.quotePath=true diff-index --cached --raw --no-renames \
    --ignore-submodules=none HEAD --) || exit 1
[ -n "$changes" ] || exit 1

printf '%s\n' "$changes" | LC_ALL=C awk '
    BEGIN { FS = "\t"; other = 0; seen = 0 }
    { seen++ }
    NF != 2 { other++ }
    $1 !~ /^:(000000 100644 [0-9a-f]+ [0-9a-f]+ A|100644 100644 [0-9a-f]+ [0-9a-f]+ M)$/ { other++ }
    $2 !~ /^docs\/([A-Za-z0-9_][A-Za-z0-9._-]*\/)*[A-Za-z0-9_][A-Za-z0-9._-]*\.md$/ { other++ }
    tolower($2) ~ /\/(agents|claude|skill)[^\/]*\.md$/ { other++ }
    END { if (seen == 0 || other > 0) exit 1 }
' || exit 1
