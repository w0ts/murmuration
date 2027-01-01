#!/bin/sh
# The home screen on the Mac, no goggles needed. The receivers are made up; the switch between them is the real one.
#   sim/run.sh                           a window. RUST: Home, built by cargo for this computer; its player and its receivers are looked for beside it
#   sim/run.sh shots RIGHT,OK,WAIT DIR   press these buttons (WAIT: 3 s, and until a receiver that was asked for is up; CRASH: the receiver dies; ASKS_aircraft, ASKS_pair, ASKS_button: DJI's menus want the radio; DISARM; SETTINGS: Left over DJI's screen; DIE: Home is killed, its number is in <out>/pid; THERE: a file `there` when Home has not ended; LEAVE, TUNE: ended,
#                                        or on another channel, in its own menu; ARM;
#                                        DJI, DJI2, GONE, LOST, LOST2, MUTE: an aircraft on DJI's own link: there, another one, never there, lost, another loss, nobody knows; LOST_ARMED, LOST2_ARMED: it was armed; SILENT: one was linked, and DJI's user interface tells nothing any more; FLY: there and armed; LAND: and disarmed;
#                                        BACK+BACK: at once; HOLD_BACK: down for 2.8 s, or HOME_HOLDS; PUSH_UP, PUSH_DOWN, PUSH_RIGHT: over the picture while Home is hidden, with HOME_HIDES=1; PANEL_left: core.display wants the left panel over a DJI aircraft's picture, with HOME_HIDES=1; COVER, UNCOVER: a picture of another program comes and ends, as AirPlay's; KEEP: what is wanted now, as run/radio/want.kept, for a test; END: comes back if it is hidden, it would wait for ever), one picture per frame in DIR
#   sim/run.sh selftest                  the window itself, without showing one
# HOME_INSTALLED: a folder with another index, menu and settings of what is installed.
# HOME_ODD_CARD=1: recordings that do not play are on the card, too.
# HOME_SHUT_CARD=1: the card is FAT32, which the goggles do not open.
# HOME_NO_HDZERO=1: HDZero's program is missing, which plays the lossless recordings.
# HOME_GIVEN: what Home's part inside DJI's UI says it could do (radio/given.h), lines with \n between; "-": it says nothing.
# HOME_JUST_ON=1: just switched on, no picture so far. Else nobody knows, as this computer has been on for longer.
# HOME_UNHEARD=1: DJI's radio has not yet said itself that nobody is linked.
# HOME_SERVICES: these services and no others, as network,betaflight.   HOME_MORE_SERVICES: this many services more than the usual ones.   HOME_BACKPACK: with ELRS Backpack as a service.   HOME_SHARE: with Sharing; "feed": also of the feed, locked beside Analog.
# HOME_RADIO=1: a radio is paired, and ELRS Backpack is on. RADIO_whoop: it calls that this drone is on (sim/radio.py: whoop, armed, elrs, false, or a name); RADIO_: silent.
# HOME_THEN: with drive, Home starts once more after that, in the same boot, and gets these buttons.
# HOME_BARE=1: nothing is installed and nothing else runs. SIM_OUT: another folder for its files. While it runs: touch <out>/root/crash ends the running receiver.
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
tg=${TG_SRC:-$here/../../forks/tinkerglass}
out=${SIM_OUT:-$here/out/sim}
root=$out/root
mkdir -p "$root/tg/display" "$root/data/tinkerglass/run/display" "$root/tmp" "$root/run"

build() {     # Home itself comes from cargo: another program, or the old one in C, would be tested without a word
    [ -n "${RUST:-}" ] || { echo "sim/run.sh: RUST is not set. RUST=<rust/target/debug/home>, built for this computer" >&2; exit 2; }
    [ -f "$RUST" ] && [ -x "$RUST" ] || { echo "sim/run.sh: RUST is not a program: $RUST" >&2; exit 2; }
    cp "$RUST" "$out/home"
}
example() {     # example <name> <file, or empty> <copy>: the simulator's own programs, rust/app/examples. Else where cargo puts them, beside Home
    from=${2:-$(dirname "${RUST:-.}")/examples/$1}
    [ -f "$from" ] && [ -x "$from" ] || { echo "sim/run.sh: not there: $from. cargo build -p home-app --example $1" >&2; exit 2; }
    cp "$from" "$out/$3"
}
player() { example sim_player "${SIM_PLAYER:-}" player; }
receivers() { example sim_receivers "${SIM_RECEIVERS:-}" receivers; }
window() { cc -O1 -Wall -Wextra $(sdl2-config --cflags) -o "$out/window" "$here/sim/window.c" $(sdl2-config --libs); }

sock=$(mktemp -d /tmp/home-sim.XXXXXX)     # a socket's path may have 100 letters
trap 'rm -rf "$sock"' EXIT
# an aircraft on DJI's own link: dji <linked> [<lost>] [<which one>] [<armed>] [<lost while armed>]; dji -1: no answer any more, beside one that was linked
dji() {
    b=$(cat "$root/boot_id")
    n=$(sed -n 's/^losses=//p' "$root/run/radio/dji" 2>/dev/null) || n=0; [ "${n:-0}" -ge "${2:-0}" ] || n=$2      # it never falls
    printf 'boot=%s\npid=%s\nlinked=%s\narmed=%s\nlost=%s\naloft=%s\nlosses=%s\ntype=152\naircraft=Avata 2\nsignal=3\n' "$b" $$ "$1" "${4:--1}" "${2:-0}" "${5:-0}" "${n:-0}" >"$root/dji.tmp"
    [ "$1" != -1 ] || echo was=1 >>"$root/dji.tmp"
    # DJI's radio itself said that nobody is linked (preload/dji_say.h): only then a receiver starts by itself. HOME_UNHEARD=1: not yet
    [ "$1" != 0 ] || [ -n "${HOME_UNHEARD:-}" ] || echo heard=1 >>"$root/dji.tmp"; cp "$root/dji.tmp" "$root/dji.words"; "$out/receivers" now >>"$root/dji.tmp"; mv "$root/dji.tmp" "$root/run/radio/dji"
    { echo "boot=$b seq=0 source=none"; if [ "$1" = 1 ]; then echo "seen id=${3:-DJI123} channel=- mhz=0 dbm=- age_ms=0 state=busy name="; echo "end=ok listened_ms=0"; else echo "end=nothing listened_ms=0"; fi; } >"$root/dji.tmp"; mv "$root/dji.tmp" "$root/run/radio/seen.dji"
}
# DJI's own menus want the radio (radio/radio_ask.h): asks <aircraft|pair|button>
asks() { n=$(($(cat "$root/asks" 2>/dev/null || echo 0) + 1)); echo $n >"$root/asks"; printf 'boot=%s\npid=%s\nseq=%s\ngo=0\nwhat=%s\n' "$(cat "$root/boot_id")" $$ $n "$1" >"$root/ask.tmp"; mv "$root/ask.tmp" "$root/run/radio/dji_ask"; }
power_on() {    # a new boot id; the aircraft stay
    uuidgen >"$root/boot_id"
    [ -e "$root/data/home/aircraft" ] || { mkdir -p "$root/data/home"; cp "$here/sim/aircraft" "$root/data/home/aircraft"; }
    [ -d "$root/DCIM" ] || {        # a made-up card
        python3 "$here/sim/card.py" "$root/DCIM" ${HOME_ODD_CARD:+odd}
    }
    [ -z "${HOME_SHUT_CARD:-}" ] || {
        mkdir -p "$root/proc" "$root/dev/block"; : >"$root/proc/mounts"
        { head -c 82 /dev/zero; printf 'FAT32   '; head -c 422 /dev/zero; } >"$root/dev/block/mmcblk1p1"
    }
    mkdir -p "$root/blackbox/system"        # the battery, as DJI's log has it
    printf '%s\n' "DUSS7F  : 1,10,real_soc:78,bat_on_charge:0,temperature:250," "rf_temperature_group, 0<-> 480" "fan capture cnt[90] rpm[5400] target[45]" >"$root/blackbox/system/system.log"
    receivers
    player
    mkdir -p "$root/run/radio" "$root/data/open_ofdm"
    [ -z "${HOME_JUST_ON:-}" ] || printf 'boot=%s\n' "$(cat "$root/boot_id")" >"$root/run/radio/picture"
    dji "${HOME_LINKED:-0}"
    "$out/receivers" "$root" "$root/boot_id" &
    receivers=$!
    system=
    trap 'kill $receivers $system 2>/dev/null || :; rm -f "$root/radio.pid"; rm -rf "$sock"' EXIT
    [ -z "${HOME_BARE:-}" ] || return 0     # nothing installed, no core
    # what Home's part inside DJI's UI could do (radio/given.h). HOME_GIVEN: other lines, "-": it is not there
    [ "${HOME_GIVEN:-}" = - ] || printf 'boot=%s\n%b\n' "$(cat "$root/boot_id")" "${HOME_GIVEN:-buzzer=ok}" >"$root/run/radio/given"
    mkdir -p "$root/vendor/tinkerglass/current"
    cp "${HOME_INSTALLED:-$here/sim/installed}"/* "$root/vendor/tinkerglass/current/"
    mkdir -p "$root/vendor/tinkerglass/current/mods/home"; ln -sfn "$here/assets" "$root/vendor/tinkerglass/current/mods/home/assets"
    [ -z "${HOME_RADIO:-}" ] || python3 "$here/sim/radio.py" "$root" ready
    hdzero="$root/vendor/tinkerglass/current/mods/open_ofdm/bin"
    [ -n "${HOME_NO_HDZERO:-}" ] || { mkdir -p "$hdzero" "$root/data/tinkerglass/run/open_ofdm"; cp "$out/player" "$hdzero/open_ofdm_view"; }
    python3 "$here/sim/system.py" "$root" "$sock/core" &
    system=$!
}
# on a busy machine a receiver that was asked for may need longer: at most 10 s more. Then a moment for Home to show it: Back would still cancel the start
settled() { n=0; while [ $n -lt 40 ] && grep -q '^up=0' "$root/run/radio/want" 2>/dev/null && ! grep -q '^source=none' "$root/run/radio/want"; do sleep 0.25; n=$((n + 1)); done; sleep 0.4; }
visible() { [ -L "$root/data/tinkerglass/run/display/popup" ] || [ -e "$root/data/tinkerglass/run/display/popup" ]; }       # Home has a page open: a link into the memory, which leads nowhere here
press() { sleep 1; for k in $(echo "$1" | tr , ' '); do if [ "$k" = WAIT ]; then sleep 3; settled; elif [ "$k" = STILL ]; then sleep 0.5; elif [ "$k" = CRASH ]; then touch "$root/crash"; sleep 1; elif [ "${k#RADIO_}" != "$k" ]; then rm -f "$root/radio.pid"; [ "$k" = RADIO_ ] || python3 "$here/sim/radio.py" "$root" call "${k#RADIO_}" </dev/null >/dev/null & sleep 1.6; elif [ "$k" = LEAVE ]; then touch "$root/leave"; sleep 1; elif [ "$k" = TUNE ]; then touch "$root/tune"; sleep 2; elif [ "$k" = DJI ]; then dji 1; sleep 2; elif [ "$k" = DJI2 ]; then dji 1 0 DJI456; sleep 2; elif [ "$k" = GONE ]; then dji 0; sleep 2; elif [ "$k" = LOST2 ]; then dji 0 2; sleep 2; elif [ "$k" = LOST ]; then dji 0 1; sleep 2; elif [ "$k" = SILENT ]; then dji -1 1; sleep 2; elif [ "$k" = LOST_ARMED ]; then dji 0 1 "" "" 1; sleep 2; elif [ "$k" = LOST2_ARMED ]; then dji 0 2 "" "" 2; sleep 2; elif [ "$k" = MUTE ]; then rm -f "$root/dji.words"; sleep 0.2; rm -f "$root/run/radio/dji"; sleep 2; elif [ "${k#PUSH_}" != "$k" ]; then echo "${k#PUSH_}" >"$root/press.new"; mv "$root/press.new" "$root/press"; n=0; while [ $n -lt 40 ] && ! visible; do sleep 0.1; n=$((n + 1)); done; sleep 0.7; elif [ "${k#PANEL_}" != "$k" ]; then n=$(($(cat "$root/panels" 2>/dev/null || echo 0) + 1)); echo $n >"$root/panels"; printf "seq=%s\nside=%s\nuntil=9999999999999\n" $n "${k#PANEL_}" >"$root/tmp/panel.new"; mv "$root/tmp/panel.new" "$root/tmp/tinkerglass-panel"; printf "boot=%s\nsource=dji\non=0\nsince=0\n" "$(cat "$root/boot_id")" >"$root/run/radio/recording"; sleep 0.7; elif [ "$k" = HOLD_BACK ]; then touch "$root/back_down"; visible || "$out/home" </dev/null; sleep "${HOME_HOLDS:-2.8}"; rm "$root/back_down"; sleep 0.4; elif [ "$k" = SHOW ]; then "$out/home" </dev/null; sleep 0.2; elif [ "$k" = KEEP ]; then cp "$root/run/radio/want" "$root/run/radio/want.kept"; elif [ "$k" = COVER ]; then touch "$root/cover"; python3 "$here/sim/cover.py" "$root" </dev/null >/dev/null & sleep 1.5; elif [ "$k" = UNCOVER ]; then rm -f "$root/cover"; sleep 2; elif [ "$k" = END ]; then visible || { "$out/home" </dev/null; sleep 0.2; }; elif [ "$k" = HIDDEN ]; then ! visible || touch "$root/visible"; elif [ "$k" = FLY ]; then echo 1 >"$root/run/radio/flying"; dji 1 0 DJI123 1; sleep 2; elif [ "$k" = LAND ]; then rm -f "$root/run/radio/flying"; dji 1 0 DJI123 0; sleep 2; elif [ "${k#ASKS_}" != "$k" ]; then asks "${k#ASKS_}"; sleep 0.4; elif [ "$k" = DISARM ]; then rm -f "$root/data/analog/flying"; elif [ "$k" = SETTINGS ]; then "$out/home" --settings </dev/null; sleep 0.5; elif [ "$k" = DJI_UI ]; then touch "$root/crash"; kill -9 "$(cat "$out/pid")"; sleep 1; elif [ "$k" = DIE ]; then kill -9 "$(cat "$out/pid")"; sleep 1; elif [ "$k" = THERE ]; then [ -e "$out/ended" ] || touch "$root/there"; elif [ "$k" = ARM ]; then touch "$root/data/analog/flying"; else echo "$k" | tr + "\n"; sleep 0.25; fi; done; }
# after the last button it is told to stop, as the system does it. Hidden, it does not hear that and ends at once: 143
driven() {
    code=0
    { press "$1"; kill "$(cat "$root/home.pid")"; } | TG_UI_KEYS=- sh -c 'echo $$ >"$1"; exec "$2"' - "$root/home.pid" "$out/home" || code=$?
    [ "$code" = 0 ] || [ "$code" = 143 ]
}

export TG_ROOT="$root" TG_RUN_ROOT="$root/tg" TG_UI_FONTS="$tg/device/lib/ui/font" HOME_ROOT="$root" HOME_BOOT="$root/boot_id" HOME_CARD="$root/${HOME_SHUT_CARD:+shut/}DCIM" HOME_PLAYER="$out/player" HOME_CORE="$sock/core"
build_cmd="SIM_OUT='$out' TG_SRC='$tg' sh '$here/sim/run.sh' build"
case ${1:-window} in
build) build ;;
window) window; power_on; "$out/window" "$out" "$here/ui" "$build_cmd" ;;
selftest) window; power_on; SDL_VIDEODRIVER=dummy "$out/window" "$out" "$here/ui" "$build_cmd" --selftest "$out/selftest.ppm" ;;
shots)
    [ -x "$out/home" ] || build; power_on; mkdir -p "$3"
    export TG_UI_DUMP="$3/%03d.ppm"
    driven "$2"
    for f in "$3"/*.ppm; do sips -s format png "$f" --out "${f%.ppm}.png" >/dev/null; rm "$f"; done ;;
drive)   # as shots, without pictures
    [ -x "$out/home" ] || build
    power_on; driven "$2"
    [ -z "${HOME_THEN:-}" ] || driven "$HOME_THEN" ;;
keys)    # as shots, without pictures; the keys as they are, at once
    [ -x "$out/home" ] || build
    power_on; TG_UI_KEYS=$2 "$out/home" ;;
*) sed -n '2,8p' "$0"; exit 2 ;;
esac
