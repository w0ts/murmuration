#!/bin/sh
# The recorder for all receivers: its rounds, then who has the Record key, with libraries in DJI's UI's order.   recorder.sh <empty folder>
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
home=$here/..
forks=$here/../../../forks
dev=$forks/tinkerglass/device
mkdir -p "$1"
dir=$(cd "$1" && pwd)
warn="-std=gnu11 -Wall -Wextra -Werror"
san="-g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all"
inc="-I$home/radio -I$home/preload -I$dev/sdk"
root() { printf '%s' "-DRADIO_ROOT=\"$1\" -DRADIO_HOME_DIR=\"$1/home\" -DRADIO_BOOT_ID=\"$1/boot\" -DREC_CARD=\"$1/card\" -DREC_DCIM=\"$1/card/DCIM\" -DREC_CARD_IS_FOLDER"; }
cc $warn -DWITH_CAPTURE -shared -fPIC -o "$dir/libdji.so" "$here/recorder_lib.c"
cc $warn $san $(root "$dir/unit") $inc -o "$dir/recorder" "$here/recorder_test.c" "$home/preload/rec_dji.c" "$dir/libdji.so" -lm
"$dir/recorder"

# The same in DJI's UI's order. fpvOS comes before Home there; the other way round must do as well
fp=${FPVOS:-$forks/fpvos}
[ -e "$fp/include/fpvos_front.h" ] || { echo "this fpvOS has a recorder of its own only"; exit 0; }
[ "$(uname)" = Linux ] || { echo "recorder: fpvOS's own part needs Linux: the order in DJI's UI is not run"; exit 0; }
all="$(root .) -D_GNU_SOURCE"      # each case in a folder of its own
next="-include $here/recorder_next.h -shared -fPIC"
finc="-I$fp/preload -I$fp/include -I$fp/gen -I$dev/sdk"
cc $warn $all $inc $next -o "$dir/home.so" "$here/recorder_home.c" "$home/preload/recorder.c" "$home/preload/rec_dji.c" "$home/preload/rec_files.c" "$home/preload/movtime.c" -lm -lpthread
cc $warn $all $finc $next -o "$dir/fpvos.so" "$here/recorder_fpvos.c" "$fp/preload/record.c" "$fp/preload/rec_times.c" "$fp/preload/movtime.c" "$fp/preload/clip_poll.c" "$fp/preload/beep.c" -lm -lpthread
cc $warn $all $inc $next -o "$dir/old.so" "$here/recorder_old.c"
cc $warn $san $all $inc -o "$dir/who" "$here/recorder_order_test.c" "$dir/libdji.so"
who() {         # <who has the picture> <who records> <late> <part>...
    n=$((n + 1)); at=$dir/case$n; mkdir -p "$at/card/DCIM"
    a=$1; b=$2; c=$3; shift 3; set -- $(for l in "$@"; do echo "$dir/$l.so"; done)
    pre=$(IFS=:; echo "$*")
    (cd "$at"; ASAN_OPTIONS=verify_asan_link_order=0 LD_PRELOAD="$pre" "$dir/who" "$a" "$b" "$c" "$@" "$dir/libdji.so" || echo x >"$dir/failed") &
    [ $((n % 4)) != 0 ] || wait
}
n=0
who fpvos home 0 fpvos home
who fpvos home 0 home fpvos
who fpvos home 1500 fpvos home                  # DJI's UI started again under the picture, Home a little later
who fpvos itself 0 fpvos                        # no Home, or one without a recorder
who old itself 0 old home                       # a receiver that does not know of Home's
who old itself 0 home old
who old itself 0 fpvos home old
who fpvos home 0 fpvos home old
wait
[ ! -e "$dir/failed" ]
