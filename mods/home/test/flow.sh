#!/bin/sh
# The whole home screen, driven by its buttons in the simulator: what it asks of the receivers and what it saves.
#   [ONLY="dies stops"] flow.sh <empty folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
sim="$here/../sim/run.sh"
dir=$1
mkdir -p "$dir"
SIM_OUT="$dir/built" sh "$sim" build

prepare() { mkdir -p "$dir/$1"; cp "$dir/built/home" "$dir/$1/home"; }
want() { grep -q "^source=$2\$" "$dir/$1/root/run/radio/want" || { echo "$1: not $2:"; cat "$dir/$1/root/run/radio/want"; return 1; }; }
up() { grep -q '^up=1$' "$dir/$1/root/run/radio/want" || { echo "$1: not up:"; cat "$dir/$1/root/run/radio/want"; return 1; }; }
saved() { grep -qx "$2" "$dir/$1/root/data/home/aircraft" || { echo "$1: not saved: $2"; cat "$dir/$1/root/data/home/aircraft"; return 1; }; }
shots() { SIM_OUT="$dir/$1" timeout 90 sh "$sim" drive "$2" >"$dir/$1/log" 2>&1 || { cat "$dir/$1/log"; return 1; }; }

switches() { shots switches RIGHT,OK,WAIT,BACK,RIGHT,OK,WAIT,BACK; want switches fpvos; saved switches 'last=fpvos|CH 15|Martin'; }
# Home goes out of the receiver's way when that has the screen; one that never takes it: "Starting" stays for 8 s (receive.rs, SCREEN_MS), not for ever
no_screen() { export HOME_HIDES=1; mkdir -p "$dir/$1/root"; touch "$dir/$1/root/no_screen"; shots "$1" "$2"; grep -q '^source=analog$' "$dir/$1/root/run/radio/want.kept"; grep -q '^up=1$' "$dir/$1/root/run/radio/want.kept"; }
screen_there() { export HOME_HIDES=1; shots screen_there RIGHT,OK,WAIT,HIDDEN,END; gone screen_there; up screen_there; }
screen_waits() { no_screen screen_waits RIGHT,OK,WAIT,KEEP,HIDDEN; stayed screen_waits; }
screen_never() { no_screen screen_never RIGHT,OK,WAIT,WAIT,WAIT,WAIT,KEEP,HIDDEN,END; gone screen_never; }
cancels() {     # fpvOS: Analog has the radio for the scan, so this always takes a switch, however slow the machine is
    shots cancels DOWN,RIGHT,RIGHT,OK,OK,OK,WAIT; want cancels none; ! grep -q ^last= "$dir/cancels/root/data/home/aircraft"
}
dies() { shots dies RIGHT,OK,WAIT,CRASH,WAIT; want dies analog; up dies; saved dies 'last=analog|R5|Swift 75'; }     # brought back by itself
never_none() { ! grep -q '^source=none$' "$dir/$1/root/run/radio/want.kept" || { echo "$1: the radio was given back"; return 1; }; }
goes_along() { shots goes_along RIGHT,RIGHT,HOLD@LEFT,WAIT,LET,OK,WAIT; saved goes_along 'last=none||Kestrel'; }     # held Left: to the first one, and not into Settings
dies_kept() { shots dies_kept RIGHT,OK,WAIT,CRASH,KEEP,WAIT; want dies_kept analog; up dies_kept; never_none dies_kept; [ ! -e "$dir/dies_kept/root/gave_back" ]; }   # with the radio it has
dies_back() { mkdir -p "$dir/dies_back/root"; touch "$dir/dies_back/root/given_back"; shots dies_back RIGHT,OK,WAIT,CRASH,WAIT,WAIT; want dies_back analog; up dies_back; }   # DJI's firmware is back, and no DJI aircraft is there
dies_linked() { mkdir -p "$dir/dies_linked/root"; touch "$dir/dies_linked/root/given_back"; shots dies_linked RIGHT,OK,WAIT,DJI,CRASH,WAIT,WAIT; want dies_linked none; }    # one is: only the user
dies_twice() { shots dies_twice RIGHT,OK,WAIT,CRASH,WAIT,CRASH,WAIT; want dies_twice none; }                            # the question
dies_again() { shots dies_again RIGHT,OK,WAIT,CRASH,WAIT,CRASH,OK,WAIT; want dies_again analog; up dies_again; }       # "Try again"
dies_cancel() { shots dies_cancel RIGHT,OK,WAIT,CRASH,WAIT,CRASH,RIGHT,OK,WAIT; want dies_cancel none; }               # "Cancel"
dies_away() { shots dies_away RIGHT,OK,WAIT,BACK,UP,RIGHT,OK,CRASH,WAIT,BACK,WAIT; want dies_away analog; up dies_away; }     # while a page of Home is open
dies_armed() { shots dies_armed RIGHT,OK,WAIT,ARM,CRASH,WAIT; want dies_armed none; }                                  # not started again over an armed aircraft
pairs() {       # starts CH 15, and asks for pairing once it runs
    export HOME_HIDES=1; shots pairs DOWN,RIGHT,RIGHT,OK,RIGHT,OK,WAIT,WAIT,SHOW
    want pairs fpvos; up pairs; grep -q '^channel=CH 15$' "$dir/pairs/root/run/radio/want"; asked pairs 'menu fpvos --last'; [ "$(cat "$dir/pairs/root/run/fpvos/pair")" = 1 ]
}
pairs_button() {        # the request is taken: Home asks for the button until the air unit was pressed, then the video is there
    mkdir -p "$dir/pairs_button/root"; echo 60000 >"$dir/pairs_button/root/button"
    export HOME_HIDES=1; shots pairs_button DOWN,RIGHT,RIGHT,OK,RIGHT,OK,WAIT,WAIT,SHOW,WAIT; want pairs_button fpvos; up pairs_button
    [ ! -e "$dir/pairs_button/root/run/fpvos/pair" ]; grep -q '^note=Press pairing button$' "$dir/pairs_button/root/run/radio/signs"
}
pairs_done() {  # and pressed at once
    mkdir -p "$dir/pairs_done/root"; echo 1000 >"$dir/pairs_done/root/button"
    export HOME_HIDES=1; shots pairs_done DOWN,RIGHT,RIGHT,OK,RIGHT,OK,WAIT,WAIT,SHOW,WAIT,WAIT; want pairs_done fpvos; up pairs_done
    ! grep -q ^note= "$dir/pairs_done/root/run/radio/signs"
}
pairs_not() { export HOME_HIDES=1; shots pairs_not DOWN,RIGHT,RIGHT,OK,OK,WAIT,WAIT,SHOW; want pairs_not fpvos; [ ! -e "$dir/pairs_not/root/run/fpvos/pair" ]; }
# Only these receivers are installed. What needs another one says so: nothing is asked of a receiver that is not there
only() {
    mkdir -p "$dir/$1/installed"; cp "$here"/../sim/installed/* "$dir/$1/installed/"
    grep -Ev "^mod ($2) " "$here/../sim/installed/index" >"$dir/$1/installed/index"; export HOME_INSTALLED="$dir/$1/installed"
}
no_want() { [ ! -e "$dir/$1/root/run/radio/want" ] || want "$1" none; }
lacks() { only lacks 'fpvos|open_ofdm'; shots lacks RIGHT,RIGHT,OK,WAIT,DOWN,OK,WAIT; no_want lacks; }       # where a drone of one would be is the plus
lacks_other() { only lacks_other 'fpvos|open_ofdm'; shots lacks_other RIGHT,OK,WAIT; want lacks_other analog; up lacks_other; }
lacks_all() { only lacks_all 'fpvos|open_ofdm|analog'; shots lacks_all RIGHT,OK,WAIT,DOWN,OK,WAIT; no_want lacks_all; }
lacks_scan() { only lacks_scan analog; shots lacks_scan DOWN,RIGHT,OK,WAIT,OK,WAIT; want lacks_scan fpvos; up lacks_scan; [ ! -e "$dir/lacks_scan/root/run/radio/levels" ]; }    # no scan, but a start
lacks_resume() {
    only lacks_resume 'fpvos'; mkdir -p "$dir/lacks_resume/root/data/home"
    printf 'resume=1\nlast=fpvos|CH 15|x\ncraft=fpvos|CH 15|x\n' >"$dir/lacks_resume/root/data/home/aircraft"; shots lacks_resume WAIT; no_want lacks_resume
}
leaves() { shots leaves RIGHT,OK,WAIT,LEAVE,WAIT; want leaves none; }                                                   # ended on purpose in its own menu
refuses() {     # it says why: at once, not after 40 s; "Try again" asks it anew
    mkdir -p "$dir/refuses/root"; touch "$dir/refuses/root/refuse"
    shots refuses RIGHT,OK,WAIT,OK,WAIT; want refuses none; grep -q '^why=The radio did not start$' "$dir/refuses/root/run/radio/why"
}
why() { grep -q " W home\[[0-9]*\] $2\$" "$dir/$1/root/data/tinkerglass/log/tinkerglass.log" || { echo "$1: not said: $2"; grep home "$dir/$1/root/data/tinkerglass/log/tinkerglass.log"; return 1; }; }
says_why() {    # fpvOS: its own words; and what only its status file says, later. An old file does not count
    mkdir -p "$dir/says_why/root/run/fpvos"; touch "$dir/says_why/root/refuse" "$dir/says_why/root/stuck"
    printf 'tone=red\nvalue=Failed\ndetail=From yesterday\n' >"$dir/says_why/root/run/fpvos/status"
    shots says_why RIGHT,RIGHT,OK,WAIT,WAIT; want says_why none; why says_why 'fpvOS did not start: The radio did not start'
    why says_why 'fpvOS did not start: Radio not restored. Restart the goggles'; ! grep -q yesterday "$dir/says_why/root/data/tinkerglass/log/tinkerglass.log"
}
late_up() {     # it answers only after 40 s, when "none" cannot be written: its picture stays, and Home knows of it, so Back held stops it
    r=$dir/late_up/root
    ( n=0; until grep -qs '^source=analog' "$r/run/radio/want"; do sleep 0.1; n=$((n + 1)); [ $n -lt 300 ]; done
      pid=$(pgrep -f "^$dir/late_up/receivers "); kill -STOP "$pid"; sleep 36; chmod 444 "$r/run/radio/want"; chmod 555 "$r/run/radio"; sleep 7; kill -CONT "$pid"; sleep 3; chmod 755 "$r/run/radio"; chmod 644 "$r/run/radio/want"; sleep 1
      cp "$r/run/radio/want" "$dir/late_up/want" ) &
    shots late_up RIGHT,OK,WAIT,WAIT,WAIT,WAIT,WAIT,WAIT,HOLD_BACK,WAIT,LEFT; wait $!
    grep -q '^source=analog$' "$dir/late_up/want"; grep -q '^up=1$' "$dir/late_up/want"; want late_up none
}
tunes() { shots tunes RIGHT,OK,WAIT,TUNE,WAIT,CRASH,WAIT; want tunes analog; grep -q '^channel=R3$' "$dir/tunes/root/run/radio/want"; }    # comes back on the channel chosen in its own menu
# Back held asks only of a drone that is surely armed, here by the radio's call. Without the question Left would lead to DJI, and Right to fpvOS
stops() { export HOME_RADIO=1; shots stops RIGHT,OK,WAIT,RADIO_armed,HOLD_BACK,RIGHT,OK,WAIT,LEFT; want stops none; }           # "Stop Analog?"
says() { mkdir -p "$dir/$1/root"; echo "$2" >"$dir/$1/root/says"; }
stops_down() { says stops_down armed=0; shots stops_down RIGHT,OK,WAIT,HOLD_BACK,WAIT; want stops_down none; }                  # it knows
stops_empty() { shots stops_empty RIGHT,RIGHT,OK,WAIT,HOLD_BACK,WAIT; want stops_empty none; }                  # no picture, no signal
stops_not() { export HOME_RADIO=1; shots stops_not RIGHT,OK,WAIT,RADIO_armed,HOLD_BACK,WAIT,LEFT,OK,WAIT; want stops_not analog; up stops_not; }                      # "Cancel" is selected
stops_air() { export HOME_RADIO=1 HOME_HIDES=1; shots stops_air RIGHT,OK,WAIT,RADIO_armed,HOLD_BACK,LEFT,OK,WAIT,HIDDEN; want stops_air analog; up stops_air; gone stops_air; }      # it asks: Cancel is selected
stops_home() { export HOME_RADIO=1 HOME_HIDES=1; shots stops_home RIGHT,OK,WAIT,RADIO_armed,SHOW,WAIT,HOLD_BACK,WAIT; want stops_home none; }        # from Home it does not ask
stops_early() { export HOME_HIDES=1 HOME_HOLDS=1.2; shots stops_early RIGHT,OK,WAIT,HOLD_BACK,WAIT,HIDDEN; want stops_early analog; up stops_early; gone stops_early; }     # let go before the end: the picture
stops_twice() { shots stops_twice RIGHT,OK,WAIT,BACK+BACK,WAIT; want stops_twice analog; up stops_twice; }       # two presses are two
stops_old() { mkdir -p "$dir/stops_old/root"; touch "$dir/stops_old/root/undated"; shots stops_old RIGHT,RIGHT,OK,WAIT,HOLD_BACK,WAIT; want stops_old none; }      # nobody knows how old that word is: it does not ask
back_goes() { export HOME_HIDES=1; shots back_goes RIGHT,OK,WAIT,SHOW,WAIT,BACK,HIDDEN; want back_goes analog; up back_goes; gone back_goes; }     # one Back leads to the picture
back_first() { export HOME_HIDES=1; shots back_first RIGHT,OK,WAIT,SHOW,WAIT,HOLD_BACK,WAIT; want back_first none; }      # held on the first page
back_armed() { export HOME_HIDES=1; shots back_armed RIGHT,OK,WAIT,ARM,SHOW,BACK,SHOW,SHOW,HIDDEN; want back_armed analog; up back_armed; gone back_armed; }
goes_on() { shots goes_on RIGHT,OK,WAIT,BACK,WAIT,BACK,WAIT; want goes_on analog; }       # two slow ones
menu_back() { shots menu_back RIGHT,OK,WAIT,BACK,UP,RIGHT,OK,BACK+BACK,WAIT; want menu_back analog; }
flying() {      # armed after it started: neither stopped nor switched
    shots flying RIGHT,OK,WAIT,ARM,HOLD_BACK,WAIT,LEFT,OK,WAIT; want flying analog
}
scans() { shots scans DOWN,RIGHT,OK,WAIT,WAIT,LEFT; grep -q '^5806 -4. 1$' "$dir/scans/root/run/radio/levels"; }   # the last LEFT keeps the page open
scan_left() { shots scan_left DOWN,RIGHT,OK,WAIT,BACK,WAIT; want scan_left none; }
scan_pick() { shots scan_pick DOWN,RIGHT,OK,WAIT,RIGHT,OK,WAIT; want scan_pick analog; grep -q '^channel=R6$' "$dir/scan_pick/root/run/radio/want"; }
scan_other() { shots scan_other RIGHT,OK,WAIT,BACK,DOWN,RIGHT,OK,WAIT; want scan_other analog; grep -q '^channel=R5$' "$dir/scan_other/root/run/radio/want"; }   # a picture is not cut off for a scan
scan_fpvos() { shots scan_fpvos DOWN,RIGHT,RIGHT,OK,WAIT,OK,WAIT,WAIT; want scan_fpvos fpvos; }
armed() {
    mkdir -p "$dir/armed/root/run/fpvos"; echo 1 >"$dir/armed/root/run/fpvos/flying"
    shots armed RIGHT,OK,WAIT; [ ! -e "$dir/armed/root/run/radio/want" ] || want armed none
}
# The last one is what was really used last, through the real files: used, switched off with a hard cut (what is in memory is gone), on again
off_on() {      # <folder> <keys, then the cut> [<keys after power-on>]
    mkdir -p "$dir/$1/root/data/home"
    [ -e "$dir/$1/root/data/home/aircraft" ] || sed 's/^resume=0/resume=1/' "$here/../sim/aircraft" >"$dir/$1/root/data/home/aircraft"
    shots "$1" "$2" || return 1
    cp "$dir/$1/root/data/home/aircraft" "$dir/$1/before"; rm -rf "$dir/$1/root/run" "$dir/$1/root/data/tinkerglass/run"; rm -f "$dir/$1/root/given_back"
    shots "$1" "${3:-WAIT,WAIT}"
}
on() { grep -qx "channel=$2" "$dir/$1/root/run/radio/want" || { echo "$1: not on $2:"; cat "$dir/$1/root/run/radio/want"; return 1; }; }
last_craft() { off_on last_craft RIGHT,OK,WAIT; want last_craft analog; up last_craft; on last_craft R5; saved last_craft 'last=analog|R5|Swift 75'; }
last_tuned() { off_on last_tuned RIGHT,OK,WAIT,TUNE,WAIT; want last_tuned analog; up last_tuned; on last_tuned R3; saved last_tuned 'last=analog|R3|Swift 75'; saved last_tuned 'receiver=analog|R3|used'; }     # in its own menu
last_crash() { off_on last_crash RIGHT,OK,WAIT,TUNE,WAIT,CRASH,WAIT; want last_crash analog; up last_crash; on last_crash R3; }
last_bar() { export HOME_HIDES=1; off_on last_bar RIGHT,OK,WAIT,PUSH_RIGHT,DOWN,OK,OK,WAIT,SHOW WAIT,WAIT,SHOW; want last_bar analog; on last_bar R6; saved last_bar 'last=analog|R6|Swift 75'; }
last_fpvos() { off_on last_fpvos RIGHT,RIGHT,OK,WAIT; want last_fpvos fpvos; up last_fpvos; on last_fpvos 'CH 15'; saved last_fpvos 'last=fpvos|CH 15|Martin'; }
last_unheard() { export HOME_UNHEARD=1; off_on last_unheard RIGHT,OK,WAIT; grep -q '^last=analog|R5|' "$dir/last_unheard/before"; [ ! -e "$dir/last_unheard/root/run/radio/want" ] || want last_unheard none; }     # nobody linked, but DJI's radio has not said so: no start
last_picked() { off_on last_picked DOWN,RIGHT,OK,WAIT,RIGHT,OK,WAIT; want last_picked analog; on last_picked R6; saved last_picked 'last=analog|R6|'; }        # out of a scan
last_scan() { off_on last_scan RIGHT,OK,WAIT,TUNE,WAIT,HOLD_BACK,WAIT,DOWN,RIGHT,OK,WAIT; want last_scan analog; on last_scan R3; }        # a scan is nothing that was used
last_dji() { export HOME_HIDES=1; off_on last_dji OK,WAIT,SHOW WAIT,WAIT,HIDDEN; grep -qx "last=none||Kestrel" "$dir/last_dji/before"; [ ! -e "$dir/last_dji/root/run/radio/want" ] || want last_dji none; stayed last_dji; }     # Home stays
last_linked() { export HOME_LINKED=1; off_on last_linked WAIT; [ ! -e "$dir/last_linked/root/run/radio/want" ] || want last_linked none; }
last_refused() { mkdir -p "$dir/last_refused/root"; off_on last_refused RIGHT,OK,WAIT,HOLD_BACK,WAIT; want last_refused analog; on last_refused R5
    touch "$dir/last_refused/root/refuse"; shots last_refused RIGHT,OK,WAIT,WAIT; saved last_refused 'last=analog|R5|Swift 75'; }

# A receiver's tile in Home: pressed it starts at once on its last channel, held it opens what can be done with it: its channels, too
used() { mkdir -p "$dir/$1/root/data/home"; printf 'resume=0\n%s\n' "$2" >"$dir/$1/root/data/home/aircraft"; }
no_scan() { [ ! -s "$dir/$1/root/run/radio/levels" ] || { echo "$1: it scanned"; return 1; }; }
press_last() { used press_last 'receiver=analog|R3|used'; shots press_last DOWN,RIGHT,OK,WAIT; want press_last analog; up press_last; on press_last R3; no_scan press_last; }
press_usual() { used press_usual 'receiver=analog|R5|used'; shots press_usual DOWN,RIGHT,OK,WAIT; up press_usual; on press_usual R5; no_scan press_usual; }
press_hdzero() { used press_hdzero 'receiver=open_ofdm|F4|used'; shots press_hdzero DOWN,RIGHT,RIGHT,RIGHT,OK,WAIT; want press_hdzero open_ofdm; on press_hdzero F4; }
press_fpvos() { used press_fpvos 'receiver=fpvos|CH 15|used'; shots press_fpvos DOWN,RIGHT,RIGHT,OK,WAIT; want press_fpvos fpvos; on press_fpvos 'CH 15'; }
press_before() { used press_before 'receiver=analog|F2|'; shots press_before DOWN,RIGHT,OK,WAIT; on press_before F2; }        # kept by a Home from before
press_never() { used press_never 'receiver=analog|R5|'; shots press_never DOWN,RIGHT,OK,WAIT,RIGHT,OK,WAIT; on press_never R6; saved press_never 'receiver=analog|R6|used'; }        # the list, as nothing was used
press_held() { used press_held 'receiver=analog|R3|used'; shots press_held DOWN,RIGHT,HOLD@OK,WAIT,LET,DOWN,OK,WAIT,RIGHT,OK,WAIT; on press_held R4; [ -s "$dir/press_held/root/run/radio/levels" ]; }
press_next() { used press_next 'receiver=analog|R3|used'; shots press_next DOWN,RIGHT,HOLD@OK+LET+DOWN,WAIT; want press_next analog; on press_next R3; }     # another button at once
moved() { shots moved RIGHT,HOLD@OK,WAIT,LET,OK,RIGHT,OK; grep ^craft= "$dir/moved/root/data/home/aircraft" | tail -1 | grep -qx 'craft=analog|R5|Swift 75' && saved moved menu=1; }
moved_back() { shots moved_back RIGHT,HOLD@OK,WAIT,LET,OK,RIGHT,BACK; grep ^craft= "$dir/moved_back/root/data/home/aircraft" | tail -1 | grep -q Martin; }
moved_next() { used moved_next 'receiver=analog|R3|used'; shots moved_next DOWN,HOLD@OK,WAIT,LET,OK,RIGHT,OK,LEFT,OK,WAIT; saved moved_next order=analog,none,fpvos,open_ofdm; want moved_next analog; }     # what is at a place now is what starts there
hidden_tile() { shots hidden_tile DOWN,RIGHT,HOLD@OK,WAIT,LET,DOWN,DOWN,DOWN,OK; saved hidden_tile hidden=analog; }
# "Start on: Scan" (rust/home/src/start_on.rs): R5 has a picture, elsewhere there is none
E2_SCANS='receiver=analog|E2|used
start.analog=scan'
was_scan() { grep -qx 'channel=scan' "$dir/$1/root/run/radio/want.kept" || { echo "$1: no scan:"; cat "$dir/$1/root/run/radio/want.kept"; return 1; }; }
begin_scan() { used begin_scan "$E2_SCANS"; shots begin_scan DOWN,RIGHT,OK,WAIT,WAIT,KEEP,LEFT; was_scan begin_scan; [ -s "$dir/begin_scan/root/run/radio/levels" ]; saved begin_scan 'receiver=analog|E2|used'; }
begin_back() { used begin_back "$E2_SCANS"; shots begin_back DOWN,RIGHT,OK,WAIT,BACK,WAIT; want begin_back analog; up begin_back; on begin_back E2; saved begin_back 'last=analog|E2|'; }
begin_pick() { used begin_pick "$E2_SCANS"; shots begin_pick DOWN,RIGHT,OK,WAIT,RIGHT,OK,WAIT; up begin_pick; on begin_pick E3; saved begin_pick 'receiver=analog|E3|used'; saved begin_pick start.analog=scan; }
begin_drone() { used begin_drone "$E2_SCANS
craft=analog|R5|Swift 75"; shots begin_drone OK,WAIT; up begin_drone; on begin_drone R5; no_scan begin_drone; }     # a drone has its own channel
begin_broken() { used begin_broken 'receiver=analog|E2|used
start.analog=scam'; shots begin_broken DOWN,RIGHT,OK,WAIT; up begin_broken; on begin_broken E2; no_scan begin_broken; }
begin_dies() { used begin_dies "$E2_SCANS"; shots begin_dies DOWN,RIGHT,OK,WAIT,BACK,WAIT,CRASH,WAIT,WAIT; up begin_dies; on begin_dies E2; }      # it comes back there
# At power-on: the last channel, never a scan. The goggles may have been restarted in flight
wakes() { used "$1" "$2
start.analog=scan"; sed -i.was 's/^resume=0/resume=1/' "$dir/$1/root/data/home/aircraft"; export HOME_JUST_ON=1; shots "$1" "$3"; }
begin_on() { wakes begin_on 'receiver=analog|E2|used
last=analog|E2|' WAIT,WAIT,WAIT,WAIT,WAIT; up begin_on; on begin_on E2; no_scan begin_on; }
press_linked() { export HOME_LINKED=1; used press_linked 'receiver=analog|R3|used'; shots press_linked DOWN,RIGHT,OK,WAIT; [ ! -e "$dir/press_linked/root/run/radio/want" ] || want press_linked none; }     # it asks first, as ever

# Resume: after power-on, and once only
resumes() {
    mkdir -p "$dir/resumes/root/data/home"
    printf 'resume=1\nlast=analog|F4|\ncraft=analog|F4|x\n' >"$dir/resumes/root/data/home/aircraft"
    shots resumes WAIT; want resumes analog; grep -q '^up=1$' "$dir/resumes/root/run/radio/want"
}
once() {
    mkdir -p "$dir/once/root/data/home" "$dir/once/root/run/home"
    printf 'resume=1\nlast=analog|F4|\ncraft=analog|F4|x\n' >"$dir/once/root/data/home/aircraft"
    ln -s ../../boot_id "$dir/once/root/run/home/boot"      # this power-on has had its start
    shots once WAIT; [ ! -e "$dir/once/root/run/radio/want" ] || want once none
}
edits() {       # by the joystick alone: one more by the plus, with another name and channel; and the one before it goes, held
    shots edits RIGHT,RIGHT,RIGHT,OK,DOWN,OK,DOWN,OK,OK,DOWN,DOWN,DOWN,DOWN,RIGHT,RIGHT,OK,OK,UP,OK,BACK,DOWN,DOWN,OK,UP,OK,BACK,LEFT,HOLD@OK,WAIT,LET,DOWN,DOWN,OK,DOWN,OK
    saved edits 'craft=none||Kestrel'
}
conf() { grep -qx "$3" "$dir/$1/root/data/tinkerglass/config/$2.conf" || { echo "$1: $2 has not $3:"; cat "$dir/$1/root/data/tinkerglass/config/$2.conf"; return 1; }; }
asked() { grep -qx "$2" "$dir/$1/root/asked" || { echo "$1: not asked for: $2"; cat "$dir/$1/root/asked"; return 1; }; }
# Settings: the sections, Down from Status: Receivers, Network, Recordings, General, Power. Drone Setup, behind Recordings, is only there with a program for the drone. Up goes
# round. The rows of General: Display, Sound, Hold Back, Device, Logs, About. Of Receivers: OSD, DJI, Analog, fpvOS, HDZero,
# ELRS Backpack, Auto-record. The fonts are on the page of the OSD, between its size and the receivers
DISPLAY=DOWN,DOWN,DOWN,DOWN,OK,OK DRONE=DOWN,DOWN,DOWN,DOWN,OK NETWORK=DOWN,DOWN,OK POWER=DOWN,DOWN,DOWN,DOWN,DOWN,OK
BACKPACK=DOWN,OK,DOWN,DOWN,DOWN,DOWN,DOWN,OK OSD=DOWN,OK,OK FONT=$(yes DOWN | head -30 | tr '\n' ,)UP,UP,UP,UP,UP
keeps() {       # a setting is kept where its part reads it, and is there after a restart: one more step goes on from it
    shots keeps LEFT,$OSD,$FONT,RIGHT,BACK,BACK,DOWN,DOWN,DOWN,OK,OK,DOWN,DOWN,DOWN,DOWN,DOWN,OK,DOWN,DOWN,DOWN,OK,BACK,BACK,DOWN,OK,DOWN,RIGHT
    conf keeps home bf_font=betaflight; conf keeps home volume=60; conf keeps qol hide_low_power=1
    shots keeps LEFT,$OSD,$FONT,RIGHT,BACK,BACK,DOWN,DOWN,DOWN,OK,OK,DOWN,DOWN,DOWN,DOWN,DOWN,OK,DOWN,DOWN,DOWN,OK,BACK,BACK,DOWN,OK,DOWN,LEFT
    conf keeps home bf_font=clarity; conf keeps home volume=50; conf keeps qol hide_low_power=0
}
types() {       # ELRS Backpack: switched on, and its bind phrase typed ("12")
    shots types LEFT,$BACKPACK,OK,WAIT,DOWN,DOWN,DOWN,DOWN,OK,OK,RIGHT,OK,DOWN,DOWN,DOWN,DOWN,RIGHT,RIGHT,RIGHT,OK
    asked types 'menu backpack.0'; conf types backpack bind_phrase=12
}
lends() {       # another author's program for the drone has the screen, then Home is back where it was: then into Receivers, to ELRS Backpack
    only lends none; bf=mods/bfconfig/bin/bfconfig
    echo 'mod bfconfig 0.2.1 mod' >>"$HOME_INSTALLED/index"; printf 'bfconfig.0\t240\tBF Configurator\t\t\t%s\t\tapp\t\n' $bf >>"$HOME_INSTALLED/menu"
    printf 'mod\tbfconfig\tBF Configurator\nopen\tbfconfig\tbfconfig.0\tBF Configurator\n' >>"$HOME_INSTALLED/settings"
    shots lends LEFT,$DRONE,OK,WAIT,WAIT,BACK,UP,UP,UP,UP,$BACKPACK,OK,WAIT; asked lends 'menu bfconfig.0'; asked lends 'menu backpack.0'
}
pairs_radio() { # ELRS Backpack on: a radio is paired on its page, behind all that is there
    export HOME_BACKPACK=1; shots pairs_radio LEFT,$BACKPACK,OK,WAIT,$(yes DOWN | head -20 | tr '\n' ,)OK,DOWN,DOWN,DOWN,DOWN,OK,WAIT
    asked pairs_radio 'core on	backpack'; grep -q '^radio=1|' "$dir/pairs_radio/root/data/home/radios"
}
services() {    # Network on, its 5 GHz switch, start at power-on
    shots services WAIT,UP,RIGHT,OK,OK,DOWN,OK,DOWN,DOWN,DOWN,DOWN,RIGHT,WAIT
    asked services 'core on	network'; asked services 'core power_on	network	1'; asked services 'core set	network	hotspot_5g	on'
}
at_power_on() {  # on the page of every service; Screen mirroring to PC has it on at first
    shots at_power_on WAIT,UP,RIGHT,RIGHT,OK,DOWN,OK,WAIT,BACK,RIGHT,OK,DOWN,OK,WAIT,OK,WAIT,LEFT,WAIT,BACK,WAIT
    asked at_power_on 'core power_on	airdrop	1'; asked at_power_on 'core power_on	screencast	0'; asked at_power_on 'core power_on	screencast	1'
    [ "$(grep -c '^core power_on	screencast	0$' "$dir/at_power_on/root/asked")" = 2 ]
}
at_power_on_new() { shots at_power_on_new WAIT,LEFT,$NETWORK,DOWN,DOWN,DOWN,OK,DOWN,OK,WAIT; asked at_power_on_new 'core power_on	airplay	1'; }
services_new() {    # one that Home was never told about: last of Settings, Network; its switch, then its setting
    shots services_new WAIT,LEFT,$NETWORK,DOWN,DOWN,DOWN,OK,OK,DOWN,DOWN,RIGHT,WAIT
    asked services_new 'core on	airplay'; asked services_new 'core set	airplay	code	off'
}
services_many() {   # 17 of them: 16 are shown, the last of these can be switched on, and the log says that one is missing
    export HOME_MORE_SERVICES=13; shots services_many WAIT,LEFT,$NETWORK,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,DOWN,OK,OK,WAIT
    asked services_many 'core on	more11'; grep -q 'services: 1 left out' "$dir/services_many/root/data/tinkerglass/log/tinkerglass.log"
}
# Another program's picture (AirPlay, PC display) has the screen: Home is out of its way, then back on the page where it was
gone() { [ ! -e "$dir/$1/root/visible" ] || { echo "$1: it stayed over the picture"; return 1; }; }
stayed() { [ -e "$dir/$1/root/visible" ] || { echo "$1: it went away"; return 1; }; }
away() { shots away WAIT,LEFT,$NETWORK,DOWN,COVER,HIDDEN,UNCOVER,DOWN,DOWN,OK,OK,WAIT; gone away; asked away 'core on	airplay'; }
away_dead() { mkdir -p "$dir/away_dead/root/data/tinkerglass/run/display"; echo "1 alpha=0 keys=158" >"$dir/away_dead/root/data/tinkerglass/run/display/gui_hide"; shots away_dead WAIT,HIDDEN; stayed away_dead; }      # its program is dead
away_asks() { known away_asks 0 0 DJI123; shots away_asks DJI,COVER,HIDDEN,LEFT,OK,WAIT; stayed away_asks; saved away_asks 'last=none||mini'; }     # the question about an aircraft is answered first
away_quiet() { known away_quiet 0 0 DJI123; shots away_quiet WAIT,COVER,DJI,HIDDEN,UNCOVER; gone away_quiet; }          # and not asked over the picture
away_shown() { shots away_shown WAIT,COVER,SHOW,WAIT,HIDDEN; stayed away_shown; }                  # asked for over it
bare() {        # nothing installed, no core, no logs: Settings has what is left, and nothing breaks. General begins with Hold Back
    export HOME_BARE=1
    shots bare LEFT,OK,DOWN,BACK,DOWN,OK,OK,DOWN,RIGHT,BACK,DOWN,DOWN,RIGHT,BACK,DOWN,OK,OK,BACK,DOWN,OK,DOWN,OK,BACK,DOWN,OK,RIGHT,BACK,DOWN,OK,DOWN,BACK,WAIT
    saved bare hold=3; saved bare record=video
}
left_first() {  # into Recordings: Left as the first key goes back and leaves Auto-record as it is; after another key it changes the row, "SD card on USB plugged"
    in=LEFT,DOWN,DOWN,DOWN,RIGHT
    shots left_first $in,LEFT,UP,RIGHT,WAIT; [ ! -e "$dir/left_first/root/asked" ] || ! grep -qx 'tgd usb' "$dir/left_first/root/asked" || { echo "left_first: changed on the way in"; return 1; }
    ! grep -q '^record=' "$dir/left_first/root/data/home/aircraft" || { echo "left_first: Auto-record was changed on the way in"; return 1; }
    shots left_first $in,DOWN,LEFT,WAIT; [ "$(grep -cx 'tgd usb' "$dir/left_first/root/asked")" = 1 ]
}
record_there() {        # Auto-record in Settings, Recordings: the same value as with the receivers
    shots record_there LEFT,DOWN,DOWN,DOWN,OK,RIGHT,WAIT; saved record_there record=video
}
record_above() {        # and above the recordings, which "All recordings" opens
    shots record_above DOWN,DOWN,RIGHT,RIGHT,RIGHT,OK,UP,RIGHT,DOWN,BACK,WAIT; saved record_above record=video
}
restarts() {    # Power: Restart is asked for, Cancel first
    shots restarts LEFT,$POWER,OK,OK,OK,DOWN,OK,WAIT
    grep -qx reboot "$dir/restarts/root/data/tinkerglass/run/power.req"
}
rescues() {     # refused: nothing restarts. Then: asked for, and restarted
    p=LEFT,$POWER,DOWN,DOWN,OK,DOWN,OK,WAIT
    mkdir -p "$dir/rescues/root"; touch "$dir/rescues/root/no-rescue"
    shots rescues "$p"; [ ! -e "$dir/rescues/root/data/tinkerglass/run/power.req" ]
    rm "$dir/rescues/root/no-rescue"; shots rescues "$p"; asked rescues 'tgd rescue'; grep -qx reboot "$dir/rescues/root/data/tinkerglass/run/power.req"
    grep -q ' I home\[[0-9]*\] first picture$' "$dir/rescues/root/data/tinkerglass/log/tinkerglass.log"
}
dji_only() {    # not while an aircraft is armed
    p=LEFT,$POWER,DOWN,DOWN,DOWN,OK,DOWN,OK,WAIT
    shots dji_only "RIGHT,OK,WAIT,ARM,BACK,LEFT,$p"; [ ! -e "$dir/dji_only/root/data/tinkerglass/run/stop.req" ]
    rm "$dir/dji_only/root/data/analog/flying"; shots dji_only "$p"; grep -qx stop "$dir/dji_only/root/data/tinkerglass/run/stop.req"
}
hides() {       # the picture has the screen: keys do not reach it; Back brings it back; twice stops
    export HOME_HIDES=1
    shots hides RIGHT,OK,WAIT,SHOW,WAIT,DOWN; want hides analog
    ! grep -q 'screen' "$dir/hides/log"
}
hides_old() {   # asked while it is visible: does not count for the next picture
    export HOME_HIDES=1
    shots hides_old SHOW,RIGHT,OK,WAIT,HIDDEN,SHOW; want hides_old analog; [ ! -e "$dir/hides_old/root/visible" ]
}
hides_stop() { export HOME_HIDES=1; shots hides_stop RIGHT,OK,WAIT,SHOW,HOLD_BACK,WAIT,LEFT; want hides_stop none; }
hides_dies() { export HOME_HIDES=1; shots hides_dies RIGHT,OK,WAIT,CRASH,WAIT,CRASH,RIGHT,OK,RIGHT,OK,WAIT,SHOW; want hides_dies fpvos; }     # Home shows itself with the question
settings() {    # Left opens them; Status, About, and Logs with a line in full, both in General, open and close
    d=DOWN,DOWN,DOWN,DOWN,DOWN
    shots settings LEFT,OK,WAIT,$d,OK,DOWN,BACK,DOWN,DOWN,DOWN,DOWN,OK,UP,OK,$d,BACK,UP,OK,RIGHT,DOWN,RIGHT,DOWN,RIGHT,DOWN,OK,BACK,BACK,BACK,BACK,RIGHT,OK,WAIT; want settings analog
}
# A paired aircraft is switched on (page_seen.c). The list's DJI aircraft is known by a number: DJI123 is the one that comes
known() {       # <flow> <connect by itself> <not before> <number>
    mkdir -p "$dir/$1/root/data/home"
    printf 'craft=none||mini\npaired=%s|%s|%s\ncraft=analog|R5|Swift 75\ncraft=fpvos|CH 15|Martin\n' "$2" "$3" "$4" >"$dir/$1/root/data/home/aircraft"
}
apart() { ! grep -qx 'last=none||mini' "$dir/$1/root/data/home/aircraft" || { echo "$1: it connected"; return 1; }; }
seen_ok() { known seen_ok 0 0 DJI123; shots seen_ok DJI,OK,OK,LEFT,OK,WAIT; saved seen_ok 'last=none||mini'; }   # OK alone does nothing
seen_ignore() { known seen_ignore 0 0 DJI123; shots seen_ignore DJI,BACK,WAIT,LEFT; apart seen_ignore; }        # its link stays
# Ignore is about connecting now. The aircraft stays in the list as it was, and pressed there it connects at once
unmarked() { grep '^craft\|^paired' "$dir/$1/root/data/home/aircraft" | cmp - "$dir/$1/before" || { echo "$1: the list has changed"; return 1; }; }
before() { grep '^craft\|^paired' "$dir/$1/root/data/home/aircraft" >"$dir/$1/before"; }
ignore_dji() { known ignore_dji 0 0 DJI123; before ignore_dji; shots ignore_dji DJI,BACK,WAIT,OK,WAIT; saved ignore_dji 'last=none||mini'; unmarked ignore_dji; }
ignore_fpvos() {
    can_look ignore_fpvos; echo a1b2c3d4 >"$dir/ignore_fpvos/root/air"; sed -i.old 's/^craft=fpvos.*/&\npaired=0|0|a1b2c3d4/' "$dir/ignore_fpvos/root/data/home/aircraft"; before ignore_fpvos
    shots ignore_fpvos WAIT,WAIT,BACK,WAIT,RIGHT,RIGHT,OK,WAIT; want ignore_fpvos fpvos; up ignore_fpvos; unmarked ignore_fpvos
}
ignore_who() { strangers ignore_who; before ignore_who; shots ignore_who DJI,BACK,WAIT,OK,WAIT; saved ignore_who 'last=none||mini'; unmarked ignore_who; }
seen_again() { known seen_again 0 0 DJI123; shots seen_again DJI,BACK,GONE,DJI,LEFT,OK,WAIT; saved seen_again 'last=none||mini'; }      # it was away: asked again
seen_later() {      # an hour, kept in the file
    known seen_later 0 0 DJI123; shots seen_later DJI,RIGHT,OK,GONE,DJI,WAIT; apart seen_later
    grep -q '^paired=0|1[0-9]*|DJI123$' "$dir/seen_later/root/data/home/aircraft"
}
seen_still() { known seen_still 0 $(($(date +%s) + 1800)) DJI123; shots seen_still DJI,BACK,WAIT; apart seen_still; }    # after a restart of Home too: not asked
seen_self() { known seen_self 1 0 DJI123; shots seen_self DJI,WAIT; saved seen_self 'last=none||mini'; }
seen_other() { known seen_other 1 0 DJI999; shots seen_other DJI,WAIT; apart seen_other; }                              # not one of the list
# "Is this ...?": two DJI aircraft that nobody has told apart yet. Left goes to the first answer, Right to the last
strangers() { mkdir -p "$dir/$1/root/data/home"; printf 'craft=none||mini\ncraft=none||maxi\ncraft=analog|R5|Swift 75\n' >"$dir/$1/root/data/home/aircraft"; }
tied() { tr '\n' ' ' <"$dir/$1/root/data/home/aircraft" | grep -q "craft=none||$2 paired=[01]|[0-9]*|$3 " || { echo "$1: $2 is not $3:"; cat "$dir/$1/root/data/home/aircraft"; return 1; }; }
untied() { ! grep -q '|DJI' "$dir/$1/root/data/home/aircraft" || { echo "$1: tied"; return 1; }; }
who_yes() { strangers who_yes; shots who_yes DJI,LEFT,OK,WAIT,LEFT,OK,WAIT; tied who_yes mini DJI123; saved who_yes 'last=none||mini'; }     # then the usual question
who_no() { strangers who_no; shots who_no DJI,DOWN,OK,WAIT,LEFT,OK,WAIT; tied who_no maxi DJI123; ! grep -q 'mini.*DJI' "$dir/who_no/root/data/home/aircraft"; }
who_both() { strangers who_both; shots who_both DJI,LEFT,OK,WAIT,BACK,GONE,DJI2,LEFT,OK,WAIT; tied who_both mini DJI123; tied who_both maxi DJI456; }
who_none() { strangers who_none; shots who_none DJI,DOWN,OK,WAIT,DOWN,OK,WAIT,LEFT,OK,WAIT; untied who_none; apart who_none; }   # no to both: not asked again, LEFT and OK are the page's
who_later() { strangers who_later; shots who_later DJI,BACK,WAIT; untied who_later; }
who_again() { strangers who_again; shots who_again DJI,RIGHT,OK,GONE,DJI,LEFT,OK,WAIT; tied who_again mini DJI123; }     # put off until it has gone
who_gone() { strangers who_gone; shots who_gone DJI,LEFT,GONE,OK,WAIT; untied who_gone; }        # it goes while it is asked
who_swap() { strangers who_swap; shots who_swap DJI,LEFT,DJI2,OK,WAIT; untied who_swap; }        # another one comes while it is asked: OK is not for that one
who_late() { strangers who_late; shots who_late DJI,OK,OK; untied who_late; }                    # OK alone does nothing
who_armed() { strangers who_armed; shots who_armed ARM,DJI,SHOW,LEFT,OK,WAIT; untied who_armed; }
seen_armed() { known seen_armed 1 0 DJI123; shots seen_armed ARM,DJI,SHOW,WAIT; apart seen_armed; }
seen_busy() { known seen_busy 1 0 DJI123; shots seen_busy RIGHT,OK,WAIT,BACK,DJI,WAIT; want seen_busy analog; }         # never over a receiver that runs
can_look() { known "$1" 0 0 DJI123; mkdir -p "$dir/$1/root/vendor/tinkerglass/current/mods/fpvos/assets"; echo 1 >"$dir/$1/root/vendor/tinkerglass/current/mods/fpvos/assets/probe.txt"; }
looks() { can_look looks; echo a1b2c3d4 >"$dir/looks/root/air"; shots looks WAIT,WAIT,LEFT,OK,WAIT; want looks fpvos; up looks; saved looks 'paired=0|0|a1b2c3d4'; grep -q 'mhz=5839 ' "$dir/looks/root/run/radio/seen"; }
looks_none() {      # once, not again by itself
    can_look looks_none; shots looks_none WAIT,WAIT,KEEP,WAIT,WAIT; want looks_none none
    grep -q '^end=nothing' "$dir/looks_none/root/run/radio/seen"; cmp "$dir/looks_none/root/run/radio/want.kept" "$dir/looks_none/root/run/radio/want"
}
looks_alone() {     # Settings, Receivers, fpvOS: without a drone of it in the list, on its own channel. One that is there is heard
    can_look looks_alone; sed -i.old '/^craft=fpvos/d' "$dir/looks_alone/root/data/home/aircraft"; echo a1b2c3d4 >"$dir/looks_alone/root/air"
    shots looks_alone LEFT,DOWN,OK,DOWN,DOWN,DOWN,OK,$(yes DOWN | head -30 | tr '\n' ,)UP,OK,WAIT,WAIT
    grep -q '^end=ok' "$dir/looks_alone/root/run/radio/seen"; grep -q 'mhz=0 ' "$dir/looks_alone/root/run/radio/seen"; want looks_alone none
}
looks_cut() { can_look looks_cut; shots looks_cut RIGHT,OK,WAIT,WAIT; want looks_cut analog; up looks_cut; }            # the user's choice comes first
# The radio is taken from a DJI aircraft only when the user says that it is disarmed. Back first: not now, to "Is this ...?"
untouched() { [ ! -e "$dir/$1/root/run/radio/want" ] || want "$1" none; }
ground_cancel() { shots ground_cancel DJI,BACK,RIGHT,OK,OK,WAIT; untouched ground_cancel; }              # Cancel is in focus
ground_back() { shots ground_back DJI,BACK,RIGHT,OK,RIGHT,BACK,WAIT; untouched ground_back; }
ground_yes() { shots ground_yes DJI,BACK,RIGHT,OK,RIGHT,OK,WAIT; want ground_yes analog; up ground_yes; }
ground_lost() { shots ground_lost LOST,RIGHT,OK,OK,WAIT; untouched ground_lost; }
# A loss, or an aircraft that was switched off after landing: one question, and none after the answer. A second one would keep the receiver off: Cancel is in focus
ground_once() { shots ground_once LOST,RIGHT,OK,RIGHT,OK,WAIT,HOLD_BACK,WAIT,RIGHT,OK,WAIT; want ground_once fpvos; up ground_once; }       # stopped, then the next one in the row
ground_next() { shots ground_next LOST,RIGHT,OK,RIGHT,OK,WAIT,HOLD_BACK,WAIT,LOST2,RIGHT,OK,OK,WAIT; want ground_next none; }       # the next loss has its own
ground_again() {        # Home itself starts again after the answer: not asked once more; after the next loss it is
    export HOME_THEN=RIGHT,OK,WAIT; shots ground_again LOST,RIGHT,OK,RIGHT,OK,WAIT,HOLD_BACK,WAIT; up ground_again
    export HOME_THEN=LOST2,RIGHT,OK,OK,WAIT; shots ground_again LOST,RIGHT,OK,RIGHT,OK,WAIT,HOLD_BACK,WAIT; want ground_again none
}
# "Search for fpvOS", held on a drone of it: the same question, and with the answer it goes on. Home keeps the answer as a file, for the receivers
LOOK=RIGHT,RIGHT,HOLD@OK,WAIT,LET,DOWN,DOWN,DOWN,OK
ground_look_no() { can_look ground_look_no; shots ground_look_no LOST,$LOOK,OK,WAIT; untouched ground_look_no; [ ! -e "$dir/ground_look_no/root/run/radio/answered" ]; }
ground_look_yes() {
    can_look ground_look_yes; shots ground_look_yes LOST,$LOOK,RIGHT,OK,WAIT,WAIT
    grep -q '^end=nothing' "$dir/ground_look_yes/root/run/radio/seen"; grep -qx "boot=$(cat "$dir/ground_look_yes/root/boot_id")" "$dir/ground_look_yes/root/run/radio/answered"; grep -qx lost=1 "$dir/ground_look_yes/root/run/radio/answered"
}
ground_back_on() { shots ground_back_on LOST,RIGHT,OK,RIGHT,DJI,OK,WAIT; untouched ground_back_on; }     # it came back while the question was there: another question, Cancel in focus
ground_time() { shots ground_time LOST,RIGHT,OK,RIGHT,GONE,OK,WAIT; want ground_time analog; up ground_time; [ ! -e "$dir/ground_time/root/run/radio/answered" ]; }     # its time is over while the question is there: it goes on, and nothing was answered
ground_power() {        # the same before a restart; one more lost while the question was there is asked about, too
    p=LEFT,$POWER,OK; shots ground_power "LOST,$p,DOWN,LOST2,OK,WAIT"; [ ! -e "$dir/ground_power/root/data/tinkerglass/run/power.req" ]
    shots ground_power "LOST,$p,DOWN,LOST2,OK,DOWN,OK,WAIT"; grep -qx reboot "$dir/ground_power/root/data/tinkerglass/run/power.req"
}
ground_mute() { shots ground_mute MUTE,RIGHT,OK,OK,WAIT; untouched ground_mute; }                   # nobody knows: asked too
ground_gone() { shots ground_gone DJI,GONE,RIGHT,OK,WAIT; want ground_gone analog; up ground_gone; }        # switched off after landing: not asked
ground_scan() { shots ground_scan DJI,BACK,DOWN,RIGHT,OK,OK,WAIT; untouched ground_scan; }
ground_scans() { shots ground_scans DJI,BACK,DOWN,RIGHT,OK,RIGHT,OK,WAIT,LEFT; grep -q '^5865 ' "$dir/ground_scans/root/run/radio/levels"; }
ground_crash() { shots ground_crash DJI,BACK,RIGHT,OK,RIGHT,OK,WAIT,CRASH,WAIT; want ground_crash analog; up ground_crash; }     # brought back without a question
ground_armed() { shots ground_armed DJI,BACK,ARM,WAIT,SHOW,RIGHT,OK,RIGHT,OK,WAIT; untouched ground_armed; }       # refused, not asked
ground_resume() {
    mkdir -p "$dir/ground_resume/root/data/home"; printf 'resume=1\nlast=analog|F4|\ncraft=analog|F4|x\n' >"$dir/ground_resume/root/data/home/aircraft"
    export HOME_LINKED=1; shots ground_resume WAIT,WAIT; untouched ground_resume
}
looks_old() { known looks_old 0 0 DJI123; shots looks_old WAIT,WAIT; untouched looks_old; }        # an fpvOS that cannot look
ground_look_lost() { can_look ground_look_lost; shots ground_look_lost LOST,WAIT,BACK,WAIT; untouched ground_look_lost; }
ground_look() { can_look ground_look; export HOME_LINKED=1; shots ground_look WAIT,BACK,WAIT; untouched ground_look; }
# A DJI aircraft is armed: Home never keeps its picture away, and the radio stays as it is (every page: rust/app/src/walk_test.rs)
in_flight() { export HOME_HIDES=1; shots "$1" "$2,HIDDEN"; gone "$1"; untouched "$1"; }
flight_itself() { in_flight flight_itself LEFT,DOWN,OK,FLY; }                    # it goes by itself, out of Settings too
flight_stays() { export HOME_HIDES=1; shots flight_stays FLY,SHOW,WAIT,HIDDEN; stayed flight_stays; }        # opened in flight: until Back
flight_back() { in_flight flight_back FLY,SHOW,BACK; }
flight_again() { in_flight flight_again FLY,SHOW,BACK,WAIT,SHOW,BACK; }
flight_tile() { in_flight flight_tile FLY,SHOW,DOWN,OK; }
flight_craft() { known flight_craft 0 0 DJI123; in_flight flight_craft FLY,SHOW,OK; }
flight_held() { in_flight flight_held FLY,SHOW,EXIT; }
flight_settings() { in_flight flight_settings FLY,SHOW,LEFT,DOWN,OK,BACK,BACK,BACK; }      # out of a section, out of the list, off the first page
flight_asked() { in_flight flight_asked DJI,BACK,RIGHT,OK,FLY; }                # the question about the radio
flight_stopped() { export HOME_HIDES=1; shots flight_stopped RIGHT,OK,WAIT,SHOW,HOLD_BACK,WAIT,FLY,HIDDEN; gone flight_stopped; want flight_stopped none; }
flight_ours() { export HOME_HIDES=1; shots flight_ours RIGHT,OK,WAIT,FLY,WAIT,HIDDEN,SHOW,WAIT,HIDDEN; stayed flight_ours; want flight_ours analog; up flight_ours; }   # a receiver of ours goes on, and Home over it is the user's
flight_mute() { in_flight flight_mute MUTE,BACK; }                              # nobody knows: the picture wins
flight_scan() { export HOME_HIDES=1; shots flight_scan DOWN,RIGHT,OK,WAIT,FLY,WAIT,HIDDEN; gone flight_scan; want flight_scan none; }      # a scan of ours gives the radio back, too
flight_quiet() { in_flight flight_quiet FLY,SHOW,BACK,SHOW,SHOW; }              # more presses than one: the picture stays
flight_ground() { export HOME_HIDES=1; shots flight_ground DJI,BACK,BACK,SHOW,WAIT,HIDDEN; stayed flight_ground; }  # not armed: at once
flight_none() { export HOME_HIDES=1; shots flight_none WAIT,BACK,WAIT,HIDDEN; stayed flight_none; }     # surely no aircraft: Home stays
held() { shots held EXIT,WAIT,EXIT,RIGHT,OK,WAIT; want held analog; }     # Back held does not close it
resume_on() { shots resume_on UP,OK; saved resume_on resume=1; }
plays() { shots plays DOWN,DOWN,OK,BACK,LEFT,OK,BACK,RIGHT,RIGHT,RIGHT,RIGHT,OK,DOWN,OK,BACK,BACK; [ ! -e "$dir/plays/root/run/radio/want" ] || want plays none; }
random() {      # nothing it is told may crash it
    keys=$(awk -v seed="$1" 'BEGIN { srand(seed); split("UP DOWN LEFT RIGHT OK OK OK BACK TIMEOUT", k, " "); for (i = 0; i < 400; i++) printf "%s,", k[int(rand() * 9) + 1] }')
    SIM_OUT="$dir/random$1" timeout 90 sh "$sim" keys "$keys" >"$dir/random$1/log" 2>&1 || { echo "random $1:"; cat "$dir/random$1/log"; return 1; }
}

# A few at once: each is a whole home screen with the sanitizers, and somebody works on this machine
AT_ONCE=${AT_ONCE:-6}
bad=0
pids=
running=0
collect() { for p in $pids; do wait "$p" || bad=$((bad + 1)); done; pids=; running=0; }
begin() {       # <folder> <what to run>
    prepare "$1"; shift
    (set -e; "$@"; echo "  $*: ok") & pids="$pids $!"
    running=$((running + 1))
    [ "$running" -lt "$AT_ONCE" ] || collect
}
# Long ones together, so that no round waits for one
[ -z "${ONLY:-}" ] || { for t in $ONLY; do begin $t $t; done; collect; echo "flow: $bad failed"; exit $bad; }     # ONLY="dies stops": just these
for t in pairs_button pairs_done flying late_up screen_there screen_waits screen_never scan_fpvos menu_back switches goes_on back_goes back_first back_armed scan_other scan_pick scan_left scans stops stops_down stops_empty stops_not stops_air stops_home stops_early stops_twice stops_old edits keeps types lends pairs_radio services services_new services_many at_power_on at_power_on_new away away_dead away_asks away_quiet away_shown bare left_first record_there record_above restarts rescues dji_only settings hides hides_old hides_stop hides_dies held cancels goes_along dies dies_kept dies_back dies_linked dies_twice dies_again dies_cancel dies_away dies_armed leaves pairs pairs_not lacks lacks_other lacks_all lacks_scan lacks_resume refuses says_why tunes seen_ok seen_ignore ignore_dji ignore_fpvos ignore_who seen_again seen_later seen_still seen_self seen_other seen_armed seen_busy who_yes who_no who_both who_none who_later who_again who_gone who_swap who_late who_armed looks looks_none looks_alone looks_cut looks_old ground_cancel ground_back ground_yes ground_lost ground_once ground_next ground_again ground_back_on ground_time ground_power ground_mute ground_gone ground_scan ground_scans ground_crash ground_armed ground_resume ground_look ground_look_lost ground_look_no ground_look_yes plays armed flight_itself flight_stays flight_ours flight_back flight_again flight_tile flight_craft flight_held flight_settings flight_asked flight_stopped flight_mute flight_none flight_scan flight_quiet flight_ground resumes once resume_on last_craft last_tuned last_crash last_bar last_fpvos last_picked last_scan last_dji last_linked last_unheard last_refused press_before press_fpvos press_hdzero press_held moved moved_back moved_next hidden_tile press_last press_linked press_never press_next press_usual begin_scan begin_back begin_pick begin_drone begin_broken begin_dies begin_on; do begin $t $t; done
for s in 1 2 3 4; do begin random$s random $s; done
collect
echo "flow: $bad failed"
[ "$bad" = 0 ]
