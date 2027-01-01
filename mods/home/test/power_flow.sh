#!/bin/sh
# The Power page near an aircraft: refused while one is armed, asked with Cancel in focus while nobody can say that it is not.
#   [AT_ONCE=4] power_flow.sh <empty folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dir=$1
most=${AT_ONCE:-4}
mkdir -p "$dir"
SIM_OUT="$dir/built" sh "$here/../sim/run.sh" build
power=LEFT,DOWN,DOWN,DOWN,DOWN,DOWN,OK        # the last of six sections, as no drone's settings are there; upwards the list does not go around

row() { case $1 in restart) echo OK ;; off) echo DOWN,OK ;; rescue) echo DOWN,DOWN,OK ;; dji) echo DOWN,DOWN,DOWN,OK ;; esac; }
done_() {     # what was asked of the system, in one word
    r="$dir/$1/root"
    if grep -qs '^tgd rescue$' "$r/asked"; then echo rescue
    elif [ -e "$r/data/tinkerglass/run/stop.req" ]; then echo dji
    elif [ -e "$r/data/tinkerglass/run/power.req" ]; then sed 's/^reboot$/restart/' "$r/data/tinkerglass/run/power.req"
    else echo nothing; fi
}
# <name> <keys before> <row> <keys on the question> <what is to be done>
check() {
    mkdir -p "$dir/$1"; cp "$dir/built/home" "$dir/$1/home"
    SIM_OUT="$dir/$1" timeout 120 sh "$here/../sim/run.sh" drive "${2:+$2,}$power,$(row "$3"),$4,WAIT" >"$dir/$1/log" 2>&1 || { cat "$dir/$1/log"; echo "$1: ended badly" >"$dir/$1.bad"; return; }
    did=$(done_ "$1")
    [ "$did" = "$5" ] || echo "$1: $did, not $5" >"$dir/$1.bad"
}
n=0
try() { check "$@" & n=$((n + 1)); [ $((n % most)) != 0 ] || wait; }
# BACK after DJI: "Is this ...?" is put off (page_seen.c), it is not what is tested here
for what in restart off rescue dji; do
    try "free_$what" "" $what DOWN,OK $what
    try "armed_$what" ARM $what DOWN,OK nothing
    try "linked_armed_$what" DJI,BACK,ARM $what DOWN,OK nothing
    try "linked_cancel_$what" DJI,BACK $what OK nothing
    try "unknown_cancel_$what" MUTE $what OK nothing
    try "unknown_yes_$what" MUTE $what DOWN,OK $what
done
try linked_yes DJI,BACK restart DOWN,OK restart
try lost_cancel LOST restart OK nothing
try links_meanwhile "" restart DOWN,DJI,BACK,OK nothing      # it linked after the question: asked again, about the aircraft
try links_meanwhile_yes "" restart DOWN,DJI,BACK,OK,DOWN,OK restart
try arms_meanwhile DJI,BACK restart DOWN,ARM,OK nothing
wait
cat "$dir"/*.bad 2>/dev/null && exit 1
echo "power: $n checks, 0 failed"
