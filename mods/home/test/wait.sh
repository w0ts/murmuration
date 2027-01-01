#!/bin/sh
# How long DJI's side calls an aircraft lost, in a made-up DJI UI. On Linux only: wait.sh <tinkerglass's device/sdk> <empty folder>
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
sdk=$1 tmp=$2
fs() { stat -f -c %T "$1"; }
[ "$(uname)" = Linux ] || { echo "wait: only on Linux"; exit 2; }
warn="-std=gnu11 -D_GNU_SOURCE -O1 -g -Wall -Wextra -Werror"
gcc $warn -shared -fPIC -o "$tmp/libdjiui.so" "$here/test/wait_lib.c" -lpthread
mkdir "$tmp/other"
gcc $warn -shared -fPIC -D_ZN11HdvtManager17modemRequestStateERh=another_name -o "$tmp/other/libdjiui.so" "$here/test/wait_lib.c" -lpthread
ram=$(mktemp -d /dev/shm/tg-wait.XXXXXX)      # memory, as run/ and /tmp on the goggles
trap 'rm -rf "$ram"' EXIT
[ "$(fs "$ram")" = tmpfs ] || { echo "wait: /dev/shm is not in memory"; exit 2; }
build() {     # name, its root, the folder that stands for /tmp
    mkdir -p "$2/run/radio" "$2/data" "$3"
    echo this-start >"$2/boot_id"
    gcc $warn -DDJI_GONE_MS=3000 -DRADIO_HOME_DIR="\"$2\"" -DRADIO_ROOT="\"$2\"" -DRADIO_BOOT_ID="\"$2/boot_id\"" -DDJI_DIR_RAM="\"$3\"" -rdynamic -I"$here/preload" -I"$here/radio" -I"$sdk" -o "$tmp/wait-$1" "$here/test/wait_test.c" "$here/preload/dji.c" "$here/preload/clip.c" -L"$tmp" -ldjiui -ldl -lpthread
}
build new "$ram/new" "$ram/tmp"
build old "$ram/old" "$ram/tmp"
LD_LIBRARY_PATH="$tmp" "$tmp/wait-new" "$ram/new"
LD_LIBRARY_PATH="$tmp/other" "$tmp/wait-old" "$ram/old" old
LD_LIBRARY_PATH="$tmp" "$tmp/wait-new" "$ram/new" life
disk=$tmp                                     # run/ on flash: a folder that is not in memory
if [ "$(fs "$disk")" = tmpfs ]; then disk=$(mktemp -d /var/tmp/tg-wait.XXXXXX); trap 'rm -rf "$ram" "$disk"' EXIT; fi
[ "$(fs "$disk")" != tmpfs ] || { echo "wait: no folder on a disk, so run/ on flash cannot be tried"; exit 2; }
build flash "$disk/flash" "$ram/flash"
LD_LIBRARY_PATH="$tmp" "$tmp/wait-flash" "$disk/flash" flash
build nowhere "$disk/nowhere" "$disk/no-memory"
LD_LIBRARY_PATH="$tmp" "$tmp/wait-nowhere" "$disk/nowhere" nowhere
