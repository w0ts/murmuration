#!/bin/bash
# setup.sh TREE PATCH...: the working copy, made anew: what Home needs of a version, the patches in this order, and the demo's own changes.
# And Rust's library for emscripten, in this folder only: the computer's own Rust stays as it is. demo/build.sh calls it
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
from=$1 tree=$here/tree
shift
copy() { mkdir -p "$tree/$(dirname "$1")"; rsync -a --exclude target --exclude out --exclude .git "$from/$1" "$tree/$(dirname "$1")/"; }
rm -rf "$tree"
copy os/package/NOTICE   # the web page's About shows it
mkdir -p "$here/out"
for part in rust os/sys os/plugins mods/home forks/tinkerglass/device/lib/ui forks/tinkerglass/device/runtime/common forks/tinkerglass/device/sdk forks/tinkerglass/host/core/test/private-cases.txt; do copy "$part"; done
ln -s mods/home "$tree/home"

# one that is not there, or does not fit, is left out and named
is_in="" is_out=""
for file in "$@"; do
    name=$(basename "$file" .patch)
    if [ ! -f "$file" ]; then why="not there"
    elif ! (cd "$tree" && patch -p1 -f --dry-run) < "$file" > "$here/out/patch.log" 2>&1; then why="does not fit: $(grep -m1 -oE "failed while patching .*" "$here/out/patch.log" || true)"
    else (cd "$tree" && patch -p1 -f -V none) < "$file" > "$here/out/patch.log"; why=""
    fi
    if [ -z "$why" ]; then is_in="$is_in, $name"; echo "patch $name: in, cksum $(cksum < "$file" | cut -d' ' -f1)"
    else is_out="$is_out, $name"; echo "patch $name: LEFT OUT, $why"
    fi
done
number=$(cat "$from/os/package/VERSION")
echo "Version $number, $(LC_ALL=C date '+%-d %b %Y')${is_in:+. Patches: ${is_in#, }}" > "$here/out/version.txt"
# as the goggles say it in Status: the version in its package
echo "$number" > "$here/out/version"
[ -z "$is_out" ] || echo "left out: ${is_out#, }"
rm -f "$here/out/patch.log"
# some of them are also for parts that are not needed here
find "$tree/os/plugins" -mindepth 1 -maxdepth 1 ! -name airdrop ! -name panel -exec rm -rf {} +

# of its workspace, the two parts that are there
python3 - "$from/os/Cargo.toml" "$tree/os/Cargo.toml" <<'PY'
import pathlib, re, sys
text = pathlib.Path(sys.argv[1]).read_text()
text, n = re.subn(r"^members = \[.*?\]", 'members = ["sys", "plugins/panel"]', text, flags=re.M | re.S)
assert n == 1
pathlib.Path(sys.argv[2]).write_text("".join(l for l in text.splitlines(True) if not l.startswith("default-members")))
PY
# the demo's own changes. Each names the file and the text it looks for
for change in steps rounds narrow wearer programs; do
    python3 "$here/web/$change.py" "$tree" || { echo "demo: web/$change.py does not fit this version any more: the place is named above. Mend it there" >&2; exit 1; }
done

version=$(rustup run stable rustc --version | cut -d' ' -f2)
std=rust-std-$version-wasm32-unknown-emscripten
if [ "$(cat "$here/sysroot/version" 2>/dev/null)" != "$version" ]; then
    rm -rf "$here/sysroot" "$here/fetched"
    mkdir -p "$here/sysroot/lib/rustlib" "$here/fetched"
    curl -fsS -o "$here/fetched/$std.tar.xz" "https://static.rust-lang.org/dist/$std.tar.xz"
    curl -fsS -o "$here/fetched/$std.sha256" "https://static.rust-lang.org/dist/$std.tar.xz.sha256"
    [ "$(shasum -a 256 "$here/fetched/$std.tar.xz" | cut -d' ' -f1)" = "$(cut -d' ' -f1 "$here/fetched/$std.sha256")" ]
    tar -xJf "$here/fetched/$std.tar.xz" -C "$here/fetched"
    mv "$here/fetched/$std/rust-std-wasm32-unknown-emscripten/lib/rustlib/wasm32-unknown-emscripten" "$here/sysroot/lib/rustlib/"
    echo "$version" > "$here/sysroot/version"
    rm -rf "$here/fetched"
fi
