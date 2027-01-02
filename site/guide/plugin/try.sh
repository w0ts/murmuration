#!/bin/sh
# Tries a plugin without goggles. This script plays tinkerglass and Home: it loads the plugin, changes its settings, and looks at what comes.
#   sh site/guide/plugin/try.sh [folder]      macOS or Linux, with a C compiler and Python 3. All its files are in out/plugin
# The folder has a mod.json, and the C files that it names. Without one: the example beside this script.
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
top=$(cd "$here/../../.." && pwd)
code=$(cd "${1:-$here}" && pwd)
tg=$top/forks/tinkerglass/device
out=$top/out/plugin
root=$out/root
home=$root/data/tinkerglass

bad() { echo "WRONG: $1" >&2; exit 1; }
ok() { echo "ok     $1"; }

rm -rf "$out"
mkdir -p "$home/run/radio" "$home/config"
about=$(python3 -B "$here/about.py" "$code/mod.json" "$home/run/modules.settings") || exit 1
ok "mod.json"
# shellcheck disable=SC2086
set -- $about
me=$1; switch=$2; shift 2
mkdir -p "$home/run/$me" "$home/data/$me"
status=$home/run/$me/status

mac=
[ "$(uname)" != Darwin ] || mac="-Dst_mtim=st_mtimespec -D_DARWIN_C_SOURCE"
# shellcheck disable=SC2086
(cd "$code" && cc -std=gnu11 -D_GNU_SOURCE $mac -fvisibility=hidden -fPIC -shared -Wall -Wextra -Werror -I. -I"$tg/sdk" -I"$top/forks/analog" \
    -DRADIO_BOOT_ID="\"$root/boot_id\"" -DLOOK_MS=300 -DMADE_UP_MB="\"$root/free\"" -o "$out/plugin.so" "$@" -lpthread)
# shellcheck disable=SC2086
cc -std=gnu11 -D_GNU_SOURCE $mac -DTG_HOST -Wall -Wextra -Wno-format-truncation -I"$tg/sdk" -I"$tg/runtime/common" \
    -o "$out/play" "$here/play.c" "$tg/runtime/common/tgc.c" -ldl -lpthread
ok "it builds"

echo made-up-start >"$root/boot_id"
echo 12345 >"$root/free"
settings() {    # settings <key=value...>: written beside it, then renamed
    printf '%s\n' "$@" >"$home/config/new"
    mv "$home/config/new" "$home/config/$me.conf"
}
want() {        # want <receiver, or none>: as Home
    printf 'boot=made-up-start\nseq=1\nsource=%s\nup=1\nchannel=CH 1\nmhz=5745\n' "$1" >"$root/want"
    mv "$root/want" "$home/run/radio/want"
}
play=
trap '[ -z "$play" ] || kill "$play" 2>/dev/null || :' EXIT
begin() {
    TG_ROOT=$root "$out/play" "$out/plugin.so" "$me" >"$out/log" 2>&1 &
    play=$!
    comes "$1" grep -qx loaded "$out/log"
}
end() { kill "$play"; wait "$play" 2>/dev/null || :; play=; }
threads() {
    if [ -d "/proc/$play/task" ]; then set -- "/proc/$play/task/"*; echo $#; else ps -M "$play" | tail -n +2 | wc -l; fi
}
files() { (cd "$home" && find . -type f ! -path ./run/radio/want ! -path "./config/$me.conf" | sort); }
comes() {       # comes <what it is> <command...>: within 5 s
    what=$1; shift
    i=0
    while [ $i -lt 50 ]; do
        if "$@"; then ok "$what"; return; fi
        kill -0 "$play" 2>/dev/null || { cat "$out/log" >&2; bad "$what: the plugin's process has ended"; }
        sleep 0.1; i=$((i + 1))
    done
    bad "$what: not in time. Look into out/plugin/log and out/plugin/root"
}
says() { grep -qx "$1" "$status" 2>/dev/null; }
is_on() { grep -q '^value=.' "$status" 2>/dev/null; }
is_off() { [ ! -e "$status" ] && [ "$(threads)" -eq 1 ] && [ "$(files)" = "$before" ]; }

# for every plugin
before=$(files)
settings "$switch=0"
begin "switched off: it loads"
sleep 1
is_off || bad "switched off, and it has a thread, a status or another file"
ok "switched off: no thread and no file"
settings "$switch=1"
comes "switched on while it runs: status" is_on
grep -q '^pid=' "$status" || bad "the status does not begin with tg_status_self()"
[ "$(wc -c <"$status")" -le 2000 ] || bad "the status is longer than 2000 bytes"
was=$(ls -i "$status"); sleep 2
[ "$(ls -i "$status")" = "$was" ] || bad "the status is written again, and nothing is new"
ok "nothing new: the status is not written again"
settings "$switch=0"
comes "switched off while it runs: nothing is left" is_off
for _ in 1 2 3 4 5; do settings "$switch=1"; sleep 0.15; settings "$switch=0"; sleep 0.15; done
comes "on and off, quickly: nothing is left" is_off
settings "$switch=1"
comes "on once more" is_on
end             # without a goodbye, as in a crash
settings "$switch=0"
begin "after a crash, switched off: it loads"
comes "what the crash left is gone" is_off
end
settings "$switch=1"
begin "on at the start of the goggles: it loads"
comes "and has a status" is_on

# for the example, and copies of it with the same settings
if grep -q "^enum	$me	warn	" "$home/run/modules.settings"; then
    comes "free space" says "value=12.3 GB free"
    says "tone=green" || bad "the line is not green"
    echo 1500 >"$root/free"
    comes "less free space" says "value=1.5 GB free"
    says "tone=green" || bad "it warns too early"
    settings "$switch=1" "warn=2 GB"
    comes "another choice counts at once: amber" says "tone=amber"
    settings "$switch=1" "warn=7 TB"
    comes "a choice that is none: the default" says "tone=green"
    want somebody
    comes "a receiver runs: it waits" says "detail=Receiver on"
    want none
    comes "the receiver is off: it goes on" says "value=1.5 GB free"
    rm "$root/free"
    comes "the storage cannot be read: it says so" says "value=Storage not readable"
fi
settings "$switch=0"
comes "off at the end: nothing is left" is_off
end
echo "All right."
