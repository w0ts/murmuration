#!/bin/sh
# Home's recorder beside the real recorders of Analog and HDZero, all in one made-up DJI UI. Linux.   recorder_real.sh <empty folder>
# ANALOG, HDZERO, FPVOS: other folders of theirs. SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
home=$here/..
forks=$here/../../../forks
dev=$forks/tinkerglass/device
analog=${ANALOG:-$forks/analog} hdzero=${HDZERO:-$forks/open_ofdm} fp=${FPVOS:-$forks/fpvos}
[ "$(uname)" = Linux ] || { echo "recorder_real: the receivers' own parts need Linux: not run"; exit 0; }
mkdir -p "$1"
dir=$(cd "$1" && pwd)
root='-DRADIO_ROOT="." -DRADIO_HOME_DIR="./home" -DRADIO_BOOT_ID="./boot" -DREC_CARD="./card" -DREC_DCIM="./card/DCIM" -DREC_CARD_IS_FOLDER -D_GNU_SOURCE'
lib="-std=gnu11 -Wall -Wextra -g -O1 $root -I$dev/sdk -shared -fPIC -fvisibility=hidden"
cc -std=gnu11 -Wall -Wextra -Werror -DWITH_CAPTURE -shared -fPIC -o "$dir/libdji.so" "$here/recorder_lib.c" -lpthread
# WITH_CAPTURE's capture_full is Home's only: theirs are hidden in their libraries
cc $lib -Werror -I"$home/radio" -I"$home/preload" -o "$dir/home.so" "$here/recorder_home.c" "$home/preload/recorder.c" "$home/preload/rec_dji.c" "$home/preload/rec_files.c" "$home/preload/movtime.c" -lm -ldl -lpthread
cc $lib -Werror -I"$fp/preload" -I"$fp/include" -I"$fp/gen" -o "$dir/fpvos.so" "$here/recorder_fpvos.c" "$fp/preload/record.c" "$fp/preload/rec_times.c" "$fp/preload/movtime.c" "$fp/preload/clip_poll.c" "$fp/preload/beep.c" -lm -ldl -lpthread
byname=; ! grep -q 'REC_ASK_START' "$analog/record.h" || byname=-DREC_BY_NAME
cc $lib -DPART_ANALOG $byname -I"$analog" -I"$analog/gen" -o "$dir/analog.so" "$here/recorder_real.c" "$analog/record.c" "$analog/capture.c" "$analog/movtime.c" -lm -ldl
cc $lib -DPART_HDZERO -I"$hdzero/src" -I"$hdzero" -o "$dir/hdzero.so" "$here/recorder_real.c" "$hdzero/src/record.c" "$hdzero/src/rec_times.c" "$hdzero/src/movtime.c" -lm -ldl
cc -std=gnu11 -Wall -Wextra -Werror -g -D_GNU_SOURCE $root -I"$home/radio" -I"$dev/sdk" -o "$dir/mix" "$here/recorder_mix_test.c" -Wl,--no-as-needed "$dir/libdji.so" -ldl -lpthread

moves=0; [ ! -e "$analog/recorder_move.h" ] || moves=1
mix() {         # [MOVED=<who>] <name> <part>:<who records>...
    at=$dir/$1; shift; mkdir -p "$at/card/DCIM"; pre=; args=
    for p in "$@"; do pre=$pre:$dir/${p%:*}.so; args="$args $dir/${p%:*}.so:${p##*:}"; done
    (cd "$at"; r=0; MOVED=${moved:-} LD_PRELOAD=${pre#:} "$dir/mix" "$dir/libdji.so" $args >log 2>&1 || r=1; echo "$r" >end) &       # they wait most of the time
}
# fpvOS leaves it to Home while run/fpvos/front says so (recorder_home.c)
fpvos=0; [ ! -e "$fp/include/fpvos_front.h" ] || fpvos=1
mix goggles analog:0 fpvos:$fpvos home:- hdzero:0         # the loader's order: by name, HDZero is open_ofdm
mix backwards hdzero:0 home:- fpvos:$fpvos analog:0
mix no_home analog:0 fpvos:0 hdzero:0
cases="goggles backwards no_home"
if [ "$moves" = 1 ]; then               # the switch, config/home_records
    moved="analog open_ofdm"; mix all analog:1 fpvos:$fpvos home:- hdzero:1
    mix all_backwards hdzero:1 home:- fpvos:$fpvos analog:1
    mix all_no_home analog:0 fpvos:0 hdzero:0
    moved=analog; mix only_analog analog:1 fpvos:$fpvos home:- hdzero:0
    moved=open_ofdm; mix only_hdzero analog:0 fpvos:$fpvos home:- hdzero:1
    cases="$cases all all_backwards all_no_home only_analog only_hdzero"
fi
wait
bad=0
for c in $cases; do echo "$c:"; cat "$dir/$c/log"; [ "$(cat "$dir/$c/end")" = 0 ] || bad=1; done
[ "$bad" = 0 ]
