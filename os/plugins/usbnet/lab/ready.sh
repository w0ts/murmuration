#!/bin/sh
# In the container of the lab, with a network: ready.sh <lab> <out>. What seldom changes: the test machine's kernel 5.4.123-rt59, our module for it, and
# Debian's busybox and mksh for arm64. Needs 3 GB in /tmp.
set -eu
lab=$(cd "$1" && pwd); mkdir -p "$2"; out=$(cd "$2" && pwd); from=https://cdn.kernel.org/pub/linux/kernel
mkdir /tmp/ready; cd /tmp/ready; mkdir -p apt/lists/partial apt/cache/archives/partial
curl -sSfL $from/v5.x/linux-5.4.123.tar.xz | tar xJ
curl -sSfL $from/projects/rt/5.4/older/patch-5.4.123-rt59.patch.xz | xz -d | patch -d linux-5.4.123 -p1 -s
cat "$lab/kernel.config" "$lab/usb.config" > fragment; mkdir build
export ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- KBUILD_BUILD_USER=test KBUILD_BUILD_HOST=test
make -s -C linux-5.4.123 O=/tmp/ready/build KCONFIG_ALLCONFIG=/tmp/ready/fragment allnoconfig
make -s -C linux-5.4.123 O=/tmp/ready/build -j4 Image modules_prepare
sh "$lab/module.sh" /tmp/ready/linux-5.4.123 /tmp/ready/build /tmp/ready/module
# a list of packages of its own: this is not root
apt() { apt-get -q -o APT::Architecture=arm64 -o APT::Architectures=arm64 -o APT::Sandbox::User= -o Dir::State::lists=/tmp/ready/apt/lists -o Dir::Cache=/tmp/ready/apt/cache "$@" > /dev/null; }
apt update; apt download busybox-static mksh; for d in ./*.deb; do dpkg -x "$d" debs; done
mkdir -p "$out/lib"
cp build/arch/arm64/boot/Image module/tg_ecm.ko debs/bin/busybox debs/bin/mksh "$out/"
cp /usr/aarch64-linux-gnu/lib/ld-linux-aarch64.so.1 /usr/aarch64-linux-gnu/lib/libc.so.6 "$out/lib/"
