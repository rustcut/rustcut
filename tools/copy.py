#!/usr/bin/env python3
"""Copy something as another program would, for the scripts of tools/shot.sh. Runs until something else is copied:
  python3 tools/copy.py image/png=a.png UTF8_STRING="some text" &      # the kinds that are offered, a file or the text itself
  python3 tools/copy.py text/uri-list="file:///tmp/a.png" &
What is large goes in pieces, SLOW=0.1 waits that long before each. There is no xclip on the build machine."""
import ctypes as c, os, sys, time

X = c.CDLL("libX11.so.6")
L, P = c.c_ulong, c.c_void_p
PIECE = 200_000


class Request(c.Structure):
    _fields_ = [("type", c.c_int), ("serial", L), ("send", c.c_int), ("display", P), ("owner", L), ("requestor", L), ("selection", L), ("target", L), ("property", L), ("time", L)]


class Notify(c.Structure):
    _fields_ = [("type", c.c_int), ("serial", L), ("send", c.c_int), ("display", P), ("requestor", L), ("selection", L), ("target", L), ("property", L), ("time", L)]


class Property(c.Structure):
    _fields_ = [("type", c.c_int), ("serial", L), ("send", c.c_int), ("display", P), ("window", L), ("atom", L), ("time", L), ("state", c.c_int)]


class Event(c.Union):
    _fields_ = [("type", c.c_int), ("request", Request), ("notify", Notify), ("property", Property), ("pad", c.c_long * 24)]


X.XOpenDisplay.restype, X.XDefaultRootWindow.restype = P, L
X.XDefaultRootWindow.argtypes = X.XFlush.argtypes = [P]
X.XCreateSimpleWindow.restype, X.XInternAtom.restype = L, L
X.XCreateSimpleWindow.argtypes = [P, L] + [c.c_int] * 2 + [c.c_uint] * 3 + [L] * 2
X.XInternAtom.argtypes = [P, c.c_char_p, c.c_int]
X.XSetSelectionOwner.argtypes = [P, L, L, L]
X.XSelectInput.argtypes = [P, L, c.c_long]
X.XSendEvent.argtypes = [P, L, c.c_int, c.c_long, P]
X.XChangeProperty.argtypes = [P, L, L, L, c.c_int, c.c_int, P, c.c_int]
X.XNextEvent.argtypes = [P, P]
quiet = c.CFUNCTYPE(c.c_int, P, P)(lambda d, e: 0)  # a reader may be gone already
X.XSetErrorHandler(quiet)

d = X.XOpenDisplay(None)
me = X.XCreateSimpleWindow(d, X.XDefaultRootWindow(d), 0, 0, 1, 1, 0, 0, 0)
atom = lambda name: X.XInternAtom(d, name.encode(), 0)
offers = {}
for a in sys.argv[1:]:
    kind, what = a.split("=", 1)
    offers[atom(kind)] = open(what, "rb").read() if os.path.isfile(what) else what.encode()
X.XSetSelectionOwner(d, atom("CLIPBOARD"), me, 0)
going, e = {}, Event()


def put(window, name, kind, form, data, n):
    X.XChangeProperty(d, window, name, kind, form, 0, data, n)


while True:
    X.XFlush(d)
    X.XNextEvent(d, c.byref(e))
    if e.type == 29:  # somebody else copied something
        break
    if e.type == 30:
        r = e.request
        window, name, given = r.requestor, r.property, r.property
        data = offers.get(r.target)
        if r.target == atom("TARGETS"):
            kinds = (L * (len(offers) + 1))(r.target, *offers)
            put(window, name, atom("ATOM"), 32, kinds, len(kinds))
        elif data is None:
            given = 0
        elif len(data) > PIECE:
            X.XSelectInput(d, window, 1 << 22)
            put(window, name, atom("INCR"), 32, (L * 1)(len(data)), 1)
            going[window, name] = r.target, [data[i : i + PIECE] for i in range(0, len(data), PIECE)] + [b""]
        else:
            put(window, name, r.target, 8, data, len(data))
        n = Event()
        n.notify = Notify(31, 0, 1, d, window, r.selection, r.target, given, r.time)
        X.XSendEvent(d, window, 0, 0, c.byref(n))
    if e.type == 28 and e.property.state == 1 and (e.property.window, e.property.atom) in going:
        at = e.property.window, e.property.atom
        time.sleep(float(os.environ.get("SLOW", 0)))
        kind, pieces = going[at]
        piece = pieces.pop(0)
        put(*at, kind, 8, piece, len(piece))
        if not pieces:
            del going[at]
