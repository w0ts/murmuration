#!/bin/sh
# Aircraft left out of DJI's list, with the real mods/aircraft_list between Home's reader and a list like DJI's. Linux only.
#   dji_list.sh <empty folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
list="$here/../../aircraft_list"; dev="$here/../../../forks/tinkerglass/device"
warn="-std=gnu11 -D_GNU_SOURCE -g -O1 -Wall -Wextra -Werror -I$dev/sdk -I$dev/runtime/common -I$here/../radio -I$here/../preload"
cc $warn -shared -fPIC -o "$1/libdji.so" "$here/dji_list_lib.c"
cc $warn -shared -fPIC -fvisibility=hidden -o "$1/liblist.so" "$list/aircraft_list.c" -ldl
# only the reader of dji.c is in the program
cc $warn -Wno-unused-function -ffunction-sections -fdata-sections -Wl,--gc-sections -DRADIO_ROOT="\"$1\"" -DRADIO_HOME_DIR="\"$1\"" -DRADIO_BOOT_ID="\"$1/boot\"" -o "$1/test" "$here/dji_list_test.c" \
    "$here/../preload/ask.c" "$here/../preload/clip.c" "$here/../radio/radio.c" -L"$1" -llist -ldji -Wl,-rpath,"$1" -lpthread -ldl
"$1/test"
