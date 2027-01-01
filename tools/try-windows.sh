#!/bin/bash
# All tests of this commit on Windows: built on the build machine, run by twelve machines at GitHub. Says where to look.
set -eo pipefail
cd "$(dirname "$0")/.."
repo=${RUSTCUT_RELEASE_REPO:-rustcut/rustcut} name=$(basename "$PWD")
export GH_TOKEN=$(gh auth token -u mehhovcki-ai)
[ -z "$(git status --porcelain)" ] || { echo "commit your changes first"; exit 1; }
commit=$(git rev-parse HEAD) file=tests-${commit:0:12}.zip
tools/remote.sh 'set -eo pipefail; export RUSTFLAGS="--remap-path-prefix=$HOME="
    export CARGO_PROFILE_DEV_OPT_LEVEL=1 # as in pull.yml
    exes=$(cargo test --locked --no-run --target x86_64-pc-windows-gnullvm --target-dir target/wintest 2>&1 | tee /dev/stderr | sed -n "s/.*Executable.*(\(.*\))/\1/p")
    rm -f target/win32/*.dll target/win32/*/release/*.exe; tools/plugin32.sh test
    d=target/wintest/tests small=target/win32/i686-pc-windows-gnullvm/release; rm -rf $d && mkdir $d
    for e in $exes; do case $e in *rustcut_engine-*) n=engine ;; *) n=window ;; esac; llvm-strip -o $d/tests_$n.exe "$e"; done
    ls $d/tests_engine.exe $d/tests_window.exe
    p=target/wintest/setup; rm -rf $p && mkdir -p $p/speech && cp $small/rustcut-plugin32.exe $p/rustcut.exe && cp LICENSE $p/speech/ä.txt && tools/setup.sh $p 9.9.9-beta.1 $d/rustcut-windows-setup.exe
    cp $small/rustcut-plugin32.exe $small/examples/test32.dll target/win32/small*.dll $d/ && cd $d && python3 -I -m zipfile -c tests.zip *.exe *.dll
    ! strings -n 8 tests_*.exe | grep -m 3 "$HOME" && ls -la' 2>&1 | grep -vE '^ +(Compiling|Fresh)'
dir=$(mktemp -d); trap 'rm -rf "$dir"' EXIT
timeout 180 scp -q "${RUSTCUT_HOST:-vpnbox}:rustcut/trees/$name/target/wintest/tests/tests.zip" "$dir/$file"
gh release view tests -R "$repo" > /dev/null 2>&1 || gh release create tests -R "$repo" --prerelease --title "Files for the checks" \
    --notes "Test programs for the checks at GitHub, not for people. The editor is in the other releases."
for old in $(gh release view tests -R "$repo" --json assets -q '.assets[].name' | head -n -3); do gh release delete-asset tests "$old" -R "$repo" -y; done
gh release upload tests "$dir/$file" -R "$repo" --clobber
git push -q -f origin "$commit:refs/heads/ci"
gh workflow run tests.yml -R "$repo" --ref ci -f program="$file"
echo "started for ${commit:0:7}: https://github.com/$repo/actions/workflows/tests.yml"
