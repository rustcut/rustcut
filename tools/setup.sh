#!/bin/bash
# tools/setup.sh FOLDER VERSION OUT.exe: the installer for Windows out of the folder that goes into the zip. Needs NSIS, which is
# fetched from Ubuntu into a folder of ours when it is not there. Runs on the build machine.
set -e
from=$(realpath "$1") version=$2 out=$(realpath -m "$3")
cd "$(dirname "$0")/.."
make=$(command -v makensis || true)
if [ -z "$make" ]; then
    own=~/rustcut/tools/nsis
    [ -x "$own/usr/bin/makensis" ] || (mkdir -p "$own/debs" && cd "$own/debs" && apt-get download nsis nsis-common && for f in *.deb; do dpkg -x "$f" ..; done)
    make=$own/usr/bin/makensis
    export NSISDIR=$own/usr/share/nsis
fi
# What belongs to rustcut, for the uninstaller. In the folder and not in the program, so an update brings it along. It reads UTF-16
(cd "$from" && find . -type f ! -name 'files.txt*' -printf '%P\n' | sort | sed 's,/,\\,g; s/$/\r/'; printf 'files.txt\r\n') | iconv -f UTF-8 -t UTF-16LE > "$from/files.txt.new"
mv "$from/files.txt.new" "$from/files.txt"
# without a locale it crashes at a name with a sign beyond ASCII
LC_ALL=C.UTF-8 "$make" -V2 -WX -DVERSION="$version" -DFROM="$from" -DOUT="$out" -DICON="$PWD/assets/rustcut.ico" tools/setup.nsi
ls -la "$out"
