#!/usr/bin/env bash
# Runs a command on a hidden screen with silent sound, its own home folder and its own temporary
# files. Only the work folder can be written, so neither the user's settings and Wine prefixes nor
# the original rips can change. Everything started inside ends with the command.
#
# Of the sound hardware only the MIDI sequencer is there, which makes no sound of its own: LEGO
# Island 2 crashes without a MIDI device.
#
#   sandbox.sh WORK_FOLDER COMMAND...
#
# SCREEN=2560x1440 sets the size of the hidden screen and SESSION=58 its number, which must differ
# between sandboxes that run at the same time. SHARE=PATH mounts PATH read-only as WORK_FOLDER/share.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(realpath "$1")"
shift
mkdir -p "$work/home" "$work/shots"
share=()
[ -z "${SHARE:-}" ] || share=(--ro-bind "$SHARE" "$work/share")
[ -z "${SHARE:-}" ] || mkdir -p "$work/share"
exec bwrap --ro-bind / / --dev-bind /dev /dev --tmpfs /dev/snd --dev-bind-try /dev/snd/seq /dev/snd/seq --proc /proc --tmpfs /tmp --tmpfs /run/user --tmpfs /run/dbus \
  --bind "$work" "$work" "${share[@]}" --unshare-pid --unshare-ipc --die-with-parent --new-session \
  --unsetenv WAYLAND_DISPLAY --setenv DBUS_SYSTEM_BUS_ADDRESS unix:path=/nonexistent --unsetenv DBUS_SESSION_BUS_ADDRESS --unsetenv XAUTHORITY --unsetenv LD_PRELOAD \
  --setenv HOME "$work/home" --setenv XDG_CONFIG_HOME "$work/home/.config" --setenv XDG_DATA_HOME "$work/home/.local/share" \
  --setenv XDG_CACHE_HOME "$work/home/.cache" --setenv XDG_RUNTIME_DIR /run/user/check \
  --setenv SESSION "${SESSION:-57}" --setenv SCREEN "${SCREEN:-1920x1080}" --setenv WORK "$work" \
  "$here/inside.sh" "$@"
