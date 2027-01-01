#!/bin/sh
# Inside a Linux container: build.sh <linux-5.4.123 with patch-5.4.123-rt59> <headers of the goggles> <out>
# The headers are the archive inside the goggles' own /system/lib/modules/kheaders.ko. They count, not the public ones: DJI changed
# structures of the USB part (usb_request, usb_function_driver), and a module with the public ones would write to the wrong places.
set -eu
here=$(cd "$(dirname "$0")" && pwd) src=$1 goggles=$2 out=$3
export ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- KBUILD_BUILD_USER=murmuration KBUILD_BUILD_HOST=murmuration
rm -rf "$out/tree"; mkdir -p "$out"
cp -r "$src" "$out/tree"; cd "$out/tree"
settings() {
    sed -n 's/^#define \(CONFIG_[A-Za-z0-9_]*\)_MODULE 1$/\1=m/p; t; s/^#define \(CONFIG_[A-Za-z0-9_]*\) 1$/\1=y/p; t; s/^#define \(CONFIG_[A-Za-z0-9_]*\) \(.*\)$/\1=\2/p' \
        "$goggles/include/generated/autoconf.h"
}
settings > .config
make -s olddefconfig >/dev/null
make -s -j"${JOBS:-4}" modules_prepare
# from here on theirs, with their settings
cp -r "$goggles/include/." include/
cp -r "$goggles/arch/arm64/include/." arch/arm64/include/
# also for the compiler: a newer one would else look for the stack's guard in the task, at a place that DJI's kernel does not have
settings > include/config/auto.conf
mkdir -p "$out/module"; cp "$here"/*.c "$here"/*.h "$here/Makefile" "$out/module/"
make -j"${JOBS:-4}" M="$out/module" modules 2>&1 | tee "$out/build.log"
cp "$out/module/tg_ecm.ko" "$out/tg_ecm.debug.ko"
${CROSS_COMPILE}strip --strip-debug --strip-unneeded -o "$out/tg_ecm.ko" "$out/tg_ecm.debug.ko"
modinfo "$out/tg_ecm.ko"; ls -l "$out"/*.ko
