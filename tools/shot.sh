#!/bin/bash
# Run the linux build in a virtual screen and take pictures of it. Runs on the build machine:
#   tools/remote.sh "tools/shot.sh name [project] <<'X'
#   press 'Add text'
#   shot after-click
#   xdotool mousemove 700 600 click 1
#   X"
# press NAME [WHICH] [BUTTON] clicks what is called so, also signs that say it to screen readers: the second of them with 2, and
# with the right button after that 3. point NAME [WHICH] only goes there, names says all there are. A name nobody has ends it.
# Commands on stdin run once the window is up. Pictures land in shots/.
# SIZE=1100x650 is the size of the window, SCALE=1.5 the size of the ui, SPEAK=ru its language, LOOK=Light and DENSITY=Compact how it looks, SNOW=true the snow.
# BUILT=1 skips the build, LONG=200 gives it more seconds than 90. FIRST=1 is the first start of all, without settings, in the language of the system.
set -e
name=$1 project=$2
[ -n "$BUILT" ] || { cargo build 2>&1 | grep -E '^error' -A9 && exit 1; }
# projects save themselves, so work on a copy
tmp=$(mktemp -d /tmp/rustcut-shot.XXXX); trap 'rm -rf "$tmp"' EXIT
if [ -n "$project" ]; then mkdir "$tmp/project"; cp "$project" "$tmp/project/"; project=$tmp/project/$(basename "$project"); fi
steps=$tmp/steps; : > "$steps"; [ -t 0 ] || cat > "$steps"
size=${SIZE:-1600x900}
[ -z "$FIRST" ] || export LANG=${SPEAK:-en}_XX.UTF-8
[ -n "$FIRST" ] || mkdir -p "$tmp/config/rustcut"; [ -n "$FIRST" ] || echo "{\"ui_scale\": ${SCALE:-1}, \"language\": \"${SPEAK:-en}\", \"look\": \"${LOOK:-Dark}\", \"density\": \"${DENSITY:-Usual}\", \"snow\": ${SNOW:-false}}" > "$tmp/config/rustcut/settings.json"
export RUSTCUT_NAMES=$tmp/names
export project name steps size XDG_CONFIG_HOME=$tmp/config ALSA_CONFIG_PATH=/dev/null
cat > "$steps.run" <<'R'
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
    shot "$name"; kill $pid; exit 1
}
press() { point "$1" "$2"; sleep 0.1; xdotool click "${3:-1}"; sleep 0.4; }
target/debug/rustcut $project 2> shots/log.txt &
pid=$!
for i in $(seq 100); do xdotool search --onlyvisible --name rustcut >/dev/null 2>&1 && break; sleep 0.1; done
win=$(xdotool search --onlyvisible --name rustcut | tail -1)
xdotool windowmove $win 0 0 windowsize $win ${size/x/ }
sleep 0.5; xdotool windowfocus $win
sleep 1.5
. "$steps"
shot "$name"
kill $pid 2>/dev/null || echo "the app is gone:"
grep -vE 'XIO|xkb|alsa|ALSA' shots/log.txt | head -20
R
timeout ${LONG:-90} xvfb-run -a -s "-screen 0 ${size}x24" bash "$steps.run" < /dev/null
