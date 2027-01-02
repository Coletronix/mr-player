#!/usr/bin/env bash
# The part of sandbox.sh that runs inside the sandbox.
ulimit -c 0
mkdir -p -m 700 "$XDG_RUNTIME_DIR" /tmp/.X11-unix
export DISPLAY=":${SESSION:-57}"
Xvfb "$DISPLAY" -screen 0 "${SCREEN}x24" -crtcs "1@$SCREEN" -nolisten tcp >/tmp/xvfb.log 2>&1 &
# A sound server whose only output leads nowhere. Without a session manager (wireplumber) nothing
# connects to it and games wait for ever to play their first sound.
pipewire >/tmp/pipewire.log 2>&1 &
wireplumber -p policy >/tmp/wireplumber.log 2>&1 &
pipewire-pulse >/tmp/pulse.log 2>&1 &
for _ in $(seq 50); do [ -S "/tmp/.X11-unix/X${DISPLAY#:}" ] && [ -S "$XDG_RUNTIME_DIR/pulse/native" ] && break; sleep 0.1; done
pactl load-module module-null-sink sink_name=silent rate=48000 >/dev/null 2>&1
pactl set-default-sink silent
"$@"
