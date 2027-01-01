#!/bin/sh
# Recordings: what is read of the files, then playing, deleting and sharing them in the simulator.   [ONLY="..."] play.sh <empty folder>
# The simulator's player writes what it was asked for to <case>/root/played.      SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
home=$here/..
mkdir -p "$1"
dir=$(cd "$1" && pwd)
export HOME_ODD_CARD=1
python3 "$home/sim/card.py" "$dir/card" odd
reads() {       # <file> <what its index says>
    said=$("${SIM_PLAYER:-$(dirname "$RUST")/examples/sim_player}" --about "$dir/$1"); [ "$said" = "$2" ] || { echo "$1: $said, not $2"; exit 1; }
}
reads card/100MEDIA/DJI_0107.MOV 'Good 1920x1080 60 fps 520000 ms H.264'
reads card/100MEDIA/DJI_0098.MP4 'Large 3840x2160 60 fps 95000 ms H.265'
reads card/100MEDIA/DJI_0099.MOV 'Broken 0x0 0 fps 0 ms '
reads card/100MEDIA/none.MOV 'Broken 0x0 0 fps 0 ms '
reads OpenOFDM/OFDM_0001.cells 'Good 960x720 60 fps 19983 ms lossless'
reads OpenOFDM/OFDM_0002.cells 'Good 960x720 60 fps 29983 ms lossless'       # in three files
SIM_OUT="$dir/built" sh "$home/sim/run.sh" build

drive() {       # <name> <keys>
    mkdir -p "$dir/$1/root"
    cp "$dir/built/home" "$dir/$1/home"
    PLAYER_LOG="$dir/$1/root/played" SIM_OUT="$dir/$1" timeout 90 sh "$home/sim/run.sh" drive "$2" >"$dir/$1/log" 2>&1 || { cat "$dir/$1/log"; return 1; }
}
played() { grep -q "$2" "$dir/$1/root/played" || { echo "$1: not asked for: $2"; cat "$dir/$1/root/played"; return 1; }; }
hasnt() { ! grep -q "$3" "$dir/$1/root/$2" 2>/dev/null || { echo "$1: $2 has: $3"; return 1; }; }       # a plain "! grep" does not end a case
not_played() { [ ! -e "$dir/$1/root/played" ] || { echo "$1: it was played"; cat "$dir/$1/root/played"; return 1; }; }
there() { [ -e "$dir/$1/root/DCIM/100MEDIA/$2" ] || { echo "$1: $2 is gone"; return 1; }; }
gone() { [ ! -e "$dir/$1/root/DCIM/100MEDIA/$2" ] || { echo "$1: $2 is still there"; return 1; }; }
first=DOWN,DOWN; all=DOWN,DOWN,RIGHT,RIGHT,RIGHT,OK
# The Home in Rust: the last seconds from the end backwards; a lossless one has a row more before Delete, "without on-screen data";
# the open list starts a program, for the small pictures, and is a grid: Right is the next one, a held press opens its page
if [ -n "${RUST:-}" ]; then last='520000 -25' del=DOWN,DOWN,DOWN none=1 next=RIGHT more=HOLD@OK,WAIT,LET; else last=505000 del=DOWN,DOWN none=0 next=DOWN more=RIGHT; fi

plays() { drive plays $first,OK,WAIT,OK,OK,RIGHT,BACK; hasnt plays played 'no screen'; played plays 'open DJI_0107.MOV 0'; played plays '^pause'; played plays '^go'; played plays '^seek 1[2-9]'; played plays '^closed'; }
last_seconds() { drive last_seconds $first,LEFT,OK,WAIT,BACK; played last_seconds "open DJI_0107.MOV $last"; }
others() { drive others $first,OK,WAIT,UP,DOWN,WAIT,BACK; played others 'open DJI_0106.MOV 0'; }
skips() { drive skips $all,$next,$next,$next,$next,$next,$next,OK,WAIT,DOWN,WAIT,BACK; played skips 'open DJI_0101.MOV'; hasnt skips played DJI_00; }      # those that do not play
broken() { drive broken $all,$next,$next,$next,$next,$next,$next,$next,OK,WAIT,$next,OK,WAIT; not_played broken; }
deletes() { drive deletes $all,$next,$more,DOWN,DOWN,OK,DOWN,STILL,OK; gone deletes DJI_0106.MOV; for i in 1 2 3 4 5 7; do there deletes DJI_010$i.MOV; done; }
with_sound() {  # an analog recording: its sound goes too, no other
    drive with_sound LEFT; d=$dir/with_sound/root/DCIM/100MEDIA; echo x >"$d/DJI_0106.WAV"; echo x >"$d/DJI_0105.WAV"
    drive with_sound $all,$next,$more,DOWN,DOWN,OK,DOWN,STILL,OK; gone with_sound DJI_0106.MOV; gone with_sound DJI_0106.WAV; there with_sound DJI_0105.WAV
}
covered() { drive covered COVER,SHOW,$first,OK,WAIT,UNCOVER; not_played covered; }        # AirPlay has the screen
keeps() { drive keeps $all,$next,$more,DOWN,DOWN,OK,OK,DOWN,OK,BACK,BACK; there keeps DJI_0106.MOV; }
recording() {   # a file that still grows
    drive recording LEFT; touch "$dir/recording/root/DCIM/100MEDIA/DJI_0107.MOV"
    drive recording $all,$more,DOWN,DOWN,OK,DOWN,STILL,OK; there recording DJI_0107.MOV
}
shares() { drive shares $all,$more,DOWN,OK,WAIT; grep -q "^core on.airdrop" "$dir/shares/root/asked"; }
share_made() {  # the video that was made of a lossless one, now the newest; the lossless ones have no such row: Delete is there
    drive share_made LEFT; o=$dir/share_made/root/OpenOFDM; echo x >"$o/OFDM_0002.mp4"
    drive share_made $all,$more,DOWN,OK,WAIT; grep -q "^core on.airdrop" "$dir/share_made/root/asked"
}
share_not() { drive share_not $lossless,$more,$del,OK,OK,WAIT; hasnt share_not asked '^core on.airdrop'; beside share_not OFDM_0002.cells; }
linked() { HOME_LINKED=1 drive linked $first,OK,WAIT; not_played linked; }
comes() { drive comes $first,OK,WAIT,DJI,WAIT; played comes '^closed'; }                      # a DJI aircraft is switched on: its picture comes
unknown() { drive unknown SILENT,$first,OK,WAIT,OK,WAIT; not_played unknown; }                   # Cancel is in focus
unknown_yes() { drive unknown_yes SILENT,$first,OK,RIGHT,OK,WAIT,BACK; played unknown_yes 'open DJI_0107'; }
no_word() { drive no_word MUTE,$first,OK,WAIT,OK,WAIT; not_played no_word; }       # none at all since power-on: asked, Cancel is in focus
no_word_yes() { drive no_word_yes MUTE,$first,OK,RIGHT,OK,WAIT,BACK,OK,WAIT,BACK; played no_word_yes '^open DJI_0107' && [ "$(grep -c '^open' "$dir/no_word_yes/root/played")" = 2 ]; }    # asked once
lost() { drive lost LOST_ARMED,$first,OK,WAIT,OK,WAIT; not_played lost; }                            # lost while armed: asked, Cancel is in focus
lost_unsure() { drive lost_unsure LOST,$first,OK,WAIT,BACK; played lost_unsure '^open DJI_0107'; }          # nobody knows that it was armed: not asked
lost_yes() { drive lost_yes LOST_ARMED,$first,OK,RIGHT,OK,WAIT,BACK,WAIT,OK,WAIT,BACK; [ "$(grep -c '^open DJI_0107' "$dir/lost_yes/root/played")" = 2 ]; }      # and the second time not asked
falls_silent() { drive falls_silent $first,OK,WAIT,SILENT,WAIT,OK,WAIT; played falls_silent '^closed'; [ "$(grep -c '^open' "$dir/falls_silent/root/played")" = 1 ]; }       # while it plays: asked, Cancel is in focus
goes_on() { drive goes_on $first,OK,WAIT,SILENT,WAIT,RIGHT,OK,WAIT,BACK; played goes_on '^open DJI_0107.MOV [1-9]'; [ "$(grep -c '^open' "$dir/goes_on/root/played")" = 2 ]; }        # from where it was, and not asked again
receiver() { drive receiver RIGHT,OK,WAIT,BACK,$first,OK,WAIT,RIGHT,OK,WAIT; if [ -n "${RUST:-}" ]; then grep -q '^source=none' "$dir/receiver/root/run/radio/want"; played receiver 'open DJI_0106'; else grep -q '^source=analog' "$dir/receiver/root/run/radio/want"; not_played receiver; fi; }      # it has a picture. In Rust: the question, and it is stopped for the recording
stops_it() {    # it runs without a picture: a question, then it is stopped first. F4: nobody sends there
    mkdir -p "$dir/stops_it/root/data/home"; printf 'resume=0\ncraft=analog|F4|quad\n' >"$dir/stops_it/root/data/home/aircraft"
    drive stops_it OK,WAIT,BACK,$first,OK,RIGHT,OK,WAIT,WAIT,BACK
    grep -q '^source=none' "$dir/stops_it/root/run/radio/want"; played stops_it 'open DJI_0107'
}
dies() { PLAYER_DIES=1 drive dies $first,OK,WAIT,OK,BACK,WAIT,DOWN; played dies 'open DJI_0107'; }
hidden() { HOME_HIDES=1 drive hidden $first,OK,WAIT,OK,BACK,LEFT; played hidden '^pause'; played hidden '^closed'; }       # only the bar's own small screen

# HDZero's lossless ones, the last two of the list: OFDM_0002 is three files, OFDM_0001 one
lossless=$all,$next,$next,$next,$next,$next,$next,$next,$next,$next
beside() { for f in $2; do [ -e "$dir/$1/root/OpenOFDM/$f" ] || { echo "$1: $f is gone"; return 1; }; done; }
# Home names the video that was made after its day, time and receiver (naming.rs): "2026-12-16 03-31 HDZero.mp4", one of them
made() { (cd "$dir/$1/root/OpenOFDM"; set -- *.mp4; [ $# = 1 ] && echo "$1" | grep -Eqx '20[0-9]{2}-[0-9]{2}-[0-9]{2} [0-9]{2}-[0-9]{2} HDZero[.]mp4' && [ -s "$1" ] || { echo "made: $*"; exit 1; }); }
not_made() { ! ls "$dir/$1/root/OpenOFDM" | grep '[.]mp4$'; }       # under no name
not_beside() { for f in $2; do [ ! -e "$dir/$1/root/OpenOFDM/$f" ] || { echo "$1: $f is still there"; return 1; }; done; }
hdzero() { drive hdzero $lossless,OK,WAIT,OK,OK,RIGHT,BACK; played hdzero "^HDZero's open OFDM_0002.cells 0"; played hdzero '^pause'; played hdzero '^seek 1[2-9]'; played hdzero '^closed'; }
other_kind() { drive other_kind $lossless,OK,WAIT,DOWN,WAIT,BACK; played other_kind "^HDZero's open OFDM_0001.cells 0"; }
hdzero_dji() { drive hdzero_dji $lossless,OK,WAIT,DJI,WAIT; played hdzero_dji '^closed'; }
no_hdzero() { HOME_NO_HDZERO=1 drive no_hdzero $lossless,OK,WAIT,$more,DOWN,OK,WAIT; not_played no_hdzero; beside no_hdzero OFDM_0002.cells; }
deletes_parts() { drive deletes_parts $lossless,$more,$del,OK,DOWN,STILL,OK; not_beside deletes_parts "OFDM_0002.cells OFDM_0002_2.cells OFDM_0002_3.cells"; beside deletes_parts OFDM_0001.cells; for i in 1 2 3 4 5 6 7; do there deletes_parts DJI_010$i.MOV; done; }
part_grows() { drive part_grows LEFT; touch "$dir/part_grows/root/OpenOFDM/OFDM_0002_3.cells"; drive part_grows $all,$more,$del,OK,DOWN,STILL,OK; beside part_grows "OFDM_0002.cells OFDM_0002_2.cells OFDM_0002_3.cells"; }
makes() { drive makes $lossless,$more,DOWN,OK,WAIT,WAIT; played makes 'convert OFDM_0002.cells h264 part=open_ofdm'; made makes; beside makes OFDM_0002.cells; }
# Slow, so that the video would be there if the word did not arrive. Told at once, too: before the program has started (make_test.c forces that)
make_stops() { MAKING_SLOW=1 drive make_stops $lossless,$more,DOWN,OK,WAIT,OK,WAIT,WAIT; played make_stops '^convert OFDM'; played make_stops 'convert stopped'; not_made make_stops; }
make_dji() { MAKING_SLOW=1 drive make_dji $lossless,$more,DOWN,OK,WAIT,DJI,WAIT,WAIT; played make_dji '^convert OFDM'; played make_dji 'convert stopped'; not_made make_dji; }
make_unknown() { drive make_unknown $lossless,$more,DOWN,SILENT,OK,WAIT,OK,WAIT; not_played make_unknown; }        # Cancel is in focus
make_unknown_yes() { drive make_unknown_yes $lossless,$more,DOWN,SILENT,OK,RIGHT,OK,WAIT,WAIT; played make_unknown_yes '^convert OFDM_0002'; made make_unknown_yes; }
make_lost() { drive make_lost $lossless,$more,DOWN,LOST_ARMED,OK,WAIT,OK,WAIT; not_played make_lost; }        # the same after a loss
make_lost_yes() { drive make_lost_yes $lossless,$more,DOWN,LOST_ARMED,OK,RIGHT,OK,WAIT,WAIT; played make_lost_yes '^convert OFDM_0002'; made make_lost_yes; }
make_lost_next() { drive make_lost_next $lossless,$more,DOWN,LOST_ARMED,OK,RIGHT,LOST2_ARMED,OK,WAIT; not_played make_lost_next; }       # another loss while the question stood
make_unknown_dji() { drive make_unknown_dji $lossless,$more,DOWN,SILENT,OK,RIGHT,DJI,OK,WAIT; not_played make_unknown_dji; }       # it came while the question stood
make_silent() {     # nobody knows any more while it is made: it ends, and says why
    MAKING_SLOW=1 drive make_silent $lossless,$more,DOWN,OK,WAIT,SILENT,WAIT,WAIT
    played make_silent '^convert OFDM'; played make_silent 'convert stopped'; not_made make_silent
}
make_vouched() {    # the user said so before: it goes on for as long as nobody knows
    MAKING_SLOW=1 drive make_vouched $lossless,$more,DOWN,SILENT,OK,RIGHT,OK,WAIT,WAIT,WAIT,WAIT,WAIT        # to its end: on Linux it stops with Home
    hasnt make_vouched played 'convert stopped' && made make_vouched
}
make_bare() {   # only in Rust
    [ -n "${RUST:-}" ] || return 0
    drive make_bare $lossless,$more,DOWN,DOWN,OK,WAIT,WAIT; played make_bare 'convert OFDM_0002.cells h264 --no-osd'; made make_bare; beside make_bare OFDM_0002.cells
}
pictures() {    # small ones, made while the list is open; after a deleted recording its picture goes too
    [ -n "${RUST:-}" ] || return 0
    drive pictures $all,WAIT,WAIT,WAIT,WAIT; p=$dir/pictures/root/data/home/previews; n=$(ls "$p" | wc -l); [ "$n" -ge 5 ] || { echo "pictures: only $n"; return 1; }
    drive pictures $all,$next,$more,DOWN,DOWN,OK,DOWN,STILL,OK; gone pictures DJI_0106.MOV; [ "$(ls "$p" | wc -l)" -eq $((n - 1)) ]
}
make_early() { drive make_early $lossless,$more,DOWN,OK,OK,WAIT,WAIT; not_made make_early; }
make_keeps() { drive make_keeps $lossless,$more,DOWN,OK,DOWN,OK,DOWN,STILL,OK,WAIT; beside make_keeps "OFDM_0002.cells OFDM_0002_2.cells"; }        # what a video is made of is not deleted
make_fails() { MAKING_FAILS=1 drive make_fails $lossless,$more,DOWN,OK,WAIT,OK,WAIT; [ "$(grep -c '^convert OFDM' "$dir/make_fails/root/played")" = 2 ]; }
make_linked() { drive make_linked $lossless,$more,DOWN,DJI,BACK,OK,WAIT; not_played make_linked; }

# Its place when the memory runs out, whichever program it is (ui/first_to_go.h)
score() { mkdir -p "$dir/$1"; echo 0 >"$dir/$1/score"; HOME_OOM="$dir/$1/score" drive "$1" "$2"; grep -qx -- "$3" "$dir/$1/score" || { echo "$1: its score is $(cat "$dir/$1/score")"; return 1; }; }
first_video() { score first_video $first,OK,WAIT,BACK 1; }
first_hdzero() { score first_hdzero $lossless,OK,WAIT,BACK 1; }
first_make() { score first_make $lossless,$more,DOWN,OK,WAIT 1; }
first_none() { score first_none $all,$next,BACK $none; }      # the list itself: not Home's own

# The oldest goes by itself, only in Rust: `room` says how full the simulator's card is, and one that is gone gives a tenth.
# DJI_0099.MOV is the oldest that the recorder made, then DJI_0101.MOV
card_full() {      # <name> <clears=on or off> [another line]
    mkdir -p "$dir/$1/root/data/home"; echo "${4:-50} 1000" >"$dir/$1/root/room"
    lines=4; [ -z "${3:-}" ] || lines=5
    printf 'favourites=1\nclears=%s\ndeleted=0\nlast=0\n%send=%s\n' "$2" "${3:+$3
}" $lines >"$dir/$1/root/data/home/favourites"
}
all_there() { there "$1" DJI_0099.MOV; for i in 1 2 3 4 5 6 7; do there "$1" DJI_010$i.MOV; done; }
clears() { [ -n "${RUST:-}" ] || return 0; card_full clears on; drive clears WAIT,WAIT; gone clears DJI_0099.MOV; there clears DJI_0101.MOV; there clears DJI_0098.MP4; beside clears "OFDM_0001.cells OFDM_0002.cells"; }
clears_two() { [ -n "${RUST:-}" ] || return 0; card_full clears_two on "" -50; drive clears_two WAIT,WAIT,WAIT; gone clears_two DJI_0101.MOV; there clears_two DJI_0102.MOV; }
clears_no_gain() {      # one went, the card is as full as before: switched off, also after another start
    [ -n "${RUST:-}" ] || return 0
    card_full clears_no_gain on; touch "$dir/clears_no_gain/root/no-gain"; drive clears_no_gain WAIT,WAIT,WAIT; drive clears_no_gain WAIT,WAIT
    gone clears_no_gain DJI_0099.MOV; there clears_no_gain DJI_0101.MOV; grep -q '^clears=off' "$dir/clears_no_gain/root/data/home/favourites"
}
clears_off() { [ -n "${RUST:-}" ] || return 0; card_full clears_off off; drive clears_off WAIT,WAIT; all_there clears_off; }
clears_room() { [ -n "${RUST:-}" ] || return 0; card_full clears_room on "" 100; drive clears_room WAIT,WAIT; all_there clears_room; }
clears_linked() { [ -n "${RUST:-}" ] || return 0; card_full clears_linked on; drive clears_linked DJI,WAIT,WAIT; all_there clears_linked; }
clears_lost() { [ -n "${RUST:-}" ] || return 0; card_full clears_lost on; drive clears_lost LOST_ARMED,WAIT,WAIT; all_there clears_lost; }
clears_unknown() { [ -n "${RUST:-}" ] || return 0; card_full clears_unknown on; HOME_LINKED=-1 drive clears_unknown WAIT,WAIT; all_there clears_unknown; }
clears_playing() { [ -n "${RUST:-}" ] || return 0; card_full clears_playing on; drive clears_playing $first,OK,WAIT,WAIT; all_there clears_playing; }
clears_broken() { [ -n "${RUST:-}" ] || return 0; card_full clears_broken on "star=nothing"; drive clears_broken WAIT,WAIT; all_there clears_broken; }
# DJI_0101 is one: the two that go are the one before it and the one after it
favourite() {
    [ -n "${RUST:-}" ] || return 0
    drive favourite $all,$next,$next,$next,$next,$next,$next,$more,DOWN,DOWN,DOWN,OK,BACK
    grep -q '^star=.*DJI_0101.MOV$' "$dir/favourite/root/data/home/favourites"
    sed 's/^clears=off/clears=on/' "$dir/favourite/root/data/home/favourites" >"$dir/favourite/new"; mv "$dir/favourite/new" "$dir/favourite/root/data/home/favourites"
    echo "-50 1000" >"$dir/favourite/root/room"; drive favourite WAIT,WAIT,WAIT
    gone favourite DJI_0099.MOV
    there favourite DJI_0101.MOV; gone favourite DJI_0102.MOV
}

for t in ${ONLY:-first_video first_hdzero first_make first_none plays last_seconds others skips broken deletes with_sound covered keeps recording shares share_made share_not linked comes unknown unknown_yes no_word no_word_yes lost lost_unsure lost_yes falls_silent goes_on receiver stops_it dies hidden hdzero other_kind hdzero_dji no_hdzero deletes_parts part_grows makes make_bare pictures make_stops make_dji make_early make_keeps make_fails make_linked make_unknown make_unknown_yes make_unknown_dji make_silent make_vouched make_lost make_lost_yes make_lost_next clears clears_two clears_no_gain clears_off clears_room clears_linked clears_lost clears_unknown clears_playing clears_broken favourite}; do
    # not "( $t ) && ...": there sh goes on after a check that failed, and only the last one counts
    set +e; (set -e; $t); r=$?; set -e
    [ "$r" = 0 ] && echo "ok $t" || { echo "FAILED $t"; bad=1; }
done
[ -z "${bad:-}" ]
