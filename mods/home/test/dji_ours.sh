#!/bin/sh
# DJI's link as one more receiver, against a made-up DJI: dji_ours.sh <folder> ours
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dev="$here/../../../forks/tinkerglass/device"
r="$1/dji-$2-root"
mkdir -p "$r/run/radio"
cc="cc -std=gnu11 -Wall -Wextra -Werror -D_GNU_SOURCE -D_DARWIN_C_SOURCE -g -O1 -I$here/../preload -I$here/../radio -I$dev/sdk -I$dev/runtime/common"
root="-DRADIO_ROOT=\"$r\" -DRADIO_HOME_DIR=\"$r\" -DRADIO_BOOT_ID=\"$r/boot\""
san="-fsanitize=address,undefined -fno-sanitize-recover=all"
lib=
if [ "$2" = ours ]; then
    lib="$1/libdjiui.so"
    $cc -shared -fPIC -o "$lib" "$here/dji_ours_lib.c"
fi
# shellcheck disable=SC2086
$cc $root $san -rdynamic -o "$1/dji-$2" "$here/dji_$2_test.c" "$here/../preload/dji_$2.c" $lib -lpthread
"$1/dji-$2"
[ "$2" = ours ] || exit 0
# the same against a DJI that cannot set the enhanced display
rm -rf "$r" "$1/libdjiui.so"
mkdir -p "$r/run/radio"
$cc -DWITHOUT_ENHANCED -shared -fPIC -o "$1/libdjiui.so" "$here/dji_ours_lib.c"
"$1/dji-ours" without-enhanced
