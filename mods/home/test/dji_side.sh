#!/bin/sh
# DJI's own screen and Home: every way in and out, what happens there while a receiver runs, and when Home dies there.
#   [ONLY="in_out"] dji_side.sh <empty folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
sim="$here/../sim/run.sh"
dir=$1
mkdir -p "$dir/built"
export HOME_HIDES=1
SIM_OUT="$dir/built" sh "$sim" build
export HOME_REST="$dir/built/home_rest"

# Home behind a small program, as core.display starts it: the first one; the ones after it (SHOW, SETTINGS); and, when the first
# was killed, one more with the argument $AGAIN, which gets the buttons from then on
drive() {
    mkdir -p "$dir/$1/root"; cp "$dir/built/home" "$dir/$1/real"
    cat >"$dir/$1/home" <<EOF
#!/bin/sh
d="$dir/$1"
[ ! -e "\$d/ran" ] || exec "\$d/real" "\$@"
touch "\$d/ran"
exec 3<&0
run() { "\$d/real" "\$@" <&3 & echo \$! | tee "\$d/pid" >"\$d/root/home.pid"; wait \$!; }          # the simulator ends the real one, not this program
run ${FIRST:-} || { [ \$? != 137 ] || [ -z "${AGAIN+x}" ] || run ${AGAIN:-}; }                    # only when it was killed
touch "\$d/ended"
EOF
    chmod +x "$dir/$1/home"
    SIM_OUT="$dir/$1" timeout 120 sh "$sim" drive "$2,END" >"$dir/$1/log" 2>&1 || { cat "$dir/$1/log"; return 1; }
    ! grep -E 'runtime error|AddressSanitizer' "$dir/$1/log"
}
fail() { echo "$1: $2"; return 1; }
want() { grep -qx "source=$2" "$dir/$1/root/run/radio/want" || fail "$1" "not $2: $(tr '\n' ' ' <"$dir/$1/root/run/radio/want")"; }
up() { grep -qx up=1 "$dir/$1/root/run/radio/want" || fail "$1" "not up"; }
untouched() { [ ! -e "$dir/$1/root/run/radio/want" ] || want "$1" none; }
hidden() { [ ! -e "$dir/$1/root/visible" ] || fail "$1" "Home is over DJI's screen"; }
shown() { [ -e "$dir/$1/root/visible" ] || fail "$1" "Home does not show itself"; }
there() { [ -e "$dir/$1/root/there" ] || fail "$1" "Home has ended"; }
left() { [ ! -e "$dir/$1/root/there" ] || fail "$1" "Home has not ended"; }
go() { grep -qx "go=$2" "$dir/$1/root/run/radio/dji_answer" || fail "$1" "DJI's UI was not told $2"; grep -qx "seq=${3:-1}" "$dir/$1/root/run/radio/dji_answer" || fail "$1" "about another press"; }
volume() { grep -qsx "volume=$2" "$dir/$1/root/data/tinkerglass/config/home.conf" || fail "$1" "Settings did not open"; }
no_answer() { [ ! -e "$dir/$1/root/run/radio/dji_answer" ] || fail "$1" "answered"; }

LOUDER=DOWN,DOWN,DOWN,DOWN,OK,DOWN,OK,DOWN,RIGHT        # in Settings: the volume, to see that it is open
# ---- in and out ---- the first tile is a DJI aircraft, the second an analog one
in_out() { drive in_out OK,WAIT,HIDDEN,SHOW,WAIT,THERE; hidden in_out; there in_out; untouched in_out; }
back_shows() { drive back_shows OK,WAIT,SHOW,HIDDEN; shown back_shows; }
left_there() { drive left_there OK,WAIT,SETTINGS,$LOUDER; volume left_there 60; }                       # Left opens our Settings ...
left_back() { drive left_back OK,WAIT,SETTINGS,$LOUDER,BACK,BACK,BACK,WAIT,HIDDEN,THERE; hidden left_back; there left_back; }        # ... and Back leads to DJI's screen
left_alone() { FIRST=--settings; drive left_alone $LOUDER,BACK,BACK,BACK,WAIT,THERE; volume left_alone 60; left left_alone; }       # no Home yet: it ends again
left_asks() { drive left_asks OK,WAIT,MUTE,SETTINGS,WAIT,RIGHT,OK,WAIT,$LOUDER,BACK,BACK,BACK,WAIT,HIDDEN,THERE; volume left_asks 60; hidden left_asks; there left_asks; untouched left_asks; }        # nobody knows: the question, and its Yes leads on
left_cancels() { drive left_cancels OK,WAIT,MUTE,SETTINGS,WAIT,OK,WAIT,HIDDEN,THERE; hidden left_cancels; there left_cancels; untouched left_cancels; [ ! -e "$dir/left_cancels/root/run/radio/answered" ] || fail left_cancels "an answer"; }
from_receiver() { drive from_receiver RIGHT,OK,WAIT,SHOW,LEFT,OK,WAIT,WAIT,HIDDEN; want from_receiver none; hidden from_receiver; }      # the receiver stops first
from_armed() { drive from_armed RIGHT,OK,WAIT,ARM,SHOW,LEFT,OK,WAIT,HIDDEN; want from_armed analog; up from_armed; shown from_armed; }
# ---- Home dies there ----
dies_there() { AGAIN=; drive dies_there OK,WAIT,DIE,WAIT,THERE,HIDDEN; untouched dies_there; there dies_there; shown dies_there; }      # the next Back brings a new one
dies_left() { AGAIN=--settings; drive dies_left OK,WAIT,DIE,$LOUDER,BACK,BACK,BACK,WAIT,THERE; volume dies_left 60; left dies_left; untouched dies_left; }
dies_over() { AGAIN=; drive dies_over RIGHT,OK,WAIT,DIE,WAIT; want dies_over analog; up dies_over; }    # the receiver goes on ...
dies_stop() { AGAIN=; drive dies_stop RIGHT,OK,WAIT,DIE,WAIT,HOLD_BACK,WAIT; want dies_stop none; }     # ... and can be stopped
dies_ui() { AGAIN=; drive dies_ui RIGHT,OK,WAIT,DJI_UI,WAIT,WAIT; want dies_ui analog; up dies_ui; }       # DJI's UI crashed: Home and the receiver are gone, and both come back
dies_starting() { AGAIN=--settings; drive dies_starting RIGHT,OK,DIE,BACK,WAIT,THERE; there dies_starting; want dies_starting analog; up dies_starting; }       # Back out of Settings: Home stays with a receiver that starts
# ---- DJI's menus want the radio ---- (DIE at the end: with the question open, before the end of the buttons answers it)
# With a picture or a signal the receiver is stopped without a question only when its drone is surely disarmed. Not known: the question, and no
# answer keeps it. Without a picture and a signal: rust/home/src/receive_test.rs
ground() { mkdir -p "$dir/$1/root"; echo armed=0 >"$dir/$1/root/says"; }
ask_unsure() { drive ask_unsure RIGHT,OK,WAIT,ASKS_aircraft,WAIT,HIDDEN,DIE; want ask_unsure analog; up ask_unsure; no_answer ask_unsure; shown ask_unsure; }
ask_unsure_yes() { drive ask_unsure_yes RIGHT,OK,WAIT,ASKS_pair,WAIT,RIGHT,OK,WAIT; want ask_unsure_yes none; go ask_unsure_yes 1; }
ask_unsure_keep() { drive ask_unsure_keep RIGHT,OK,WAIT,ASKS_aircraft,WAIT,OK,WAIT,HIDDEN; want ask_unsure_keep analog; up ask_unsure_keep; go ask_unsure_keep 0; hidden ask_unsure_keep; }      # only a question that is there can be answered with no
ask_stops() { ground ask_stops; drive ask_stops RIGHT,OK,WAIT,ASKS_aircraft,WAIT,HIDDEN; want ask_stops none; go ask_stops 1; hidden ask_stops; }
ask_pairs() { ground ask_pairs; drive ask_pairs RIGHT,OK,WAIT,ASKS_pair,WAIT; want ask_pairs none; go ask_pairs 1; }
ask_free() { drive ask_free OK,WAIT,ASKS_aircraft,WAIT,HIDDEN; untouched ask_free; go ask_free 1; hidden ask_free; }
ask_twice() { ground ask_twice; drive ask_twice RIGHT,OK,WAIT,ASKS_aircraft,WAIT,SHOW,RIGHT,OK,WAIT,ASKS_pair,WAIT; want ask_twice none; go ask_twice 1 2; }
ask_armed() { drive ask_armed RIGHT,OK,WAIT,ARM,ASKS_aircraft,WAIT,HIDDEN,DIE; want ask_armed analog; up ask_armed; no_answer ask_armed; shown ask_armed; }
ask_keep() { drive ask_keep RIGHT,OK,WAIT,ARM,ASKS_aircraft,WAIT,OK,WAIT,HIDDEN; want ask_keep analog; up ask_keep; go ask_keep 0; hidden ask_keep; }     # OK alone keeps it
ask_back() { drive ask_back RIGHT,OK,WAIT,ARM,ASKS_aircraft,WAIT,RIGHT,BACK,WAIT; want ask_back analog; up ask_back; go ask_back 0; }
ask_sure() { drive ask_sure RIGHT,OK,WAIT,ARM,ASKS_aircraft,WAIT,RIGHT,OK,WAIT,HIDDEN; want ask_sure none; go ask_sure 1; hidden ask_sure; }
ask_ends() { drive ask_ends RIGHT,OK,WAIT,ARM,ASKS_aircraft,WAIT,LEAVE,WAIT,HIDDEN; want ask_ends none; go ask_ends 1; hidden ask_ends; }      # it ended by itself, with the question open
ask_silent() { drive ask_silent RIGHT,OK,WAIT,ARM,ASKS_aircraft,WAIT,WAIT,WAIT,WAIT,WAIT,WAIT,WAIT,WAIT,HIDDEN; want ask_silent analog; up ask_silent; go ask_silent 0; hidden ask_silent; }
ask_early() { drive ask_early RIGHT,OK,WAIT,ARM,ASKS_aircraft,RIGHT,OK,WAIT,HIDDEN,DIE; want ask_early analog; no_answer ask_early; shown ask_early; }       # buttons of the first moment were for DJI's menu
ask_button() { drive ask_button RIGHT,OK,WAIT,ASKS_button,WAIT,HIDDEN,DIE; want ask_button analog; no_answer ask_button; shown ask_button; }      # not held back, so never stopped by itself
ask_button_yes() { drive ask_button_yes RIGHT,OK,WAIT,ASKS_button,WAIT,RIGHT,OK,WAIT; want ask_button_yes none; go ask_button_yes 1; }
ask_dies() { ground ask_dies; AGAIN=; drive ask_dies RIGHT,OK,WAIT,DIE,ASKS_aircraft,WAIT,WAIT; want ask_dies none; go ask_dies 1; }        # a new Home finds the request

ALL="in_out back_shows left_there left_back left_alone left_asks left_cancels from_receiver from_armed dies_there dies_left dies_over dies_stop dies_ui dies_starting
ask_unsure ask_unsure_yes ask_unsure_keep ask_stops ask_pairs ask_free ask_twice ask_armed ask_keep ask_back ask_sure ask_ends ask_silent ask_early ask_button ask_button_yes ask_dies"
bad=0 n=0 pids=
collect() { for p in $pids; do wait "$p" || bad=$((bad + 1)); done; pids=; n=0; }
for t in ${ONLY:-$ALL}; do
    (set -e; $t; echo "  $t: ok") & pids="$pids $!"; n=$((n + 1)); [ $n -lt "${AT_ONCE:-4}" ] || collect
done
collect
echo "dji_side: $bad failed"
[ "$bad" = 0 ]
