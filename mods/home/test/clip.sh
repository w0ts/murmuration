#!/bin/sh
# DJI's question for its last background clip, against a made-up media server: clip.sh <empty folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dev="$here/../../../forks/tinkerglass/device"
r="$1/clip-root"
mkdir -p "$r/data/home" "$r/clips"
cc -std=gnu11 -Wall -Wextra -Werror -D_GNU_SOURCE -D_DARWIN_C_SOURCE -g -O1 -I"$here/../preload" -I"$here/../radio" -I"$dev/sdk" -I"$dev/runtime/common" \
    -DRADIO_ROOT=\""$r"\" -DRADIO_HOME_DIR=\""$r"\" -DCLIP_DIR=\""$r/clips"\" -fsanitize=address,undefined -fno-sanitize-recover=all -o "$1/clip" "$here/clip_test.c" -ldl -lpthread
"$1/clip"
