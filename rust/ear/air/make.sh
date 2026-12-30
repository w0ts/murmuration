#!/bin/sh
# The fpvOS samples for the tables: make.sh <fpvos source> <out dir>
set -eu
S=$1; O=$2; H=$(cd "$(dirname "$0")" && pwd); mkdir -p "$O"
cc -std=c11 -O2 -Wall -I"$S/include" -I"$S/gen" -DFPVOS_BURST_LIB "$S/service/ar8030_burst.c" "$S/service/ar8030_rx_wide.c" \
  "$S/service/ar8030_dsp_rx.c" "$S/service/ar8030_ldpc.c" "$S/test/ar8030_burst_test.c" "$H/fpvos_air.c" -lm -o "$O/fpvos_air"
for k in "5 -1 0 idle" "5 6 1 5" "20 6 1 20" "40 6 1 40" "2 -1 0 pairing"; do
  set -- $k
  "$O/fpvos_air" "$1" "$2" "$3" 14 "$O/$4.f32" > "$O/$4.rate"
done
ls -l "$O"
