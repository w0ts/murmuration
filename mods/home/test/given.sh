#!/bin/sh
# What DJI's UI is given instead of its background and its letters. On Linux only: given.sh <tinkerglass's device/sdk> <empty folder>
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
sdk=$1 tmp=$2
[ "$(uname)" = Linux ] || { echo "given: only on Linux"; exit 2; }
warn="-std=gnu11 -D_GNU_SOURCE -O1 -g -Wall -Wextra -Werror -U_FORTIFY_SOURCE"
san="-fsanitize=undefined -fno-sanitize-recover=all"
cc $warn -shared -fPIC -o "$tmp/libdjiui.so" "$here/test/given_lib.c"
cc $warn -shared -fPIC -o "$tmp/libother.so" "$here/test/given_other.c"
cc $warn $san -rdynamic -I"$here/preload" -I"$sdk" -o "$tmp/given" "$here/test/given_test.c" "$here/preload/kept.c" "$here/preload/give.c" "$here/preload/background.c" "$here/preload/trial.c" "$here/preload/osd_fonts.c" "$here/preload/goggles_font.c" -L"$tmp" -ldjiui -Wl,-rpath,"$tmp" -ldl -lpthread
mkdir "$tmp/ours" "$tmp/theirs"
"$tmp/given" "$tmp/ours" "$here/assets" "$tmp/libother.so"
"$tmp/given" "$tmp/theirs" "$here/assets" "$tmp/libother.so" other
cc $warn $san -rdynamic -DTRIAL_HEALTHY_MS=700 -I"$here/preload" -I"$sdk" -o "$tmp/trial" "$here/test/trial_test.c" "$here/preload/kept.c" "$here/preload/give.c" "$here/preload/background.c" "$here/preload/trial.c" -L"$tmp" -ldjiui -Wl,-rpath,"$tmp" -ldl -lpthread
mkdir "$tmp/tries"
"$tmp/trial" "$tmp/tries" "$here/assets"
