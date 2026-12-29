#!/bin/sh
# Settings with parts that are not in the load: they have no rows, and no press sets or opens them. The Sounds page keeps what it shows, and Display what
# Home has itself: background and OSD letters.
#   missing_flow.sh <empty folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dir=$1
mkdir -p "$dir/built" "$dir/list"
cp "$here/../sim/installed/"* "$dir/list/"
grep -Ev '^mod (sounds|realview_wide|qol|backpack|bfconfig|pcdisplay|twotoz_analog) ' "$here/../sim/installed/index" >"$dir/list/index"
SIM_OUT="$dir/built" sh "$here/../sim/run.sh" build

drive() {
    mkdir -p "$dir/$1"; cp "$dir/built/home" "$dir/$1/home"
    SIM_OUT="$dir/$1" timeout 120 sh "$here/../sim/run.sh" drive "$2" >"$dir/$1/log" 2>&1 || { cat "$dir/$1/log"; exit 1; }
    ! grep -E 'runtime error|AddressSanitizer' "$dir/$1/log"
}
# Without a program for the drone Settings has no Drone Setup: two down is Network. OK and Right on every missing row of Network and Display
press=OK,RIGHT,DOWN
(export HOME_INSTALLED="$dir/list"; drive less "LEFT,DOWN,DOWN,OK,DOWN,DOWN,DOWN,$press,BACK,DOWN,DOWN,OK,OK,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,$press,$press,WAIT")
[ -z "$(ls "$dir/less/root/data/tinkerglass/config" 2>/dev/null)" ] || { echo "a missing part was set"; exit 1; }
[ ! -e "$dir/less/root/asked" ] || ! grep -q '^menu ' "$dir/less/root/asked" || { echo "a missing part was opened"; exit 1; }
! grep -qx 'analog=raven' "$dir/less/root/data/home/aircraft" || { echo "Raven was chosen without Raven"; exit 1; }

drive sounds LEFT,UP,UP,OK,DOWN,OK,RIGHT,DOWN,RIGHT,DOWN,OK,DOWN,RIGHT,DOWN,OK,WAIT
for want in sound=Tick volume=60 all=1 'start_sound=Two notes' record_beep=1; do
    grep -qx "$want" "$dir/sounds/root/data/tinkerglass/config/home.conf" || { echo "sounds: not $want"; cat "$dir/sounds/root/data/tinkerglass/config/home.conf"; exit 1; }
done
# Background: Last light, Plain, My picture. Then the fonts: Receivers, OSD, between the size and the receivers
drive letters "LEFT,UP,UP,OK,OK,LEFT,LEFT,BACK,BACK,UP,UP,UP,UP,OK,OK,$(yes DOWN | head -30 | tr '\n' ,)UP,UP,UP,UP,UP,RIGHT,RIGHT,DOWN,LEFT,DOWN,RIGHT,WAIT"
for want in bf_font=clarity inav_font=uploaded goggles_font=inav 'background=My picture'; do
    grep -qx "$want" "$dir/letters/root/data/tinkerglass/config/home.conf" || { echo "letters: not $want"; cat "$dir/letters/root/data/tinkerglass/config/home.conf"; exit 1; }
done
# What was chosen for tinkerglass's own part counts for Home, once: a later choice there does not
kept="$dir/adopts/root/data/tinkerglass/config"
mkdir -p "$kept"; printf 'sound=Off\nvolume=80\nall=1\n' >"$kept/sounds.conf"
printf 'picture=Stars\n' >"$kept/background.conf"; printf 'bf_font=bold\ninav_font=atkinson\n' >"$kept/osd_fonts.conf"
drive adopts WAIT
for want in sound=Off volume=80 all=1 background=Stars bf_font=bold; do grep -qx "$want" "$kept/home.conf" || { echo "adopts: not $want"; exit 1; }; done
! grep -q '^inav_font=' "$kept/home.conf" || { echo "adopts: a choice that Home does not have"; exit 1; }
printf 'sound=Chime\n' >"$kept/sounds.conf"; drive adopts WAIT
grep -qx sound=Off "$kept/home.conf" || { echo "adopts: a second time"; exit 1; }
# The first page with aircraft whose receiver is not in the load, however often it is drawn: the last picture of a short stay and of a long one
mkdir -p "$dir/none"; cp "$here/../sim/installed/"* "$dir/none/"
grep -Ev '^mod ([a-z]+_)?(analog|fpvos)(_[a-z]+)? ' "$here/../sim/installed/index" >"$dir/none/index"
stay() {        # <name> <times right and left>
    mkdir -p "$dir/$1/root/data/tinkerglass/config"; cp "$dir/built/home" "$dir/$1/home"
    echo background=Plain >"$dir/$1/root/data/tinkerglass/config/home.conf"      # no bird flies through the text
    HOME_INSTALLED="$dir/none" TG_UI_DUMP="$dir/$1/last.ppm" SIM_OUT="$dir/$1" timeout 120 sh "$here/../sim/run.sh" keys "$(yes RIGHT,LEFT | head -"$2" | tr '\n' , )RIGHT" >"$dir/$1/log" 2>&1 || { cat "$dir/$1/log"; exit 1; }
    ! grep -E 'runtime error|AddressSanitizer' "$dir/$1/log"
}
stay short 1; stay long 240
python3 - "$dir" <<'PY'
import sys
def words(name):        # the line under the names of the aircraft
    d = open(f"{sys.argv[1]}/{name}/last.ppm", "rb").read()[-1920 * 1080 * 3:]
    return b"".join(d[y * 5760:(y + 1) * 5760] for y in range(412, 460))
short, long = words("short"), words("long")
assert sum(b > 100 for b in short) > 2000, "no text there"
assert short == long, "the text under an aircraft is gone after 480 presses"
PY
# A load without HDZero (os/package/parts.json, HDZERO=1 puts it in): the last receiver and a drone are its own. Nothing starts at power-on nor by a
# press, all pages open, and what is saved stays
mkdir -p "$dir/bare" "$dir/hdzero/root/data/home"; cp "$here/../sim/installed/"* "$dir/bare/"
for f in index menu settings; do grep -Ev 'open_ofdm' "$here/../sim/installed/$f" >"$dir/bare/$f"; done
printf 'resume=1\nlast=open_ofdm|R1|robin\nreceiver=analog|R5|\nreceiver=fpvos|CH 15|\nreceiver=open_ofdm|F4|used\ncraft=open_ofdm|R1|robin\ncraft=analog|R5|quad\n' >"$dir/hdzero/root/data/home/aircraft"
cp "$dir/hdzero/root/data/home/aircraft" "$dir/before"
(export HOME_INSTALLED="$dir/bare" TG_UI_DUMP="$dir/hdzero/last.ppm"; drive hdzero "WAIT,WAIT,OK,WAIT,HOLD@OK,WAIT,LET,DOWN,DOWN,BACK,LEFT,OK,DOWN,OK,DOWN,DOWN,DOWN,OK,BACK,BACK,WAIT")
for line in resume=1 'last=open_ofdm|R1|robin' 'receiver=open_ofdm|F4|used' 'craft=open_ofdm|R1|robin' 'craft=analog|R5|quad'; do grep -qxF "$line" "$dir/hdzero/root/data/home/aircraft" || { echo "hdzero: lost: $line"; cat "$dir/hdzero/root/data/home/aircraft"; exit 1; }; done
! grep -rq 'source=[a-z]' "$dir/hdzero/root/run/radio/want" 2>/dev/null || { echo "hdzero: a receiver was started"; cat "$dir/hdzero/root/run/radio/want"; exit 1; }
# The filter of DJI's list: the first row of DJI, the second one in Receivers. The second and the last one off, the first one off and on again
drive djis LEFT,DOWN,OK,DOWN,OK,OK,OK,LEFT,DOWN,RIGHT,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,OK,WAIT
left=$(sort "$dir/djis/root/data/tinkerglass/config/aircraft_list.conf" | tr '\n' ' ')
[ "$left" = "show_126=0 show_159=0 " ] || [ "$left" = "show_126=0 show_152=1 show_159=0 " ] || { echo "djis: $left"; exit 1; }
echo "missing: 28 checks, 0 failed"
