#!/usr/bin/env python3
"""Presses keys and mouse buttons on an X display through XTEST.

  xinput.py key Return | keydown Up | keyup Up | move X Y | click X Y [BUTTON] | press [BUTTON] | rel DX DY | type TEXT | sleep S |
            windows | raise NAME

Several commands can follow one another, separated by a comma argument.
"""
import ctypes
import sys
import time

X = ctypes.CDLL("libX11.so.6")
T = ctypes.CDLL("libXtst.so.6")
X.XOpenDisplay.restype = ctypes.c_void_p
X.XStringToKeysym.restype = ctypes.c_ulong
X.XDefaultRootWindow.restype = ctypes.c_ulong
X.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
X.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
X.XKeysymToKeycode.restype = ctypes.c_ubyte
X.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
X.XFree.argtypes = [ctypes.c_void_p]
T.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
T.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
T.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
display = X.XOpenDisplay(None)
if not display:
    sys.exit("no X display")


def flush(pause=0.05):
    X.XSync(display, 0)
    time.sleep(pause)


def code(name):
    found = X.XKeysymToKeycode(display, X.XStringToKeysym(name.encode()))
    if not found:
        sys.exit(f"unknown key {name}")
    return found


def key(name, hold=0.08):
    T.XTestFakeKeyEvent(display, code(name), 1, 0)
    flush(hold)
    T.XTestFakeKeyEvent(display, code(name), 0, 0)
    flush()


class Attributes(ctypes.Structure):
    _fields_ = [(n, ctypes.c_int) for n in ("x", "y", "width", "height", "border", "depth")] + [("rest", ctypes.c_ubyte * 256)]


def windows():
    """Visible top-level windows from the lowest to the highest."""
    root, parent, children, count = ctypes.c_ulong(), ctypes.c_ulong(), ctypes.POINTER(ctypes.c_ulong)(), ctypes.c_uint()
    X.XQueryTree(ctypes.c_void_p(display), ctypes.c_ulong(X.XDefaultRootWindow(display)), ctypes.byref(root),
                 ctypes.byref(parent), ctypes.byref(children), ctypes.byref(count))
    for window in children[: count.value]:
        a = Attributes()
        X.XGetWindowAttributes(ctypes.c_void_p(display), ctypes.c_ulong(window), ctypes.byref(a))
        shown = ctypes.c_int.from_buffer_copy(a.rest, MAP_STATE).value == 2
        name = ctypes.c_char_p()
        X.XFetchName(ctypes.c_void_p(display), ctypes.c_ulong(window), ctypes.byref(name))
        if shown and a.width > 1:
            yield window, a, (name.value or b"").decode(errors="replace")


# Where XWindowAttributes.map_state lies after the six fields above (64-bit).
MAP_STATE = 68
NAMES = {" ": "space", "-": "minus", ".": "period"}


def run(command, *args):
    if command == "key":
        key(args[0], float(args[1]) if len(args) > 1 else 0.08)
    elif command in ("keydown", "keyup"):
        T.XTestFakeKeyEvent(display, code(args[0]), command == "keydown", 0)
        flush()
    elif command in ("move", "click"):
        T.XTestFakeMotionEvent(display, -1, int(args[0]), int(args[1]), 0)
        flush(0.15)
        if command == "click":
            button = int(args[2]) if len(args) > 2 else 1
            T.XTestFakeButtonEvent(display, button, 1, 0)
            flush(0.1)
            T.XTestFakeButtonEvent(display, button, 0, 0)
            flush()
    elif command == "rel":
        # Small steps, the way a hand moves a mouse, for games that read relative motion.
        dx, dy = int(args[0]), int(args[1])
        steps = max(abs(dx), abs(dy)) // 8 + 1
        for i in range(steps):
            X.XSync(display, 0)
            T.XTestFakeRelativeMotionEvent(ctypes.c_void_p(display), dx * (i + 1) // steps - dx * i // steps,
                                           dy * (i + 1) // steps - dy * i // steps, 0)
            flush(0.01)
    elif command == "press":
        button = int(args[0]) if args else 1
        T.XTestFakeButtonEvent(display, button, 1, 0)
        flush(0.1)
        T.XTestFakeButtonEvent(display, button, 0, 0)
        flush()
    elif command == "type":
        for letter in args[0]:
            upper = letter.isupper()
            if upper:
                T.XTestFakeKeyEvent(display, code("Shift_L"), 1, 0)
            key(NAMES.get(letter, letter), 0.03)
            if upper:
                T.XTestFakeKeyEvent(display, code("Shift_L"), 0, 0)
    elif command == "windows":
        for window, a, name in windows():
            print(f"{window:#x} {a.width}x{a.height}+{a.x}+{a.y} {name}")
    elif command == "raise":
        # There is no window manager here, so a dialog can open behind its parent.
        for window, a, name in windows():
            if args[0] in name or args[0] == f"{window:#x}":
                X.XRaiseWindow(ctypes.c_void_p(display), ctypes.c_ulong(window))
                X.XSetInputFocus(ctypes.c_void_p(display), ctypes.c_ulong(window), 2, 0)
                flush()
    elif command == "sleep":
        time.sleep(float(args[0]))
    else:
        sys.exit(f"unknown command {command}")


step = []
for word in " , ".join(" ".join(sys.argv[1:]).split(",")).split() + [","]:
    if word == ",":
        if step:
            run(*step)
        step = []
    else:
        step.append(word)
