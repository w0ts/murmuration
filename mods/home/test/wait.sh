#!/bin/sh
# How long DJI's side calls an aircraft lost, in a made-up DJI UI. On Linux only: wait.sh <tinkerglass's device/sdk> <empty folder>
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
sdk=$1 tmp=$2
[ "$(uname)" = Linux ] || { echo "wait: only on Linux"; exit 2; }
warn="-std=gnu11 -D_GNU_SOURCE -O1 -g -Wall -Wextra -Werror"
gcc $warn -shared -fPIC -o "$tmp/libdjiui.so" "$here/test/wait_lib.c" -lpthread
mkdir "$tmp/other"
gcc $warn -shared -fPIC -D_ZN11HdvtManager17modemRequestStateERh=another_name -o "$tmp/other/libdjiui.so" "$here/test/wait_lib.c" -lpthread
for w in new old; do
    root="$tmp/$w"
    mkdir -p "$root/run/radio" "$root/data"
    echo this-start >"$root/boot_id"
    gcc $warn -DDJI_GONE_MS=3000 -DRADIO_HOME_DIR="\"$root\"" -DRADIO_ROOT="\"$root\"" -DRADIO_BOOT_ID="\"$root/boot_id\"" -rdynamic -I"$here/preload" -I"$here/radio" -I"$sdk" -o "$tmp/wait-$w" "$here/test/wait_test.c" "$here/preload/dji.c" -L"$tmp" -ldjiui -ldl -lpthread
done
LD_LIBRARY_PATH="$tmp" "$tmp/wait-new" "$tmp/new"
LD_LIBRARY_PATH="$tmp/other" "$tmp/wait-old" "$tmp/old" old
