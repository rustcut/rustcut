#!/bin/bash
# Builds the program that runs 32 bit plugins on Windows, and with `test` a plugin for the tests of rustcut. Runs on the build
# machine: tools/remote.sh tools/plugin32.sh
set -eo pipefail
cd "$(dirname "$0")/../plugin32"
export RUSTFLAGS="--remap-path-prefix=$HOME="
what=(--bins); [ "$1" != test ] || what+=(--examples)
cargo build --locked --release "${what[@]}" --target i686-pc-windows-gnullvm --target-dir ../target/win32 2>&1 | grep -E '^(warning|error)|Finished' -A9
