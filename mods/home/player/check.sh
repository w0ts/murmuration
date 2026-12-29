#!/bin/sh
# What the recordings player needs from the goggles, reading only.   adb shell sh < player/check.sh
# SPDX-License-Identifier: AGPL-3.0-or-later
say() { echo "== $1"; }
run=/data/tinkerglass/run
say "memory (50 MB needed: 10 for the player, 40 stay for the others)"; grep -E 'MemTotal|MemFree|MemAvailable|CmaTotal|CmaFree|SwapFree' /proc/meminfo
say "picture memory, bytes (88 MB needed at 1080 lines: 24 for the player, 64 stay)"; grep 'free size' /sys/kernel/debug/ion/heaps/carveout_heap1
say "the picture's plane is number 4: is it free"; sed -n '/plane 4/,/plane 5/p' /proc/display/plane | head -40
say "who has the screen (no file: nobody)"; ls -l $run/display/ 2>&1; cat $run/display/gui_hide 2>/dev/null
say "who has the decoder, the display, the picture memory"
for p in /proc/[0-9]*; do
    f=$(ls -l "$p/fd" 2>/dev/null | grep -oE '/dev/(vdec0|dji_display|ion0?)$' | sort | uniq -c | tr -s ' \n' ' ')
    [ -z "$f" ] || echo "${p#/proc/} $(cat "$p/comm" 2>/dev/null) $(cat "$p/oom_score_adj" 2>/dev/null):$f"
done
say "DJI's libraries"; ls -l /system/lib64/libduml_hal.so /system/lib64/libduml_vcodec.so /vendor/lib64/libduml_hal.so /vendor/lib64/libduml_vcodec.so 2>/dev/null
say "a DJI aircraft (linked=0 is right)"; cat $run/radio/dji 2>&1
say "recordings, the newest"; ls -lt /mnt/media_rw/sdcard0/DCIM/*/ 2>&1 | head -12
say "a player that was left behind (nothing is right)"; pidof home_player
