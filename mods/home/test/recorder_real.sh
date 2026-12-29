#!/bin/sh
# Home's recorder beside the real recorders of Analog, Raven and HDZero, all in one made-up DJI UI. Linux.   recorder_real.sh <empty folder>
# ANALOG, RAVEN, HDZERO, FPVOS: other folders of theirs. SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
home=$here/..
forks=$here/../../../forks
dev=$forks/tinkerglass/device
analog=${ANALOG:-$forks/analog} raven=${RAVEN:-$forks/raven} hdzero=${HDZERO:-$forks/open_ofdm} fp=${FPVOS:-$forks/fpvos}
[ "$(uname)" = Linux ] || { echo "recorder_real: the receivers' own parts need Linux: not run"; exit 0; }
mkdir -p "$1"
dir=$(cd "$1" && pwd)
root='-DRADIO_ROOT="." -DRADIO_HOME_DIR="./home" -DRADIO_BOOT_ID="./boot" -DREC_CARD="./card" -DREC_DCIM="./card/DCIM" -DREC_CARD_IS_FOLDER -D_GNU_SOURCE'
lib="-std=gnu11 -Wall -Wextra -g -O1 $root -I$dev/sdk -shared -fPIC -fvisibility=hidden"
cc -std=gnu11 -Wall -Wextra -Werror -DWITH_CAPTURE -shared -fPIC -o "$dir/libdji.so" "$here/recorder_lib.c" -lpthread
# WITH_CAPTURE's capture_full is Home's only: theirs are hidden in their libraries
cc $lib -Werror -I"$home/radio" -I"$home/preload" -o "$dir/home.so" "$here/recorder_home.c" "$home/preload/recorder.c" "$home/preload/rec_dji.c" "$home/preload/rec_files.c" "$home/preload/movtime.c" -lm -ldl
cc $lib -Werror -I"$fp/preload" -I"$fp/include" -I"$fp/gen" -o "$dir/fpvos.so" "$here/recorder_fpvos.c" "$fp/preload/record.c" -ldl
byname=; ! grep -q 'REC_ASK_START' "$analog/record.h" || byname=-DREC_BY_NAME
cc $lib -DPART_ANALOG $byname -I"$analog" -I"$analog/gen" -o "$dir/analog.so" "$here/recorder_real.c" "$analog/record.c" "$analog/capture.c" "$analog/movtime.c" -lm -ldl
cc $lib -DPART_RAVEN -DRAVEN_TG_MOD -I"$here/recorder_android" -I"$raven/src/native_ui" -I"$raven/src" -o "$dir/raven.so" "$here/recorder_real.c" "$raven/src/native_ui/record.c" "$raven/src/native_ui/capture.c" -ldl
cc $lib -DPART_HDZERO -I"$hdzero/src" -I"$hdzero" -o "$dir/hdzero.so" "$here/recorder_real.c" "$hdzero/src/record.c" "$hdzero/src/rec_times.c" "$hdzero/src/movtime.c" -lm -ldl
cc -std=gnu11 -Wall -Wextra -Werror -g -D_GNU_SOURCE $root -I"$home/radio" -I"$dev/sdk" -o "$dir/mix" "$here/recorder_mix_test.c" -Wl,--no-as-needed "$dir/libdji.so" -ldl -lpthread

moves=0; [ ! -e "$raven/src/recorder_move.h" ] || moves=1
mix() {         # [MOVED=<who>] <name> <part>:<who records>...
    at=$dir/$1; shift; mkdir -p "$at/card/DCIM"; pre=; args=
    for p in "$@"; do pre=$pre:$dir/${p%:*}.so; args="$args $dir/${p%:*}.so:${p##*:}"; done
    (cd "$at"; r=0; MOVED=${moved:-} LD_PRELOAD=${pre#:} "$dir/mix" "$dir/libdji.so" $args >log 2>&1 || r=1; echo "$r" >end) &       # they wait most of the time
}
fpvos=0; [ ! -e "$fp/include/recorder.h" ] || fpvos=1
mix goggles analog:0 fpvos:$fpvos home:- hdzero:0 raven:0         # the loader's order: by name, HDZero is open_ofdm and Raven twotoz_analog
mix backwards raven:0 hdzero:0 home:- fpvos:$fpvos analog:0
mix no_home analog:0 fpvos:0 hdzero:0 raven:0
cases="goggles backwards no_home"
if [ "$moves" = 1 ]; then               # the switch, config/home_records
    moved="analog raven open_ofdm"; mix all analog:1 fpvos:$fpvos home:- hdzero:1 raven:1
    mix all_backwards raven:1 hdzero:1 home:- fpvos:$fpvos analog:1
    mix all_no_home analog:0 fpvos:0 hdzero:0 raven:0
    moved=analog; mix only_analog analog:1 fpvos:$fpvos home:- hdzero:0 raven:0
    moved=raven; mix only_raven analog:0 fpvos:$fpvos home:- hdzero:0 raven:1
    moved=open_ofdm; mix only_hdzero analog:0 fpvos:$fpvos home:- hdzero:1 raven:0
    cases="$cases all all_backwards all_no_home only_analog only_raven only_hdzero"
fi
wait
bad=0
for c in $cases; do echo "$c:"; cat "$dir/$c/log"; [ "$(cat "$dir/$c/end")" = 0 ] || bad=1; done
[ "$bad" = 0 ]
