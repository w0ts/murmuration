#!/bin/sh
# Home's tests on this computer: tools/test.sh [what cargo test takes, such as -p home-pages]. JOBS: 4
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
PATH="$(dirname "$(rustup which rustc --toolchain stable)"):$PATH"; export PATH
export CARGO_BUILD_JOBS="${JOBS:-4}" TG_SRC="$here/forks/tinkerglass" HOME_TOOLKIT="$here/out/home/mac"
[ -f "$HOME_TOOLKIT/libtgui.a" ] || sh "$here/tools/home.sh" mac
cd "$here/rust"
[ $# -gt 0 ] || set -- --workspace
RUSTFLAGS="-Clink-arg=$HOME_TOOLKIT/libtgui.a -Clink-arg=-lm" cargo test --locked --target-dir target/linked "$@"
