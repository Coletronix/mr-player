#!/usr/bin/env bash
# Runs inside the sandbox: starts Mr. Player with the given arguments, then runs each script that
# `drive.sh` drops into $WORK/cmd until $WORK/cmd/quit appears.
rm -rf "$WORK/cmd"
mkdir -p "$WORK/cmd"
RUST_LOG=info "$WORK/mr-player" "$@" >"$WORK/app.log" 2>&1 &
echo $! >"$WORK/app.pid"
while [ ! -e "$WORK/cmd/quit" ]; do
  for script in "$WORK"/cmd/*.sh; do
    [ -e "$script" ] || continue
    timeout -k 1 "${LIMIT:-45}" bash "$script" </dev/null >"$script.out" 2>&1
    mv "$script" "$script.done"
  done
  sleep 0.1
done
