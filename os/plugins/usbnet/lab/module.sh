#!/bin/sh
# In the container of the lab: module.sh <Linux source> <its build folder> <out>. The same module for the test machine's kernel.
set -eu
here=$(cd "$(dirname "$0")/../kernel" && pwd)
mkdir -p "$3"; cp "$here"/*.c "$here"/*.h "$here/Makefile" "$3/"
make -s -C "$1" O="$2" M="$3" ARCH=arm64 CROSS_COMPILE=aarch64-linux-gnu- -j4 modules
