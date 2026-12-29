#!/bin/sh
# DJI's own signs over a picture of ours, against a made-up DJI: clean.sh <folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dev="$here/../../../forks/tinkerglass/device"
r="$1/clean-root"
mkdir -p "$r/run/radio" "$r/run/display"
cc="cc -std=gnu11 -Wall -Wextra -Werror -D_GNU_SOURCE -D_DARWIN_C_SOURCE -g -O1 -I$here/../preload -I$here/../radio -I$dev/sdk -I$dev/runtime/common"
$cc -shared -fPIC -o "$1/libdjiclean.so" "$here/clean_lib.c"
# shellcheck disable=SC2086
$cc -DRADIO_ROOT=\"$r\" -DRADIO_HOME_DIR=\"$r\" -DRADIO_BOOT_ID=\"$r/boot\" -fsanitize=address,undefined -fno-sanitize-recover=all -rdynamic \
    -o "$1/clean" "$here/clean_test.c" "$here/../preload/clean.c" "$1/libdjiclean.so" -lpthread
"$1/clean"
