#!/bin/bash
# Builds the program that runs 32 bit plugins on Windows, and with `test` the plugins for the tests of rustcut: one in Rust, and one
# in C for 32 and 64 bit. Runs on the build machine: tools/remote.sh tools/plugin32.sh
set -eo pipefail
cd "$(dirname "$0")/../plugin32"
# old plugins that were made smaller unpack themselves into data and run that, which Windows only allows in a program without this
export RUSTFLAGS="--remap-path-prefix=$HOME= -C link-arg=-Wl,--disable-nxcompat"
out=../target/win32
what=(--bins); [ "$1" != test ] || what+=(--examples)
cargo build --locked --release "${what[@]}" --target i686-pc-windows-gnullvm --target-dir $out 2>&1 | grep -E '^(warning|error)|Finished' -A9
[ "$1" = test ] || exit 0
i686-w64-mingw32-clang -O2 -s -shared -Wall -Wno-multichar '-DSMALL_NAME="Small x86"' -o $out/small32.dll examples/small.c
x86_64-w64-mingw32-clang -O2 -s -shared -Wall -Wno-multichar '-DSMALL_NAME="Small x64"' -o $out/small64.dll examples/small.c
