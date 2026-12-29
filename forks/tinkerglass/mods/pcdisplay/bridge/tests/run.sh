#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Host tests of the bridge (x86-64 Linux, gcc): unit tests that include the sources they test,
# and protocol tests against the host bridge with the null decoder. No goggles needed.
#
#   tests/run.sh [OUTDIR]       (default: a temp dir)
set -e
HERE="$(cd "$(dirname "$0")" && pwd)"
SRC="$HERE/.."
ROOT="$SRC/../../.."
OUT="${1:-$(mktemp -d)}"
mkdir -p "$OUT"
export TG_RUN_DIR="$OUT/run"
mkdir -p "$TG_RUN_DIR"
CC="${HOST_CC:-gcc}"
INC="-I$SRC -I$SRC/gen -I$ROOT/device/lib/nanopb -I$ROOT/device/sdk"
CF="-std=gnu11 -Wall -Wextra -Wno-unused-parameter -pthread -g"
PB="$SRC/gen/eyepiece-rpc.pb.c $ROOT/device/lib/nanopb/pb_common.c $ROOT/device/lib/nanopb/pb_encode.c $ROOT/device/lib/nanopb/pb_decode.c"

# unit tests: each includes the source under test
for t in overlay_pool dispout_argb dispout_ownership; do
  $CC $CF $INC "$HERE/${t}_test.c" $PB -ldl -lm -o "$OUT/$t-test"
  "$OUT/$t-test"
done
$CC $CF $INC "$HERE/packed_alpha_test.c" "$SRC/yuv2bgra.c" $PB -o "$OUT/color-test"
"$OUT/color-test"

$CC $CF $INC "$HERE/wire_test.c" "$SRC/wire.c" $PB -o "$OUT/wire-test"
"$OUT/wire-test"

$CC $CF $INC "$HERE/arhome_guard_test.c" -o "$OUT/arhome-guard-test"
"$OUT/arhome-guard-test"

# as in an installed version: the services' program is a neighbour
V="$OUT/version/mods"
mkdir -p "$V/pcdisplay/bin" "$V/screencast/bin"
for alone in "" -DPCDISPLAY_ALONE; do
  printf '#!/bin/sh\necho "$TG_PAIR $*" >&2\nexit "$ANSWER"\n' > "$V/screencast/bin/tinkerglass_plugins"
  chmod +x "$V/screencast/bin/tinkerglass_plugins"
  $CC $CF $INC $alone "$HERE/owner_test.c" -o "$V/pcdisplay/bin/owner-test"
  "$V/pcdisplay/bin/owner-test" "$OUT/owner.lock" "$OUT/ask.log" "$V/screencast/bin/tinkerglass_plugins"
done

# protocol tests against the host bridge, as the service starts it; without it there is no bridge
bash "$SRC/build.sh" "$OUT" >/dev/null
if "$OUT/pcdisplay_bridge_host" -N -H -1 -p 0 >/dev/null 2>&1; then echo "the bridge ran without the service" >&2; exit 1; fi
export TG_OWNER=test
$CC $CF $INC "$HERE/reconfig_protocol_test.c" $PB -o "$OUT/reconfig-test"
$CC $CF $INC "$HERE/stream_protocol_test.c" $PB -o "$OUT/stream-test"
for test in reconfig before-configure wrong-codec; do
  "$OUT/pcdisplay_bridge_host" -N -H -1 -p 0 >"$OUT/bridge.log" 2>&1 &
  pid=$!
  trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true' EXIT
  for _ in $(seq 100); do
    grep -q 'listening on' "$OUT/bridge.log" && break
    kill -0 "$pid"
    sleep 0.1
  done
  grep -q 'listening on' "$OUT/bridge.log" || { cat "$OUT/bridge.log"; exit 1; }
  port="$(sed -n 's/.*listening on [0-9.]*:\([0-9]*\).*/\1/p' "$OUT/bridge.log")"   # -p 0: the kernel's pick
  # serving: its pid in the run dir's ready marker (core.link's Launch waits for it)
  [ "$(cat "$TG_RUN_DIR/ready" 2>/dev/null)" = "$pid" ] || { echo "no ready marker with pid $pid" >&2; exit 1; }
  if [ "$test" = reconfig ]; then "$OUT/reconfig-test" "$port"; else "$OUT/stream-test" "$port" "$test"; fi
  wait "$pid"
  [ ! -e "$TG_RUN_DIR/ready" ] || { echo "ready marker left after exit" >&2; exit 1; }
  trap - EXIT
done

# options of removed experiments stay rejected (a typo must not start a bridge)
for option in -E -D -P -a -T -t -f -B -R -M -Q -U; do
  if "$OUT/pcdisplay_bridge_host" "$option" >/dev/null 2>&1; then
    echo "removed bridge option accepted: $option" >&2
    exit 1
  fi
done
echo "bridge tests passed"
