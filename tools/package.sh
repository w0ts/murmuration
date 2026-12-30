#!/bin/sh
# The whole package for the goggles: tools/package.sh      into forks/tinkerglass/out/whole. JOBS: 4
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
PATH="$(dirname "$(rustup which rustc --toolchain stable)"):$PATH"; export PATH
export JOBS="${JOBS:-4}"
export CARGO_BUILD_JOBS="$JOBS" TG_SRC="$here/forks/tinkerglass" ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-/opt/homebrew/share/android-ndk}"
cd "$here/forks/tinkerglass"
[ -d node_modules ] || pnpm install --frozen-lockfile
node --input-type=module -e 'import { gen } from "./host/cli/src/gen.ts"; for (const g of gen(process.cwd(), false)) if (g.changed) console.log("updated " + g.path)'
sh "$here/tools/home.sh" goggles
mkdir -p "$here/mods/home/out"
cp "$here/out/home/goggles/home" "$here/out/home/goggles/home_player" "$here/mods/home/out/"
rm -rf out/whole
node bin/tg.js dev pack-all --jobs "$JOBS"
python3 "$here/tools/onepackage/stays_off.py" out/whole/*.zip
