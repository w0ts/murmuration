#!/bin/sh
# Mac: the base with its start program, and modules for /data from the whole package given. Everything into base/out. 3 programs at once at most.
# build.sh <whole package .zip>      WHOLE_BASE=1 in front: the menu, the console, the hub and the whole screen library in the base, no module `core`
set -eu
here=$(cd "$(dirname "$0")" && pwd); tree=$here/../forks/tinkerglass; whole=${1:?whole package}
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-/opt/homebrew/share/android-ndk}" TG_VERSION_SUFFIX=base2 UV_THREADPOOL_SIZE=3
first=core,home,screencast,pcdisplay; [ -z "${WHOLE_BASE:-}" ] || first=home,screencast,pcdisplay
rm -rf "$here/out"; mkdir -p "$here/out"
cd "$tree"
nice -n 19 node --import tsx --input-type=module -e 'const { build } = await import(process.argv[1] + "/host/cli/src/build.ts"); const r = await build(process.argv[1], { base: process.env.WHOLE_BASE ? "whole" : true, coreOnly: true, jobs: 3, out: process.argv[2] }); console.log(r.zip);' "$PWD" "$here/out/base"
mv "$here"/out/base/tinkerglass-*.zip "$here/out/base.zip"; rm -rf "$here/out/base"
nice -n 19 node --import tsx "$here/base_texts.mts" "$here/out/base.zip" "$whole"
nice -n 19 node --import tsx "$here/modules.mts" "$whole" "$here/out" "$first" "$first,analog,fpvos,backpack,aircraft_list,realview_wide,tfourj_update_blocker"
(cd "$here/out" && find . -type f ! -name SHA256 | sort | xargs shasum -a 256 > SHA256 && wc -l SHA256)
