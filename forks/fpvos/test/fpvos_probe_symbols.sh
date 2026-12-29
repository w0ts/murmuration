#!/bin/sh
# The listener must not be able to transmit: its object may name only these functions of the radio.
#   CC=... NM=... fpvos_probe_symbols.sh <folder for the object> <more -I ...>
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
out=$1
shift
${CC:-cc} -std=gnu11 -O2 -I"$here/include" -I"$here/gen" "$@" -c "$here/service/fpvos_probe.c" -o "$out/fpvos_probe.o"
uses=$(${NM:-nm} -u "$out/fpvos_probe.o" | awk '{ print $NF }' | sed 's/^_*//' | grep -E '^(s2_|ar8030_|fpvos_|open8030_)' | sort)
may=$(printf '%s\n' fpvos_dsp_image_load fpvos_load_ap_image fpvos_load_l1c_image fpvos_look_answer fpvos_look_refused fpvos_radio_load fpvos_radio_stock \
    fpvos_radio_taken fpvos_rx_create fpvos_rx_host_ns fpvos_rx_push_slot_at open8030_ap_ext_allows_peer open8030_parse_ap_ext open8030_parse_ap_full \
    s2_bridge_stream_fiq_cb s2_bridge_tune_5g s2_fiq_slot_copy | sort)
for f in $uses; do echo "$may" | grep -qx "$f" || { echo "the listener uses $f"; exit 1; }; done
echo "$uses" | grep -qx s2_bridge_stream_fiq_cb || { echo "nothing was checked"; exit 1; }
echo "fpvos_probe_symbols: OK"
