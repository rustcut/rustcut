#!/bin/bash
# Use rustcut on Wayland on the build machine, which has no screen: in a GNOME of its own with the desktop portal and PipeWire.
#   tools/remote.sh "tools/wayland.sh name <<'X'
#   press 'Record the screen'
#   X"
# Steps and sizes are those of tools/shot.sh, and there are more: ask waits for the question of the desktop, share answers it with the
# whole screen, desk NAME takes a picture of all of the desktop, point_at X Y and click_at X Y are the mouse of the desktop,
# js CODE runs inside of GNOME, again starts rustcut anew. MON=1920x1080 is the size of the screen.
# The packages are unpacked into ~/rustcut/wayland once (Ubuntu 24.04) and lie over /usr only for what runs in here.
set -e
name=$1 root=~/rustcut/wayland
[ -n "$BUILT" ] || { cargo build 2>&1 | grep -E '^error' -A9 && exit 1; }
if [ ! -e "$root/done" ]; then
    mkdir -p "$root/debs" "$root/files"
    apt-get install --print-uris -y --no-install-recommends gnome-shell xdg-desktop-portal xdg-desktop-portal-gnome pipewire wireplumber \
        xwayland dbus-x11 2> /dev/null | sed -n "s/^'\(http[^']*\)'.*/\1/p" | (cd "$root/debs" && xargs -P 8 -n 8 curl -sSfL --remote-name-all)
    for d in "$root"/debs/*.deb; do dpkg-deb -x "$d" "$root/files"; done
    # started by the bus they come before the desktop does, and then they never see it
    (cd "$root/files/usr/share/dbus-1/services" && rm -f org.freedesktop.portal.Desktop.service org.freedesktop.impl.portal.desktop.g{nome,tk}.service)
    rm -f "$root/files/usr/share/xdg-desktop-portal/portals/gtk.portal"
    touch "$root/done"
fi
tmp=$(mktemp -d /tmp/rustcut-wayland.XXXX); trap 'rm -rf "$tmp"' EXIT
mkdir -p shots/wayland "$tmp"/{run,x,up,work,home/.config/rustcut,home/.config/xdg-desktop-portal}; chmod 700 "$tmp/run"; chmod 1777 "$tmp/x"
if [ -t 0 ]; then : > "$tmp/steps"; else cat > "$tmp/steps"; fi
printf '[preferred]\ndefault=gnome\n' > "$tmp/home/.config/xdg-desktop-portal/portals.conf"
echo "{\"language\": \"${SPEAK:-en}\", \"ui_scale\": ${SCALE:-1}}" > "$tmp/home/.config/rustcut/settings.json"
export name tmp root size=${SIZE:-1600x900} mon=${MON:-1920x1080}
cat > "$tmp/session" <<'R'
log=shots/wayland
export GDK_BACKEND=wayland XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY=wayland-0 NO_AT_BRIDGE=1 LIBGL_ALWAYS_SOFTWARE=1
glib-compile-schemas /usr/share/glib-2.0/schemas
/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders --update-cache 2> /dev/null || true
dbus-update-activation-environment WAYLAND_DISPLAY GDK_BACKEND XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
pipewire > $log/pipewire.txt 2>&1 & sleep 0.5; wireplumber > $log/wireplumber.txt 2>&1 &
# without X11 of its own: libpulse in the shell asks the Xwayland that waits for the shell, and both stand still
gnome-shell --headless --wayland --no-x11 --unsafe-mode --virtual-monitor $mon > $log/gnome.txt 2>&1 &
js() { gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval "$1"; }
for i in $(seq 100); do js 1 > /dev/null 2>&1 && break; sleep 0.1; done
sleep 1
/usr/libexec/xdg-desktop-portal-gnome -v > $log/portal-gnome.txt 2>&1 & sleep 1.2
/usr/libexec/xdg-desktop-portal -v > $log/portal.txt 2>&1 & sleep 1.5
js 'Main.overview.hide(); Main.messageTray.getSources().forEach(s => s.destroy())' > /dev/null
Xwayland -displayfd 3 -geometry $size > $log/xwayland.txt 2>&1 3> "$tmp/display" & x=$!
for i in $(seq 50); do [ -s "$tmp/display" ] && break; sleep 0.1; done
export DISPLAY=:$(cat "$tmp/display") RUSTCUT_NAMES=$tmp/names ALSA_CONFIG_PATH=/dev/null

V='const C = imports.gi.Clutter, S = C.get_default_backend().get_default_seat(), T = imports.gi.GLib.get_monotonic_time(); global.mouse ??= S.create_virtual_device(C.InputDeviceType.POINTER_DEVICE);'
point_at() { js "$V global.mouse.notify_absolute_motion(T, $1, $2)" > /dev/null; }
click_at() { point_at $1 $2; for s in PRESSED RELEASED; do sleep 0.1; js "$V global.mouse.notify_button(T, 1, C.ButtonState.$s)" > /dev/null; done; sleep 0.3; }
desk() { gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell/Screenshot -m org.gnome.Shell.Screenshot.Screenshot true false "$PWD/shots/$1.png" > /dev/null; echo "shots/$1.png"; }
place() { js "(r => r ? [r.x, r.y, r.width, r.height].join(' ') : '')(global.get_window_actors().map(a => a.meta_window).find(w => w.title == '$1')?.get_frame_rect())" | grep -oE '[0-9]+ [0-9]+ [1-9][0-9]* [1-9][0-9]*'; }
ask() { for i in $(seq 60); do place 'Share Screen' > /dev/null && break; sleep 0.2; done; sleep 0.8; }
# the first click only brings its window to the front
share() { ask; set -- $(place 'Share Screen'); [ "$1" ] || { echo "nobody has asked"; return; }; click_at $(($1 + 300)) $(($2 + 430)); click_at $(($1 + 600)) $(($2 + 22)); sleep 1.5; }

shot() { import -window root "shots/$1.png"; echo "shots/$1.png"; }
names() { cut -f2 "$RUSTCUT_NAMES" | sort -u; }
point() {
    local at
    for i in $(seq 30); do
        at=$(NAME=$1 awk -F'\t' -v n="${2:-1}" '$2 == ENVIRON["NAME"] && !been[$1]++ && ++i == n { print $1; exit }' "$RUSTCUT_NAMES")
        [ -z "$at" ] || { xdotool mousemove $at; return; }
        sleep 0.1
    done
    echo "nothing is called \"$1\" ${2:+($2) }here, there is:"; names | head -150 | paste -sd'|'
    shot "$name"; exit 1
}
press() { point "$1" "$2"; sleep 0.1; xdotool click "${3:-1}"; sleep 0.4; }
again() {
    [ -z "$pid" ] || { kill $pid; sleep 1; }
    target/debug/rustcut 2> shots/log.txt & pid=$!
    for i in $(seq 100); do xdotool search --onlyvisible --name rustcut > /dev/null 2>&1 && break; sleep 0.1; done
    win=$(xdotool search --onlyvisible --name rustcut | tail -1)
    xdotool windowmove $win 0 0 windowsize $win ${size/x/ }; sleep 0.5; xdotool windowfocus $win; sleep 1.5
}
again
. "$tmp/steps"
shot "$name"
kill $pid $x; sleep 0.3
grep -vE 'XIO|xkb|alsa|ALSA' shots/log.txt | head -20
R
timeout ${LONG:-90} unshare -Urmp --fork --mount-proc bash -ec '
mount -t overlay overlay -o lowerdir=$root/files/usr:/usr,upperdir=$tmp/up,workdir=$tmp/work /usr
mount --bind $tmp/x /tmp/.X11-unix
export LD_LIBRARY_PATH=/usr/lib/x86_64-linux-gnu:/usr/lib/x86_64-linux-gnu/mutter-14:/usr/lib/gnome-shell PATH=/usr/bin:$PATH
export XDG_RUNTIME_DIR=$tmp/run HOME=$tmp/home XDG_DATA_DIRS=/usr/share XDG_CONFIG_HOME=$tmp/home/.config GSETTINGS_BACKEND=memory
# one of its own for the system too, the real one belongs to others
export DBUS_SYSTEM_BUS_ADDRESS=unix:path=$tmp/run/system
dbus-daemon --session --address=$DBUS_SYSTEM_BUS_ADDRESS --fork
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
exec dbus-run-session -- bash $tmp/session' < /dev/null 2>&1 | grep -vE "ignoring unknown child|fuse|dbus-daemon|calendar-server|^$"
