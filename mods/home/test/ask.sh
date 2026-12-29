#!/bin/sh
# A press in DJI's own menus waits for our receiver. On Linux only: ask.sh <tinkerglass's device/sdk> <empty folder>
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
sdk=$1 tmp=$2
[ "$(uname)" = Linux ] || { echo "ask: only on Linux"; exit 2; }
warn="-std=gnu11 -D_GNU_SOURCE -O1 -g -Wall -Wextra -Werror"
root="$tmp/root"
mkdir -p "$root"
ours="-DRADIO_ROOT=\"$root\" -DRADIO_HOME_DIR=\"$root\" -DRADIO_BOOT_ID=\"$root/boot_id\" -DASK_LAUNCH=\"$root/run/menu/launch-\""
gcc $warn -shared -fPIC -o "$tmp/libdjiui.so" "$here/test/ask_lib.c"
mkdir "$tmp/other"
gcc $warn -shared -fPIC -DDeviceVTgPairFrequency=another_name -o "$tmp/other/libdjiui.so" "$here/test/ask_lib.c"
gcc $warn -fsanitize=undefined -fno-sanitize-recover=all $ours -rdynamic -I"$here/preload" -I"$here/radio" -I"$sdk" -o "$tmp/ask" "$here/test/ask_test.c" "$here/preload/ask.c" "$here/radio/radio.c" -L"$tmp" -ldjiui -ldl
LD_LIBRARY_PATH="$tmp" "$tmp/ask" "$root"
LD_LIBRARY_PATH="$tmp/other" "$tmp/ask" "$root" other
