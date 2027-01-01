#!/bin/sh
# The bar over a receiver's picture, driven in the simulator. Its units: rust/home.   [ONLY="..."] bars.sh <empty folder>
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
home=$here/..
dir=$1
mkdir -p "$dir"
dir=$(cd "$dir" && pwd)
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
# No scan starts by itself in the open panel, with a picture or without one: the receiver keeps the radio.
scans_bar() {
    export HOME_JUST_ON=1; craft='craft=analog|R1|Swift 75'
    drive scans_bar OK,WAIT,PUSH_RIGHT,WAIT,KEEP; is scans_bar run/radio/want.kept channel=R1; is scans_bar run/radio/want.kept source=analog; [ ! -s "$dir/scans_bar/root/run/radio/levels" ]
    craft=$analog; drive scan_not OK,WAIT,PUSH_RIGHT,WAIT; is scan_not run/radio/want channel=R5; is scan_not run/radio/want up=1       # R5 has a picture
}
scan_hdzero() { export HOME_JUST_ON=1; craft=$hdzero; drive scan_hdzero OK,WAIT,PUSH_RIGHT,WAIT,KEEP; isnt scan_hdzero run/radio/want.kept channel=scan; is scan_hdzero run/radio/want.kept source=open_ofdm; }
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
# The session has the bandwidth, and here there is none: fpvOS off, nothing to choose and nothing kept
fpvos_asks() { craft=$fpvos; drive fpvos_asks OK,WAIT,PUSH_DOWN,UP,OK,WAIT; isnt fpvos_asks data/tinkerglass/config/fpvos.conf 'max_bandwidth=.*'; isnt fpvos_asks data/tinkerglass/config/fpvos.conf 'air_power=.*'; }
advanced() {    # the filters behind one tile, at once; Back is the tile that opened them, and its Back the picture
    n=RIGHT,RIGHT,RIGHT; craft=$analog; drive advanced OK,WAIT,PUSH_DOWN,$n,$n,$n,OK,UP,RIGHT,UP,UP,RIGHT,DOWN,DOWN,RIGHT,UP,BACK,OK,DOWN,DOWN,DOWN,BACK,BACK,PUSH_UP,OK,WAIT
    for line in temporal_filter=0 noise_level=Low sharpness=4 grain_filter=1 grain_level=Medium cross_colour=1; do conf advanced analog $line; done
    is advanced run/radio/recording on=1
}
more() { craft=$analog; drive more OK,WAIT,PUSH_DOWN,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,OK,BACK,BACK,PUSH_UP,OK,WAIT; is more run/radio/recording on=1; is more run/radio/want source=analog; }      # its Back is the bar
gone() { craft=$analog; drive gone OK,WAIT,PUSH_UP,LEAVE,WAIT; is gone run/radio/want source=none; }        # it ends under the bar
dies_bar() { craft=$analog; drive dies_bar OK,WAIT,PUSH_UP,CRASH,WAIT,WAIT; is dies_bar run/radio/want source=analog; is dies_bar run/radio/want up=1; }

# an older version could swap Up and Down: what it kept does nothing, over the picture and in menus
updown() {
    craft=$analog; mkdir -p "$dir/updown/root/data/tinkerglass/config"; echo 'up_down=Swapped everywhere' >"$dir/updown/root/data/tinkerglass/config/home.conf"
    drive updown OK,WAIT,PUSH_UP,OK,WAIT; is updown run/radio/recording on=1
}

format() {      # what the user chose before "Both" left the list stays until it is changed
    craft=$hdzero; drive format OK,WAIT,PUSH_UP,RIGHT,RIGHT,UP; conf format open_ofdm 'recording=Lossless (60 fps)'
    mkdir -p "$dir/format_both/root/data/tinkerglass/config"; echo 'recording=Both' >"$dir/format_both/root/data/tinkerglass/config/open_ofdm.conf"
    drive format_both OK,WAIT,PUSH_UP,RIGHT,RIGHT; conf format_both open_ofdm recording=Both
}

tens() { echo "$1,$1,$1,$1,$1,$1,$1,$1,$1,$1"; }
# every value of every setting of the bars, on a tile: none is cut off
fits() {
    n=RIGHT,RIGHT,RIGHT
    k=OK,WAIT,PUSH_DOWN; for i in 1 2 3 4 5 6; do for j in 1 2 3 4; do k=$k,UP; done; k=$k,RIGHT; done
    craft=$fpvos; drive fits_fpvos "$k"; craft=$analog; drive fits_analog OK,WAIT,PUSH_DOWN,UP,UP,UP,UP,RIGHT,$(tens UP),RIGHT,$(tens DOWN),RIGHT,$(tens DOWN),RIGHT,RIGHT,UP,UP,UP,RIGHT,UP
    drive fits_analog2 "OK,WAIT,PUSH_DOWN,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT,RIGHT${k#OK,WAIT,PUSH_DOWN}"
    drive fits_advanced OK,WAIT,PUSH_DOWN,$n,$n,$n,OK,UP,UP,UP,RIGHT,UP,UP,RIGHT,UP,UP,UP,RIGHT,UP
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
all="records stops_rec auto closes tunes_bar band armed_no scans_bar scan_hdzero sets tones looks_own looks_preset fpvos_asks advanced more gone dies_bar updown format fits lefts"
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
