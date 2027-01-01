#!/bin/bash
# tools/deb.sh FOLDER VERSION OUT.deb: a package for Ubuntu, Debian and Mint out of the folder that goes into the tar.gz.
# It lies where only the system may write, so rustcut does not update itself there: src/update.rs, `packaged`.
set -e
from=$(realpath "$1") version=$2 out=$(realpath -m "$3")
cd "$(dirname "$0")/.."
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
mkdir -p "$d"/DEBIAN "$d"/usr/{bin,lib/udev/rules.d,share/applications,share/mime/packages,share/icons/hicolor/256x256/apps,share/doc/rustcut}
cp -r "$from" "$d/usr/lib/rustcut"
ln -s ../lib/rustcut/rustcut "$d/usr/bin/rustcut"
sed 's,EXE,/usr/bin/rustcut,' assets/linux/rustcut.desktop > "$d/usr/share/applications/rustcut.desktop"
cp assets/linux/rustcut.xml "$d/usr/share/mime/packages/"
# after 69 and before 73, where systemd gives the devices with this mark to whoever sits at the computer
cp assets/linux/70-rustcut-wheels.rules "$d/usr/lib/udev/rules.d/"
cp assets/icon/rustcut.png "$d/usr/share/icons/hicolor/256x256/apps/"
echo "rustcut is under the GPL version 3, the licences of what it brings along are in /usr/lib/rustcut" > "$d/usr/share/doc/rustcut/copyright"
# ~ sorts before the finished version: 0.5.0~beta.1 is older than 0.5.0
cat > "$d/DEBIAN/control" <<C
Package: rustcut
Version: ${version/-/\~}
Architecture: amd64
Maintainer: rustcut <https://github.com/rustcut/rustcut/issues>
Installed-Size: $(du -sk "$d/usr" | cut -f1)
Depends: libc6 (>= 2.28), libasound2t64 | libasound2, curl, libx11-6, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: libvulkan1, mesa-vulkan-drivers, libegl1, libwayland-client0, xdg-utils, xdg-desktop-portal, libpipewire-0.3-0
Section: video
Priority: optional
Homepage: https://rustcut.github.io
Description: video editor that keeps everything on your computer
 Cutting, text, captions from speech, effects, sound and export without a
 subscription, a watermark or an account.
C
chmod -R u=rwX,go=rX "$d"
dpkg-deb --root-owner-group -Zxz -b "$d" "$out" > /dev/null
ls -la "$out"
