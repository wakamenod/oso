#!/bin/bash
# A script that shows what the rules do, indented by Emacs's sh-mode at two spaces.
set -euo pipefail

usage() {
  echo "usage: $0 [-v] file..." >&2
  exit 2
}

function log {
  if [ -n "${verbose:-}" ]; then
    printf '%s\n' "$*" >&2
  fi
}

count=0
for name in "$@"; do
  case "$name" in
    -v)
      verbose=1
      ;;
    -h|--help) usage ;;
    *.txt|*.md)
      count=$((count + 1))
      log "text: $name"
      ;;
    (*)
      if [[ -f "$name" ]] &&
           [[ -r "$name" ]]; then
        log "other: $name"
      elif [ -d "$name" ] ||
             [ -L "$name" ]; then
        log "skipped: $name"
      else
        echo "missing: $name" >&2
      fi
      ;;
  esac
done

while read -r line
do
  [ -z "$line" ] && continue
  echo "$line"
done < <(printf 'a\nb\n')

until [ "$count" -le 0 ]; do
  count=$((count - 1))
done

sizes=$(
  du -s "$@" |
    sort -n |
    tail -n 3)

names=(first
       second
       third)
declare -A seen=(
  [a]=1
  [b]=2
)

convert --resize 50% \
        --quality 90 \
        in.png out.png
env \
  LANG=C sort file

find . -name '*.sh' \
  | xargs grep -l bash \
  | wc -l

result=$(cd /tmp && {
           ls
           pwd
         })

if [ "$count" -gt 0 ]; then echo "some"
                            echo "more"
fi

cat <<EOF
  Body lines keep their indentation:
if this were code
EOF

cat <<-'END' | tr a-z A-Z
	tabs before the end
	END

message="a string
  over lines
keeps them"

( cd /
  ls )
{ echo grouped
  echo again
} > out.log
echo done # if a comment
