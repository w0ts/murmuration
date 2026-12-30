#!/bin/sh
# The program that plays recordings (rust/player): with libavcodec in place of the goggles' decoder, then the goggles' side with made-up libraries.   player.sh <empty folder>; GOGGLES_ONLY=1, PREVIEW_ONLY=1: only that part
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
home=$here/..
rust=$home/../../rust
mkdir -p "$1/libs" "$1/score"
out=$(cd "$1" && pwd)
tg=${TG_SRC:-$home/../../forks/tinkerglass}
flags="-DTG_HOST -std=gnu11 -Wall -Wextra -Werror -g -O1 -I$home/ui -I$tg/device/sdk"
# HDZero's program has this header
cc $flags -fsanitize=address,undefined -fno-sanitize-recover=all -o "$out/first_to_go" "$here/first_to_go_test.c"
"$out/first_to_go" "$out/score"
av="$(pkg-config --cflags libavcodec libavutil)"
cc $flags $av -c -o "$out/out_av.o" "$here/out_av.c"
rm -f "$out/libplayer_av.a"
ar rc "$out/libplayer_av.a" "$out/out_av.o"
cc $flags -shared -fPIC $av -o "$out/libs/libavcodec.so" "$here/old_avcodec.c" $(pkg-config --libs libavcodec libavutil)
cp "$out/libs/libavcodec.so" "$out/libs/libavutil.so"
cc $flags -shared -fPIC -o "$out/libs/libduml_hal.so" "$here/fake_hal.c" -lpthread
cc $flags -shared -fPIC -o "$out/libs/libduml_vcodec.so" "$here/fake_vcodec.c" "$out/libs/libduml_hal.so"
# With the checks of a debug build: a sum that does not fit ends the program
folders="-L$out $(pkg-config --variable=libdir libavcodec | sed 's/^./-L&/')"
built=${CARGO_TARGET_DIR:-$rust/target}/${CARGO_BUILD_TARGET:+$CARGO_BUILD_TARGET/}debug
(cd "$rust" && cargo test ${CARGO_FLAGS:-} -p home-player -p home-player-edge && cargo build ${CARGO_FLAGS:-} -p home-player-edge --bin home_player && RUSTFLAGS="${RUSTFLAGS:-} $folders" cargo build ${CARGO_FLAGS:-} -p home-player-edge --features av --example player_av)
cp "$built/examples/player_av" "$out/player"
cp "$built/home_player" "$out/player_goggles"
[ -n "${GOGGLES_ONLY:-}${PREVIEW_ONLY:-}" ] || { python3 "$here/player_test.py" "$out/player" "$out"; python3 "$here/back_test.py" "$out/player" "$out/back"; }
[ -n "${GOGGLES_ONLY:-}" ] || python3 "$here/preview_test.py" "$out/player" "$out"
[ -n "${PREVIEW_ONLY:-}" ] || python3 "$here/player_goggles_test.py" "$out/player_goggles" "$out"
