#!/usr/bin/env bash
# Runs a shell command in a sandbox started with serve.sh and prints what it says. `xi` stands for
# xinput.py and `shot NAME` saves a picture of the hidden screen as WORK_FOLDER/shots/NAME.png.
#
#   drive.sh WORK_FOLDER 'xi key Return; sleep 2; shot menu'
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
name="$1/cmd/$(date +%s%N)"
{
  echo "xi() { python3 '$here/xinput.py' \"\$@\"; }"
  echo 'shot() { import -silent -window root "$WORK/shots/$1.png"; }'
  echo "$2"
} >"$name.new"
mv "$name.new" "$name.sh"
for _ in $(seq 500); do
  [ -e "$name.sh.done" ] && { cat "$name.sh.out"; exit 0; }
  sleep 0.1
done
echo "no answer from the sandbox" >&2
exit 1
