#!/bin/sh
# The program that plays recordings: with libavcodec in place of the goggles' decoder, then the goggles' side with made-up libraries.   player.sh <empty folder>; GOGGLES_ONLY=1: only the second, in the folder of a run before
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
home=$here/..
mkdir -p "$1"
p=$home/player
tg=${TG_SRC:-$home/../../forks/tinkerglass}
flags="-DTG_HOST -std=gnu11 -Wall -Wextra -Werror -g -O1 -I$p -I$home/ui -I$tg/device/sdk"
both="$p/main.c $p/show.c $p/back.c $p/guard.c $p/source.c $p/mov.c $p/sps.c $p/preview.c $p/soft.c $p/soft_known.c $p/track.c $home/ui/movie.c $home/ui/boxes.c $home/ui/status.c"
mkdir -p "$1/score"
cc $flags -fsanitize=address,undefined -fno-sanitize-recover=all -o "$1/first_to_go" "$here/first_to_go_test.c"
"$1/first_to_go" "$1/score"
cc $flags -fsanitize=address,undefined -fno-sanitize-recover=all $(pkg-config --cflags libavcodec libavutil) -Dclock_gettime=player_clock -Dpoll=player_poll -o "$1/player" $both "$here/out_av.c" $(pkg-config --libs libavcodec libavutil)
cc $flags -fsanitize=address,undefined -fno-sanitize-recover=all $(pkg-config --cflags libavcodec libavutil) -o "$1/every" "$here/every_test.c" ${both#"$p/main.c "} "$here/out_av.c" $(pkg-config --libs libavcodec libavutil)
"$1/every"
mkdir -p "$1/libs"
cc $flags -shared -fPIC $(pkg-config --cflags libavcodec libavutil) -o "$1/libs/libavcodec.so" "$here/old_avcodec.c" $(pkg-config --libs libavcodec libavutil)
cp "$1/libs/libavcodec.so" "$1/libs/libavutil.so"
[ -n "${GOGGLES_ONLY:-}${PREVIEW_ONLY:-}" ] || { python3 "$here/player_test.py" "$1/player" "$1"; python3 "$here/back_test.py" "$1/player" "$1/back"; }
python3 "$here/preview_test.py" "$1/player" "$1"
[ -z "${PREVIEW_ONLY:-}" ] || exit 0
cc $flags -fsanitize=address,undefined -fno-sanitize-recover=all -o "$1/sps" "$here/sps_test.c" "$p/sps.c"
"$1/sps"
cc $flags -fsanitize=address,undefined -fno-sanitize-recover=all -o "$1/track" "$here/track_test.c" "$p/track.c" "$home/ui/boxes.c"
"$1/track"
cc $flags -fsanitize=address,undefined -fno-sanitize-recover=all -o "$1/enlarge" "$here/enlarge_test.c" "$p/enlarge.c"
"$1/enlarge"
mkdir -p "$1/libs"
cc $flags -shared -fPIC -o "$1/libs/libduml_hal.so" "$here/fake_hal.c" -lpthread
cc $flags -shared -fPIC -o "$1/libs/libduml_vcodec.so" "$here/fake_vcodec.c" "$1/libs/libduml_hal.so"
for san in address,undefined thread; do
    cc $flags -fsanitize=$san -fno-sanitize-recover=all -o "$1/player_goggles" $both "$p/out_goggles.c" "$p/enlarge.c" "$p/hal.c" "$p/screen.c" -lpthread
    python3 "$here/player_goggles_test.py" "$1/player_goggles" "$1"
done
