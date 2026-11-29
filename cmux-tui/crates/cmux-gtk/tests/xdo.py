#!/usr/bin/env python3
"""Drive a GTK window on an X display with XTEST, for UI smoke tests.

Wayland lets no client inject input, so UI tests run Tallymux on Xvfb
(GDK_BACKEND=x11) and this script plays the keyboard and mouse.

Usage: xdo.py <step>...   with DISPLAY set. Steps:
  move:X,Y  click[:BUTTON]  down[:BUTTON]  up[:BUTTON]  key:CHORD  type:TEXT  sleep:SECONDS
  sh:COMMAND  runs a shell command; $CMUX is the engine CLI bound to the test session
A chord is keysym names joined with '+', e.g. ctrl+shift+d or Return.
"""
import ctypes, subprocess, sys, time

x11 = ctypes.CDLL("libX11.so.6")
xtst = ctypes.CDLL("libXtst.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XStringToKeysym.restype = ctypes.c_ulong
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XKeysymToKeycode.restype = ctypes.c_ubyte
for fn in (xtst.XTestFakeKeyEvent, xtst.XTestFakeButtonEvent):
    fn.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
xtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
x11.XFlush.argtypes = [ctypes.c_void_p]

ALIASES = {"ctrl": "Control_L", "shift": "Shift_L", "alt": "Alt_L", "enter": "Return",
           "esc": "Escape", "space": "space", "tab": "Tab", "backspace": "BackSpace"}
PUNCT = {" ": "space", "-": "minus", ".": "period", "/": "slash", "_": "underscore",
         ":": "colon", "=": "equal", "'": "apostrophe", ",": "comma", ";": "semicolon",
         "|": "bar", "$": "dollar", "!": "exclam", "\"": "quotedbl", "~": "asciitilde"}
SHIFTED = set('_:|$!"~ABCDEFGHIJKLMNOPQRSTUVWXYZ')

dpy = x11.XOpenDisplay(None)
if not dpy:
    sys.exit("xdo: cannot open display")

def code(name):
    sym = x11.XStringToKeysym(ALIASES.get(name, name).encode())
    kc = x11.XKeysymToKeycode(dpy, sym)
    if not sym or not kc:
        sys.exit(f"xdo: no keycode for {name!r}")
    return kc

def press(names):
    codes = [code(n) for n in names]
    for kc in codes:
        xtst.XTestFakeKeyEvent(dpy, kc, 1, 0)
    for kc in reversed(codes):
        xtst.XTestFakeKeyEvent(dpy, kc, 0, 0)
    x11.XFlush(dpy)
    time.sleep(0.03)

for step in sys.argv[1:]:
    op, _, arg = step.partition(":")
    if op == "move":
        x, y = (int(v) for v in arg.split(","))
        xtst.XTestFakeMotionEvent(dpy, -1, x, y, 0)
    elif op == "click":
        button = int(arg or 1)
        xtst.XTestFakeButtonEvent(dpy, button, 1, 0)
        xtst.XTestFakeButtonEvent(dpy, button, 0, 0)
    elif op in ("down", "up"):
        xtst.XTestFakeButtonEvent(dpy, int(arg or 1), 1 if op == "down" else 0, 0)
    elif op == "key":
        press(arg.split("+"))
    elif op == "type":
        for ch in arg:
            name = PUNCT.get(ch, ch)
            press((["shift"] if ch in SHIFTED else []) + [name.lower() if ch.isalpha() else name])
    elif op == "sh":
        subprocess.run(arg, shell=True, check=False)
    elif op == "sleep":
        time.sleep(float(arg))
    else:
        sys.exit(f"xdo: unknown step {step!r}")
    x11.XFlush(dpy)
    time.sleep(0.05)
