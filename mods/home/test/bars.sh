#!/bin/sh
# The bar over a receiver's picture: the units, then the whole of it driven in the simulator.   [ONLY="..."] bars.sh <empty folder>
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
home=$here/..
dev=$here/../../../forks/tinkerglass/device
dir=$1
mkdir -p "$dir/unit"
dir=$(cd "$dir" && pwd)
host="-std=gnu11 -Wall -Wextra -Werror -g -O1 -DTG_HOST -Dst_mtim=st_mtimespec -D_DARWIN_C_SOURCE -fsanitize=address,undefined -fno-sanitize-recover=all"
cc $host -DRADIO_ROOT="\"$dir/unit\"" -DRADIO_HOME_DIR="\"$dir/unit\"" -DRADIO_BOOT_ID="\"$dir/unit/boot\"" -I"$home/radio" -I"$home/ui" -I"$dev/lib/ui" \
    -I"$dev/sdk" -I"$dev/runtime/common" -o "$dir/rec" "$here/rec_test.c" "$home/ui/dvr.c" "$home/ui/arrows.c"
"$dir/rec"
ofdm=$here/../../../forks/open_ofdm
if [ -d "$ofdm" ]; then
    cc $host -I"$home/radio" -I"$home/ui" -I"$ofdm" -o "$dir/look" "$here/look_test.c" "$home/ui/look.c"
    "$dir/look"
else echo "look_test.c: left out, forks/open_ofdm (HDZero) is not here"
fi
cc $host -I"$home/radio" -I"$home/ui" -I"$here/../../../forks/analog" -o "$dir/tone_unit" "$here/tones_test.c" "$home/ui/tones.c"
mkdir -p "$dir/tone"
"$dir/tone_unit" "$dir/tone"
SIM_OUT="$dir/built" sh "$home/sim/run.sh" build

# drive <name> <keys>: over the picture, as on the goggles: Home is hidden until a push
drive() {
    mkdir -p "$dir/$1/root/data/home"
    cp "$dir/built/home" "$dir/$1/home"
    [ -e "$dir/$1/root/data/home/aircraft" ] || printf 'resume=0\n%s\n' "$craft" >"$dir/$1/root/data/home/aircraft"
    HOME_HIDES=1 SIM_OUT="$dir/$1" timeout 90 sh "$home/sim/run.sh" drive "$2,END" >"$dir/$1/log" 2>&1 || { cat "$dir/$1/log"; return 1; }
}
is() { grep -qx "$3" "$dir/$1/root/$2" || { echo "$1: $2 has no line $3:"; cat "$dir/$1/root/$2"; return 1; }; }
isnt() { ! grep -qx "$3" "$dir/$1/root/$2" 2>/dev/null || { echo "$1: $2 has the line $3"; return 1; }; }
conf() { is "$1" "data/tinkerglass/config/$2.conf" "$3"; }
analog='craft=analog|R5|Swift 75'; hdzero='craft=open_ofdm|R1|robin'; fpvos='craft=fpvos|CH 15|Martin'

records() { craft=$analog; drive records OK,WAIT,PUSH_UP,OK,WAIT; is records run/radio/record on=1; is records run/radio/record source=analog; is records run/radio/recording on=1; }
stops_rec() { craft=$analog; drive stops_rec OK,WAIT,PUSH_UP,OK,WAIT,OK,WAIT; is stops_rec run/radio/recording on=0; is stops_rec run/radio/record seq=2; }
auto() {        # "Auto-record", the tile beside Record: it begins at once, for this receiver only
    craft=$analog; drive auto OK,WAIT,PUSH_UP,RIGHT,UP,WAIT; is auto run/radio/recording on=1; is auto run/radio/record seq=1; is auto data/home/aircraft record.analog=video
}
closes() { craft=$analog; drive closes OK,WAIT,PUSH_UP,BACK,PUSH_UP,OK,WAIT; is closes run/radio/recording on=1; is closes run/radio/want source=analog; }      # Back: the picture, not Home
tunes_bar() {      # no other channel with one press while there is a picture
    craft=$analog; drive once_only OK,WAIT,PUSH_RIGHT,DOWN,OK,WAIT; is once_only run/radio/want channel=R5
    drive tunes_bar OK,WAIT,PUSH_RIGHT,DOWN,OK,OK,WAIT; is tunes_bar run/radio/want channel=R6; is tunes_bar run/radio/want up=1; is tunes_bar data/home/aircraft 'craft=analog|R5|Swift 75'
}
band() { craft=$analog; drive band OK,WAIT,PUSH_RIGHT,LEFT,OK,OK,WAIT; is band run/radio/want channel=F5; is band run/radio/want source=analog; is band run/radio/want up=1; }
armed_no() {
    craft=$analog; drive armed_no OK,WAIT,ARM,PUSH_RIGHT,DOWN,OK,OK,WAIT,BACK,PUSH_DOWN,UP,OK,WAIT; is armed_no run/radio/want channel=R5
    isnt armed_no data/tinkerglass/config/analog.conf 'picture_shape=.*'
}
# The scan starts by itself in the open panel: only without a picture, and when Home knows that there was none lately. Back brings the receiver again
scans_bar() {
    export HOME_JUST_ON=1; craft='craft=analog|R1|Swift 75'
    drive scans_bar OK,WAIT,PUSH_RIGHT,WAIT,KEEP; is scans_bar run/radio/want.kept channel=scan; is scans_bar run/radio/want.kept source=analog; [ -s "$dir/scans_bar/root/run/radio/levels" ]
    drive scan_back OK,WAIT,PUSH_RIGHT,WAIT,KEEP,BACK,WAIT; is scan_back run/radio/want.kept channel=scan; is scan_back run/radio/want channel=R1; is scan_back run/radio/want up=1
    craft=$analog; drive scan_not OK,WAIT,PUSH_RIGHT,WAIT; is scan_not run/radio/want channel=R5; is scan_not run/radio/want up=1       # R5 has a picture
}
scan_hdzero() { export HOME_JUST_ON=1; craft=$hdzero; drive scan_hdzero OK,WAIT,PUSH_RIGHT,WAIT,KEEP; is scan_hdzero run/radio/want.kept channel=scan; is scan_hdzero run/radio/want.kept source=open_ofdm; }
sets() {        # at once what does no harm; what takes the picture away only with OK
    craft=$analog; drive sets OK,WAIT,PUSH_DOWN,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,UP; conf sets analog weak_picture=0
    drive sets_not OK,WAIT,PUSH_DOWN,UP,RIGHT,LEFT; isnt sets_not data/tinkerglass/config/analog.conf 'picture_shape=.*'
    drive sets_ok OK,WAIT,PUSH_DOWN,UP,OK; is sets_ok data/tinkerglass/config/analog.conf 'picture_shape=.*'
}
tone="data/analog/picture.conf"
tones() {       # Analog's picture: live, for the camera in use; Reset is only its own
    craft=$analog; drive tones OK,WAIT,PUSH_DOWN,RIGHT,UP,UP,RIGHT,DOWN,RIGHT,UP,RIGHT,RIGHT,UP,LEFT,LEFT,UP,UP,UP; is tones $tone camera=2; is tones $tone '1=2 -1 1'; is tones $tone '2=0 0 3'
    drive tones_reset OK,WAIT,PUSH_DOWN,RIGHT,UP,RIGHT,RIGHT,RIGHT,RIGHT,UP,LEFT,LEFT,UP,RIGHT,OK; is tones_reset $tone '1=1 0 0'; is tones_reset $tone '2=0 0 0'; is tones_reset $tone camera=2
}
looks_own() { craft=$hdzero; drive looks_own OK,WAIT,PUSH_DOWN,RIGHT,UP,UP; conf looks_own open_ofdm look=Custom; is looks_own data/open_ofdm/picture.conf brightness=4; is looks_own data/open_ofdm/picture.conf contrast=100; }
looks_preset() { craft=$hdzero; drive looks_preset OK,WAIT,PUSH_DOWN,UP,RIGHT,RIGHT,UP; conf looks_preset open_ofdm look=Custom; is looks_preset data/open_ofdm/picture.conf contrast=115; is looks_preset data/open_ofdm/picture.conf saturation=135; }      # from Vivid
raven() { craft=$analog; mkdir -p "$dir/raven/root/data/home"; printf 'resume=0\nanalog=raven\n%s\n' "$craft" >"$dir/raven/root/data/home/aircraft"; drive raven OK,WAIT,PUSH_DOWN,UP,WAIT; conf raven twotoz_analog aspect=4:3; }
fpvos_asks() { craft=$fpvos; drive fpvos_asks OK,WAIT,PUSH_DOWN,UP; isnt fpvos_asks data/tinkerglass/config/fpvos.conf 'max_bandwidth=.*'; drive fpvos_sets OK,WAIT,PUSH_DOWN,UP,OK; conf fpvos_sets fpvos 'max_bandwidth=40 MHz'; }
more() { craft=$analog; drive more OK,WAIT,PUSH_DOWN,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,OK,BACK,BACK,PUSH_UP,OK,WAIT; is more run/radio/recording on=1; is more run/radio/want source=analog; }      # its Back is the bar
gone() { craft=$analog; drive gone OK,WAIT,PUSH_UP,LEAVE,WAIT; is gone run/radio/want source=none; }        # it ends under the bar
dies_bar() { craft=$analog; drive dies_bar OK,WAIT,PUSH_UP,CRASH,WAIT,WAIT; is dies_bar run/radio/want source=analog; is dies_bar run/radio/want up=1; }

# Up and Down change places: set in Settings, General, Controls (the first row) with Right and Left, and it counts at once
keep_updown() { mkdir -p "$dir/$1/root/data/tinkerglass/config"; echo "up_down=$2" >"$dir/$1/root/data/tinkerglass/config/home.conf"; }
updown() {
    craft=$analog
    keep_updown ud_picture 'Swapped over the picture'; drive ud_picture OK,WAIT,PUSH_DOWN,OK,WAIT; is ud_picture run/radio/recording on=1
    keep_updown ud_menus 'Swapped in menus'; drive ud_menus OK,WAIT,PUSH_UP,OK,WAIT; is ud_menus run/radio/recording on=1
    keep_updown ud_nonsense 'nonsense'; drive ud_nonsense OK,WAIT,PUSH_UP,OK,WAIT; is ud_nonsense run/radio/recording on=1
    drive ud_set LEFT,UP,UP,RIGHT,DOWN,DOWN,OK,RIGHT; conf ud_set home 'up_down=Swapped in menus'
    drive ud_undo LEFT,UP,UP,RIGHT,DOWN,DOWN,OK,RIGHT,LEFT; conf ud_undo home up_down=Normal
    drive ud_counts LEFT,UP,UP,RIGHT,DOWN,DOWN,OK,RIGHT,UP,DOWN,LEFT; conf ud_counts home up_down=Normal      # Up is down now: to the second row, and Down comes back to this one
}

format() {      # what the user chose before "Both" left the list stays until it is changed
    craft=$hdzero; drive format OK,WAIT,PUSH_UP,RIGHT,RIGHT,UP; conf format open_ofdm 'recording=Lossless (60 fps)'
    mkdir -p "$dir/format_both/root/data/tinkerglass/config"; echo 'recording=Both' >"$dir/format_both/root/data/tinkerglass/config/open_ofdm.conf"
    drive format_both OK,WAIT,PUSH_UP,RIGHT,RIGHT; conf format_both open_ofdm recording=Both
}

tens() { echo "$1,$1,$1,$1,$1,$1,$1,$1,$1,$1"; }
# every value of every setting of the bars, on a tile: none is cut off
fits() {
    k=OK,WAIT,PUSH_DOWN; for i in 1 2 3 4 5 6; do for j in 1 2 3 4; do k=$k,UP; done; k=$k,RIGHT; done
    craft=$fpvos; drive fits_fpvos "$k"; craft=$analog; drive fits_analog OK,WAIT,PUSH_DOWN,UP,UP,UP,UP,RIGHT,$(tens UP),RIGHT,$(tens DOWN),RIGHT,$(tens DOWN),RIGHT,RIGHT,UP,UP,UP,RIGHT,UP
    drive fits_analog2 "OK,WAIT,PUSH_DOWN,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT${k#OK,WAIT,PUSH_DOWN}"
    mkdir -p "$dir/fits_raven/root/data/home"; printf 'resume=0\nanalog=raven\n%s\n' "$craft" >"$dir/fits_raven/root/data/home/aircraft"; drive fits_raven "$k"
    craft=$hdzero; drive fits_hdzero OK,WAIT,PUSH_DOWN,UP,UP,UP,UP,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,UP,UP,UP,RIGHT,UP,UP,UP,RIGHT,UP,RIGHT,UP,RIGHT,UP
    drive fits_dvr OK,WAIT,PUSH_UP,OK,WAIT,RIGHT,UP,RIGHT,UP,UP,UP,UP,BACK,PUSH_RIGHT,UP,UP,UP
}
lefts() {       # Settings from the left, over the picture: every section, and each part's own page
    craft=$analog; drive lefts_rows OK,WAIT,SETTINGS,DOWN,RIGHT,OK,$(tens DOWN),BACK,$(tens DOWN),BACK,DOWN,RIGHT,DOWN,DOWN,DOWN,DOWN,BACK,DOWN,RIGHT,$(tens DOWN),BACK,DOWN,RIGHT,DOWN,DOWN,DOWN,DOWN,BACK,DOWN,RIGHT,$(tens DOWN),BACK,DOWN,DOWN,RIGHT,DOWN,DOWN,DOWN,BACK
    is lefts_rows run/radio/want source=analog; is lefts_rows run/radio/want up=1
    drive lefts_parts OK,WAIT,SETTINGS,DOWN,RIGHT,DOWN,DOWN,OK,$(tens DOWN),BACK,DOWN,OK,$(tens DOWN),BACK,DOWN,OK,$(tens DOWN),BACK,BACK,BACK
    is lefts_parts run/radio/want source=analog; is lefts_parts run/radio/want up=1
}
nothing_cut() { ! grep -h 'bar: cut off' "$dir"/*/log | sort -u | grep .; }

bad=0
all="records stops_rec auto closes tunes_bar band armed_no scans_bar scan_hdzero sets tones looks_own looks_preset raven fpvos_asks more gone dies_bar updown format fits lefts"
n=0
for t in ${ONLY:-$all}; do
    (set +e; (set -e; "$t") >"$dir/$t.said" 2>&1; r=$?; [ "$r" = 0 ] && echo "  $t: ok" || { echo "  $t: FAILED"; sed 's/^/    /' "$dir/$t.said"; echo x >>"$dir/failed"; }) &
    n=$((n + 1))
    [ $((n % ${AT_ONCE:-4})) != 0 ] || wait
done
wait
nothing_cut || echo x >>"$dir/failed"
[ ! -e "$dir/failed" ] || bad=$(wc -l <"$dir/failed" | tr -d ' ')
echo "bars: $bad failed"
[ "$bad" = 0 ]
