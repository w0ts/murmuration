#!/bin/sh
# Compares how DJI's kernel and our module lay out what both use: names, sizes and offsets of every member. On a Linux computer with
# aarch64-linux-gnu-gcc and pahole (the image of build.sh):
#   layouts.sh <out>/tree <headers of the goggles> <empty folder> <out>/tg_ecm.debug.ko [DJI's .ko with debug information ...]
# <out> is that of build.sh, which builds with the goggles' headers: this shows that nothing public was left among them.
# The headers are in the goggles' /system/lib/modules/kheaders.ko (`adb pull`, reading only): an xz archive inside the file, from the bytes
# fd 37 7a 58 5a 00 on. Unpack it into a folder of its own:
#   python3 -I -c 'import sys; d = open(sys.argv[1], "rb").read(); sys.stdout.buffer.write(d[d.find(b"\xfd7zXZ\0"):])' kheaders.ko | bsdtar -xf - -C headers
# (bsdtar says "corrupted input" at the very end, behind the archive.) A side is compiled with its own headers and its own autoconf.h, the
# same compiler and the same small program, so a difference is one of DJI's settings or patches. What a .ko of DJI's has of these it shows
# as DJI's compiler made it: that is the stronger proof (cfg80211.ko has net_device and sk_buff). None is known that has the USB ones.
set -eu
ours=$1 theirs=$2 out=$3
shift 3
all="net_device net_device_ops ethtool_ops sk_buff usb_function usb_gadget usb_gadget_ops usb_composite_dev usb_configuration usb_request usb_ep usb_function_instance usb_function_driver config_item_type module"
cat > "$out/probe.c" <<'C'
#include <linux/module.h>
#include <linux/netdevice.h>
#include <linux/etherdevice.h>
#include <linux/ethtool.h>
#include <linux/skbuff.h>
#include <linux/configfs.h>
#include <linux/usb/composite.h>
#include <linux/usb/gadget.h>
struct net_device a; struct net_device_ops b; struct ethtool_ops c; struct sk_buff d;
struct usb_function e; struct usb_gadget f; struct usb_gadget_ops g; struct usb_composite_dev h;
struct usb_configuration i; struct usb_request j; struct usb_ep k; struct usb_function_instance l;
struct usb_function_driver m; struct config_item_type n; struct module o;
C
compile() { # <headers> <object>
    # shellcheck disable=SC2046
    aarch64-linux-gnu-gcc -g -c -nostdinc -isystem "$(aarch64-linux-gnu-gcc -print-file-name=include)" \
        -I"$1/arch/arm64/include" -I"$1/arch/arm64/include/generated" -I"$1/include" \
        -I"$1/arch/arm64/include/uapi" -I"$1/arch/arm64/include/generated/uapi" -I"$1/include/uapi" -I"$1/include/generated/uapi" \
        -include "$1/include/linux/kconfig.h" -include "$1/include/linux/compiler_types.h" \
        -D__KERNEL__ -DMODULE -DKBUILD_BASENAME='"probe"' -DKBUILD_MODNAME='"probe"' -DKASAN_SHADOW_SCALE_SHIFT=3 \
        -std=gnu89 -O2 -fno-strict-aliasing -fno-common -fshort-wchar -mlittle-endian -mgeneral-regs-only -mabi=lp64 -w -o "$2" "$out/probe.c"
}
# name, offset and size of each member, and the whole; without what only the tool adds
members() { pahole -C "$2" "$1" 2>/dev/null | grep -E '/\* +[0-9]+|/\* size' | sed -E 's/__attribute__\(\([^/]*\)\);?//; s/[[:space:];]+/ /g'; }
compile "$ours" "$out/ours.o"
compile "$theirs" "$out/theirs.o"
bad=0
for one in $all; do
    members "$out/ours.o" "$one" > "$out/$one.ours"
    size=$(sed -nE 's/.*size: ([0-9]+).*/\1/p' "$out/$one.ours" | tail -1)
    [ -n "$size" ] || { echo "$one: NOT FOUND in ours"; bad=1; continue; }
    for other in "$out/theirs.o" "$@"; do
        members "$other" "$one" > "$out/$one.theirs"
        theirs_size=$(sed -nE 's/.*size: ([0-9]+).*/\1/p' "$out/$one.theirs" | tail -1)
        name=$(basename "$other")
        if [ -z "$theirs_size" ]; then
            echo "$one: not in $name"; [ "$other" = "$out/theirs.o" ] && bad=1
        elif cmp -s "$out/$one.ours" "$out/$one.theirs"; then
            echo "$one: $size bytes, $(wc -l < "$out/$one.ours") lines, the same in $name"
        else
            echo "$one: DIFFERENT in $name ($size, $theirs_size bytes)"; bad=1
            diff "$out/$one.ours" "$out/$one.theirs" | head -20
        fi
    done
done
exit $bad
