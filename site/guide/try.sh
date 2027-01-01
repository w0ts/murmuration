#!/bin/sh
# Tries a receiver without goggles and without a video transmitter. This script plays Home: it writes run/radio/want and looks at what comes.
#   sh site/guide/try.sh [receiver.c] [receiver.txt]      macOS or Linux, with a C compiler. All its files are in out/guide
# SPDX-License-Identifier: AGPL-3.0-or-later
set -eu
here=$(cd "$(dirname "$0")" && pwd)
code=${1:-$here/receiver.c}
about=${2:-$here/receiver.txt}
top=$(cd "$here/../.." && pwd)
root=$top/out/guide/root
program=$top/out/guide/receiver

bad() { echo "WRONG: $1" >&2; exit 1; }
ok() { echo "ok     $1"; }

# receiver.txt: the limits of Home and of the services
LC_ALL=C awk '
    function no(what) { print "WRONG: receiver.txt: " what; wrong = 1 }
    { at = index($0, "="); if (!at) next; k = substr($0, 1, at - 1); v = substr($0, at + 1); n[k]++ }
    k == "receiver" && v != "1" { no("receiver is not 1") }
    k == "source" && (length(v) > 15 || v == "none") { no("source is none, or longer than 15 bytes") }
    k == "name" && length(v) > 23 { no("name is longer than 23 bytes") }
    k == "help" && length(v) > 90 { no("help is longer than 90 bytes") }
    k ~ /^(source|name|help|usual|lock)$/ && v ~ /^ *$/ { no(k " is empty") }
    k ~ /^(source|name|usual|channel)$/ && v ~ /[|]/ { no(k " has a | in it") }
    k == "dir" && (v !~ /^(run|data)\/[^\/.][^\/]*$/ || v == "run/radio") { no("dir is not one folder of your own below run/ or data/") }
    k == "lock" && (v ~ /\// || v == "." || v == "..") { no("lock is not the name of a file") }
    k == "usual" { usual = v }
    k == "row" { if (!inrow) no("a row without channels"); inrow = 0 }
    k == "channel" {
        mhz = v; sub(/.* /, "", mhz); label = substr(v, 1, length(v) - length(mhz) - 1); inrow = 1
        if (label ~ /^ *$/ || length(label) > 7 || label in seen) no("channel " v ": the label is missing, longer than 7 bytes, or there twice")
        if (mhz !~ /^[0-9]+$/ || mhz < 5470 || mhz > 5969) no("channel " v ": not 5470 to 5969 MHz")
        seen[label] = 1
    }
    END {
        count = split("receiver source name help dir lock usual", once, " ")
        for (i = 1; i <= count; i++) if (n[once[i]] != 1) no(once[i] " is missing, or there twice")
        if (!n["channel"]) no("no channel")
        if (!inrow) no("a row without channels")
        if (n["channel"] > 64) no("more than 64 channels")
        if (!(usual in seen)) no("usual is not a channel of the list")
        exit wrong
    }' "$about" || exit 1
[ "$(wc -c <"$about")" -le 4096 ] || bad "receiver.txt is longer than 4096 bytes"
ok "receiver.txt"
me=$(sed -n 's/^source=//p' "$about")
folder=$(sed -n 's/^dir=//p' "$about")
dir=$root/$folder
lock=$dir/$(sed -n 's/^lock=//p' "$about")

rm -rf "$top/out/guide"
mkdir -p "$root/run/radio" "$dir"
echo made-up-start >"$root/boot_id"
echo dji >"$dir/chip"
cc -std=gnu11 -D_GNU_SOURCE -Wall -Wextra -Werror -I"$top/forks/analog" -DRADIO_ROOT="\"$root\"" -DRADIO_HOME_DIR="\"$root\"" \
    -DRADIO_BOOT_ID="\"$root/boot_id\"" -DHANGS_RUN_MS=3000 -DHANGS_STOCK_MS=10000 -o "$program" "$code"

cat >"$top/out/guide/lock.c" <<'END'
/* lock free <file>: 0 when nobody holds it     lock hold <file>: half a second, as Home does when it looks */
#include <fcntl.h>
#include <sys/file.h>
#include <unistd.h>
int main(int n, char **arg) {
    const int fd = n == 3 ? open(arg[2], O_RDONLY | O_CREAT, 0644) : -1;
    if (fd < 0 || flock(fd, LOCK_SH | LOCK_NB) != 0) return 1;
    if (arg[1][0] == 'h') usleep(500000);
    return 0;
}
END
cc -o "$top/out/guide/lock" "$top/out/guide/lock.c"

n=0
up=0
want() {    # want <source> <channel> <MHz>
    n=$((n + 1))
    printf 'boot=made-up-start\nseq=%s\nsource=%s\nup=%s\nchannel=%s\nmhz=%s\n' $n "$1" $up "$2" "$3" >"$root/want.tmp"
    mv "$root/want.tmp" "$root/run/radio/want"
}
has() { grep -qx "$2" "$root/$1" 2>/dev/null; }
at() { sed -n 's/^at=//p' "$root/run/radio/status"; }
is_back() { has "$folder/chip" dji && [ ! -e "$dir/radio" ]; }
is_off() { is_back && [ ! -e "$root/run/radio/status" ] && [ ! -e "$root/run/radio/signs" ]; }
runs() { pgrep -f "^$program run\$" >/dev/null; }
crash() { pkill -9 -f "^$program run\$"; }
free() { "$top/out/guide/lock" free "$lock"; }
held() { ! free; }
stands() { [ -e "$dir/radio" ] && ! has "$folder/chip" dji; }
break_chip() { mv "$dir/chip" "$dir/chip.was"; mkdir "$dir/chip"; : >"$dir/chip/x"; }     # every write to the radio fails
mend_chip() { rm -r "$dir/chip"; mv "$dir/chip.was" "$dir/chip"; }
start_watch() { ("$program" watch & echo $! >"$top/out/guide/watch.pid"); watch=$(cat "$top/out/guide/watch.pid"); }
end_watch() { kill -9 "$watch"; }
most=80
comes() {   # comes <what it is> <command...>: within 8 s
    what=$1; shift
    i=0
    while [ $i -lt $most ]; do
        if "$@"; then ok "$what"; return; fi
        sleep 0.1; i=$((i + 1))
    done
    bad "$what: not in time. Look into out/guide/root"
}

watch=
other=
trap 'kill -9 $watch $other 2>/dev/null || :; pkill -9 -f "^$program (run|stock)\$" || :' EXIT
start_watch

sleep 1
runs && bad "it started, and nobody asked for it"
ok "nothing starts by itself"
"$top/out/guide/lock" hold "$lock" &     # Home looks who runs, just now
want "$me" "CH 1" 5745
comes "start: our program is on the radio" has "$folder/chip" "mine 5745"
comes "the note that the radio is ours" has "$folder/radio" made-up-start
held || bad "the lock of receiver.txt is not held"
ok "the lock"
comes "status" has run/radio/status "source=$me"
grep -q '^armed=0' "$root/run/radio/status" && bad "armed=0 in the status, and nobody knows that"
comes "signs" has run/radio/signs "source=$me"
first=$(at); sleep 3
[ "$(at)" -gt "$first" ] || bad "status is not written again"
ok "status is written again and again"
want "$me" "CH 2" 5785
comes "another channel" has "$folder/chip" "mine 5785"
want "$me" "CH 9" 5785
comes "another name on the same frequency" has run/radio/status "channel=CH 9"
break_chip
want "$me" "CH 1" 5745
comes "a channel that fails: said, and the old one goes on" has run/radio/why stays=1
has run/radio/status "channel=CH 9" || bad "the status names a channel that is not on"
want none - 0
sleep 2
[ -e "$dir/radio" ] || bad "the note is gone, and DJI's radio is not back"
ok "DJI's radio does not come back: the note stays"
mend_chip
comes "stop: DJI's radio is back" is_off
free || bad "the lock is still held"
echo other >"$dir/chip"
"$program" stock || bad "stock, with nothing to give back, fails"
has "$folder/chip" other || bad "stock touched a radio that is not ours"
ok "stock: no note, and it touches nothing"
echo dji >"$dir/chip"

want "$me" "CH 1" 5745
comes "start again" has "$folder/chip" "mine 5745"
crash
sleep 2
runs && bad "after a crash it started, and nobody asked for it"
stands || bad "after a crash the radio does not wait for Home"
ok "crash: the note stays, and the radio waits for Home"
want "$me" "CH 1" 5745
comes "Home asks again, and it runs" runs
comes "and is on the radio" has run/radio/status "channel=CH 1"
echo 1 >"$root/run/radio/flying"    # a DJI drone is linked and armed
crash
want another "CH 1" 5745
sleep 2
"$program" stock || :
stands || bad "the radio was reset under an armed DJI drone"
ok "crash, and a DJI drone is armed: the radio is left alone"
rm "$root/run/radio/flying"
comes "disarmed, and another receiver is wanted: DJI's radio is back" is_off

want "$me" "CH 1" 5745
comes "start once more" has run/radio/status "source=$me"
pkill -STOP -f "^$program run\$"
want none - 0
most=300
comes "it hangs: ended, and DJI's radio is back" is_off
most=80

want "$me" "CH 1" 5745
comes "start for the next one" has run/radio/status "source=$me"
pkill -STOP -f "^$program run\$"
(sleep 60 & echo $! >"$top/out/guide/other.pid"); other=$(cat "$top/out/guide/other.pid")
printf '%10d run  \n' "$other" >"$lock"     # an old number, and another program has it now
want none - 0
sleep 5
kill -0 "$other" 2>/dev/null || bad "another program was ended: the number in the lock's file was not checked"
ok "an old number in the lock's file: nobody else is ended"
kill "$other"
pkill -CONT -f "^$program run\$"
comes "and it ends by itself" is_off

want "$me" "CH 1" 5745
comes "start with a slow radio" has run/radio/status "source=$me"
: >"$dir/slow"; : >"$dir/loads"
want none - 0
most=300
comes "a slow way back is let finish" is_off
most=80
[ "$(wc -l <"$dir/loads")" -eq 1 ] || bad "the way back was killed, or began more than once"
for word in "" x; do      # the second time the lock's file does not say who it is
    want "$me" "CH 1" 5745
    comes "start, to ask again while the radio goes back" has run/radio/status "source=$me"
    crash
    want none - 0
    sleep 2
    [ -z "$word" ] || echo $word >"$lock"
    held || bad "stock does not hold the lock"
    want "$me" "CH 2" 5785
    comes "asked for while the radio goes back: starts after it" has run/radio/status "channel=CH 2"
    want none - 0
    most=300
    comes "stop" is_off
    most=80
done
rm "$dir/slow"

want "$me" "CH 1" 5745
comes "start before all is dead" has run/radio/status "source=$me"
end_watch
crash
"$program" stock || bad "stock fails when everything else is dead"
is_off || bad "stock did not give the radio back"
ok "everything is dead: stock alone gives DJI its radio back"
up=1
want "$me" "CH 1" 5745
start_watch
sleep 2
runs && bad "up=1 after a restart of DJI's user interface: it started"
ok "DJI's user interface starts again: nothing starts by itself"
up=0

echo 1 >"$root/run/radio/flying"
want "$me" "CH 1" 5745
comes "DJI drone armed: refused, with the reason" has run/radio/why "why=Drone armed"
is_back || bad "the radio was taken from an armed drone"
ok "DJI drone armed: the radio was not touched"
echo "All right."
