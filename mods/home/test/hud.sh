#!/bin/sh
# Linux: home_hud built with the flags of the goggles' build and with checks, its test, and what it costs here.   hud.sh [folder for pictures]
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
home=$(cd "$(dirname "$0")/.." && pwd); tg=${TG_SRC:-$home/../../forks/tinkerglass}; out=$(mktemp -d); trap 'rm -rf "$out"' EXIT
make() { o=$1; shift; ${CC:-gcc} -std=gnu11 -D_GNU_SOURCE -Wall -Wextra -ffunction-sections -fdata-sections -I"$home/hud/authors" -I"$home/hud" -I"$tg/device/sdk" "$@" "$home/hud/home_hud.c" -o "$out/$o" -Wl,--gc-sections -lm; }
# the authors' files are theirs but for the hook
mkdir "$out/a"; cp "$home"/hud/authors/*.[ch] "$out/a/"
[ "$(cd "$out/a" && patch -s -R -p0 <"$home/hud/authors/hook.patch" && cat fpvos_ui_hud.c fpvos_ui_hud.h | cksum)" = "2553314477 127320" ] || { echo "the authors' files are not v0.2.0-beta.1 with the hook" >&2; exit 1; }
make hud -O2
${CC:-gcc} -std=gnu11 -g -O1 -Wall -Wextra -fsanitize=address,undefined -fno-sanitize-recover=undefined -I"$home/hud" "$home/test/hud_gz.c" -o "$out/gz"
python3 "$home/test/hud_gz.py" "$out/gz" "$home/assets"
make checked -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=undefined
make top -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=undefined -DHUD_WARN_TOP=1; export HUD_TOP="$out/top"
python3 "$home/test/hud_test.py" "$out/checked" "$home/assets"
python3 "$home/test/hud_test.py" "$out/hud" "$home/assets" "$@"
python3 "$home/test/hud_cost.py" "$out/hud" "$home/assets"
