#!/usr/bin/env python3
"""What a screen reader gets to hear of a running rustcut, through the interface of Linux for them (AT-SPI). On the build machine:
tools/remote.sh "xvfb-run -a dbus-run-session -- tools/reader.py [--press 'Name'] target/debug/rustcut [PROJECT]"
Prints every thing with its role, name and value, and what has the focus. --press does the first action of the thing with that name."""
import os, shutil, subprocess, sys, tempfile, time
import dbus

args = sys.argv[1:]
press = []
while args and args[0] == "--press":
    press.append(args[1])
    args = args[2:]
# projects save themselves, so work on a copy, and with settings of its own
own = tempfile.mkdtemp(prefix="rustcut-reader-")
os.environ["XDG_CONFIG_HOME"] = os.path.join(own, "config")
if len(args) > 1:
    args[1] = shutil.copy(args[1], own)
session = dbus.SessionBus()
launcher = subprocess.Popen(["/usr/libexec/at-spi-bus-launcher", "--launch-immediately", "--a11y=1", "--screen-reader=1"])
time.sleep(1)
status = dbus.Interface(session.get_object("org.a11y.Bus", "/org/a11y/bus"), "org.freedesktop.DBus.Properties")
status.Set("org.a11y.Status", "IsEnabled", True)
status.Set("org.a11y.Status", "ScreenReaderEnabled", True)
bus = dbus.bus.BusConnection(dbus.Interface(session.get_object("org.a11y.Bus", "/org/a11y/bus"), "org.a11y.Bus").GetAddress())
program = subprocess.Popen(args, stderr=subprocess.DEVNULL)
ACC = "org.a11y.atspi.Accessible"
# the numbers of atspi-constants.h that come up here
ROLES = {7: "checkbox", 8: "choice from a list", 11: "combo box", 14: "desktop", 16: "dialog", 23: "window", 27: "picture", 29: "text", 31: "list", 32: "line of a list", 33: "menu", 35: "line of a menu", 37: "tab", 39: "part", 42: "progress", 43: "button", 44: "radio button", 48: "scroll bar", 51: "slider", 52: "number field", 62: "switch", 75: "program", 79: "text field", 88: "link", 98: "list", 116: "text"}


def things(ref, deep=0):
    thing = bus.get_object(ref[0], ref[1])
    acc, props = dbus.Interface(thing, ACC), dbus.Interface(thing, "org.freedesktop.DBus.Properties")
    try:
        name, role, state = str(props.Get(ACC, "Name")), int(acc.GetRole()), acc.GetState()
        children = acc.GetChildren()
    except dbus.DBusException:
        return
    value = ""
    if "org.a11y.atspi.Value" in acc.GetInterfaces():
        value = f' = {float(props.Get("org.a11y.atspi.Value", "CurrentValue")):g}'
    yield deep, ROLES.get(role, f"role {role}"), name, value, bool(int(state[0]) >> 12 & 1), thing
    for c in children:
        yield from things(c, deep + 1)


def all_of_it():
    return list(things(("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root")))


try:
    for _ in range(40):
        time.sleep(0.5)
        if len(all_of_it()) > 20:
            break
    time.sleep(1)
    for name in press:
        found = [t for t in all_of_it() if t[2] == name]
        if not found:
            sys.exit(f"nothing is called {name}")
        dbus.Interface(found[0][5], "org.a11y.atspi.Action").DoAction(0)
        time.sleep(1)
    for deep, role, name, value, focused, _ in all_of_it():
        print("  " * deep + role + (f' "{name}"' if name else "") + value + ("   <- focus" if focused else ""))
finally:
    program.kill()
    program.wait()
    launcher.kill()
    shutil.rmtree(own, ignore_errors=True)
