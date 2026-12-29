#!/bin/sh
# Host tests of the home mod, with the address and undefined-behaviour sanitizers. With an NDK the device build is
# compiled too (not linked, not run).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'chmod -R u+w "$tmp"; rm -rf "$tmp"' EXIT
warn="-std=gnu11 -Wall -Wextra -Werror"
cc $warn -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -o "$tmp/radio" "$here/radio_test.c" "$here/../radio/radio.c"
mkdir "$tmp/root"
"$tmp/radio" "$tmp/root"
cc $warn -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -o "$tmp/obey" "$here/obey_test.c"
"$tmp/obey" "$tmp/root"
cc $warn -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I"$here/../radio" -o "$tmp/osd_say" "$here/osd_say_test.c" -lpthread
"$tmp/osd_say"
for copy in open_ofdm/src fpvos/include; do
    [ -d "$here/../../../forks/$copy" ] || { echo "forks/$copy is not here: left out"; continue; }
    cmp "$here/../radio/osd_say.h" "$here/../../../forks/$copy/osd_say.h"
done
cc $warn -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I"$here/../radio" -I"$here/../ui" -Dfsync=seen_fsync -o "$tmp/fleet" "$here/fleet_test.c" "$here/../ui/fleet.c" "$here/../ui/channels.c"
"$tmp/fleet"
cc $warn -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I"$here/../ui" -o "$tmp/levels" "$here/levels_test.c" "$here/../ui/levels.c"
"$tmp/levels"
cc $warn -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I"$here/../ui" -o "$tmp/status" "$here/status_test.c" "$here/../ui/status.c"
"$tmp/status"
cc $warn -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I"$here/../radio" -I"$here/../ui" -I"$here/../preload" -o "$tmp/seen" "$here/seen_test.c" "$here/../ui/seen.c" "$here/../ui/ground.c" "$here/../ui/status.c" "$here/../ui/fleet.c" "$here/../ui/channels.c"
mkdir "$tmp/seen-root"
"$tmp/seen" "$tmp/seen-root"
dev="$here/../../../forks/tinkerglass/device"
cc $warn -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I"$here/../preload" -o "$tmp/who" "$here/who_test.c"
"$tmp/who"
cc $warn -shared -fPIC -o "$tmp/libdji.so" "$here/sound_lib.c"
echo "int other_sounds;" | cc $warn -shared -fPIC -o "$tmp/libother.so" -x c -      # stands for tinkerglass's part
cc $warn -D_GNU_SOURCE -g -O1 -fsanitize=address,undefined -fno-sanitize-recover=all -I"$here/../preload" -I"$dev/sdk" -o "$tmp/sound" "$here/sound_test.c" "$here/../preload/sound.c" "$here/../preload/kept.c" "$here/../preload/give.c" "$tmp/libdji.so" -lm
mkdir "$tmp/sound-root" "$tmp/sound-other"
"$tmp/sound" "$tmp/sound-root" own "$tmp/libother.so"
"$tmp/sound" "$tmp/sound-other" other "$tmp/libother.so"
sh "$here/play.sh" "$tmp/play"
sh "$here/player.sh" "$tmp/player"
an="$here/../../../forks/analog"
# only Linux has SOCK_*; the socket is not used on this path
[ "$(uname)" = Linux ] && sock= || sock="-DSOCK_NONBLOCK=0 -DSOCK_CLOEXEC=0"
cc -std=gnu11 -D_GNU_SOURCE -g -O1 -w -fsanitize=address,undefined -fno-sanitize-recover=all $sock \
    -DRADIO_ROOT="\"$tmp/scan\"" -DRADIO_HOME_DIR="\"$tmp/scan-home\"" -DRADIO_BOOT_ID="\"$tmp/scan-boot\"" \
    -I"$an" -I"$an/view" -I"$an/gen" -I"$dev/sdk" -I"$dev/runtime/common" -I"$here/../ui" \
    -o "$tmp/analog_scan" "$here/analog_scan_test.c" "$an/view/fm_cvbs_demod.c" "$here/../ui/levels.c" -lm
"$tmp/analog_scan"
[ "$(uname)" != Linux ] || { mkdir "$tmp/wait"; sh "$here/wait.sh" "$dev/sdk" "$tmp/wait"; }
[ "$(uname)" != Linux ] || { mkdir "$tmp/dji-list"; sh "$here/dji_list.sh" "$tmp/dji-list"; }
sh "$here/dji_ours.sh" "$tmp" ours
sh "$here/dji_ours.sh" "$tmp" camera
sh "$here/dji_ours.sh" "$tmp" link
sh "$here/clean.sh" "$tmp"
sh "$here/flow.sh" "$tmp/flow"
sh "$here/power_flow.sh" "$tmp/power"
sh "$here/missing_flow.sh" "$tmp/missing"
sh "$here/open_flow.sh" "$tmp/open"
sh "$here/dji_side.sh" "$tmp/dji-side"
python3 "$here/words.py"
python3 "$here/kept.py"
sh "$here/bars.sh" "$tmp/bars"
sh "$here/recorder.sh" "$tmp/recorder"
forks="$here/../../../forks"
for d in analog fpvos/include open_ofdm/src; do
    [ -d "$forks/$d" ] || { echo "forks/$d is not here: left out"; continue; }
    for h in radio_want.h radio_obey.h radio_rec.h; do cmp "$here/../radio/$h" "$forks/$d/$h"; done
    [ ! -e "$forks/$d/recorder_move.h" ] || cmp "$here/../radio/recorder_move.h" "$forks/$d/recorder_move.h"
    [ ! -e "$forks/$d/recorder.h" ] || cmp "$here/../radio/recorder.h" "$forks/$d/recorder.h"      # those that leave recording to Home
done
echo "the forks have the same headers"
ndk=${ANDROID_NDK_HOME:-/opt/homebrew/share/android-ndk}
for clang in "$ndk"/toolchains/llvm/prebuilt/*/bin/clang; do
    [ -x "$clang" ] || { echo "no NDK: device build not checked"; break; }
    "$clang" --target=aarch64-linux-android28 $warn -O2 -c -o "$tmp/radio.o" "$here/../radio/radio.c"
    tg="$forks/tinkerglass/device"
    for f in "$here"/../ui/*.c; do
        "$clang" --target=aarch64-linux-android28 $warn -O2 -c -o "$tmp/ui.o" -I"$here/../radio" -I"$tg/sdk" -I"$tg/runtime/common" -I"$tg/lib/ui" "$f"
    done
    for f in "$here"/../player/*.c; do
        "$clang" --target=aarch64-linux-android28 $warn -O2 -c -o "$tmp/player.o" -I"$here/../player" -I"$here/../ui" -I"$tg/sdk" "$f"
    done
    for f in "$here"/../preload/*.c; do
        "$clang" --target=aarch64-linux-android28 $warn -O2 -fPIC -c -o "$tmp/preload.o" -I"$here/../radio" -I"$here/../preload" -I"$tg/sdk" -I"$tg/runtime/common" "$f"
    done
    echo "device build compiles"
done
