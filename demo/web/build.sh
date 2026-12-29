#!/bin/bash
# build.sh: Home for the browser. The same Rust and the same toolkit in C as for the goggles; web/c is what is left of them.
# Everything it makes is in this folder. JOBS: 3
set -euo pipefail
web=$(cd "$(dirname "$0")" && pwd)
here=$(dirname "$web")
tree=$here/tree tg=$here/tree/forks/tinkerglass out=$here/out home=$here/tree/mods/home
export PATH="$(dirname "$(rustup which rustc --toolchain stable)"):$PATH" CARGO_BUILD_JOBS="${JOBS:-3}" EMCC_CORES="${JOBS:-3}"
export EM_CACHE=$here/cache CARGO_TARGET_DIR=$here/target
if [ ! -d "$EM_CACHE" ]; then cp -R "$(dirname "$(readlink -f "$(command -v emcc)")")/../libexec/cache" "$EM_CACHE"; fi
mkdir -p "$out/o"

flags=(-O3 -msimd128 -std=gnu11 -Wall -Wextra -Werror -D_GNU_SOURCE -DTG_HOST -DTG_BUILD_VERSION='"web"'
    -I"$tg/device/sdk" -I"$tg/device/runtime/common" -I"$tg/device/lib/ui" -I"$home/radio" -I"$home/ui")
object() { emcc "${flags[@]}" "${@:3}" -c -o "$out/o/$2.o" "$1"; }
# the buttons come from the page (web/c/page.c), nothing else of the toolkit is different
object "$tg/device/lib/ui/ui.c" ui -Dtg_ui_key=tg_ui_key_goggles -Dtg_ui_held=tg_ui_held_goggles
object "$tg/device/lib/ui/draw.c" draw
object "$tg/device/runtime/common/tgc.c" tgc
object "$home/sim/receivers.c" receivers -include sys/sysmacros.h -DRECEIVERS_IN_STEPS -DAIR_ALSO=5839 -DRADIO_ROOT='"/g"' -DRADIO_HOME_DIR='"/g"' -DRADIO_BOOT_ID='"/g/boot_id"'
object "$web/c/page.c" page -I"$home/over"
object "$web/c/scene.c" scene
object "$web/c/sound.c" sound -I"$home/preload"
rm -f "$out/libtgui.a"
emar rc "$out/libtgui.a" "$out"/o/*.o

export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUSTFLAGS="--sysroot $here/sysroot -Ctarget-feature=+simd128 --remap-path-prefix=$here=home --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry/src=crates"
pages=()
if grep -q "^pub fn mac_app(" "$tree/os/plugins/airdrop/src/page.rs"; then pages=(--features mac-app); fi
(cd "$web/rust" && TG_SRC=$tg cargo build --release --target wasm32-unknown-emscripten ${pages[@]+"${pages[@]}"})

emcc -O3 -msimd128 -o "$out/home.js" "$CARGO_TARGET_DIR/wasm32-unknown-emscripten/release/libhome_web.a" "$out/libtgui.a" \
    --js-library "$web/js/sockets.js" -Wl,--wrap=mmap -Wl,--wrap=munmap --no-entry \
    -sMODULARIZE -sEXPORT_NAME=homeModule -sENVIRONMENT=web -sFORCE_FILESYSTEM -sALLOW_MEMORY_GROWTH -sINITIAL_MEMORY=96MB -sSTACK_SIZE=1MB \
    -sEXPORTED_FUNCTIONS=_home_begin,_home_round,_home_wears,_home_still,_page_picture,_page_ground,_page_film,_page_still,_page_touched,_page_small,_page_small_size,_page_sound,_page_sound_chosen,_page_hold,_page_let_go,_site_page,_site_length,_site_small,_receivers_begin,_receivers_step,_malloc,_free \
    -sINCOMING_MODULE_JS_API=wasmBinary,preRun,print,printErr     -sEXPORTED_RUNTIME_METHODS=FS,ENV,HEAPU8,stringToNewUTF8
ls -l "$out/home.js" "$out/home.wasm"
node "$web/clips.mjs"
node "$web/pack.mjs"
