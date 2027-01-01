#!/bin/sh
# `home --settings`, which Left starts over DJI's screen and over a picture: Settings opens, and Back goes to where the user was.
#   open_flow.sh <empty folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dir=$1
mkdir -p "$dir/built"
export HOME_HIDES=1
SIM_OUT="$dir/built" sh "$here/../sim/run.sh" build
fail() { echo "$1"; exit 1; }

# <name> <argument of Home> <file in root, or -> <keys>. Home gets the argument through a small program in its place, and what that is told
drive() {        # bash: another shell gives a program in the background no input
    mkdir -p "$dir/$1/root"; cp "$dir/built/home" "$dir/$1/real"
    [ "$3" = - ] || touch "$dir/$1/root/$3"
    printf '#!/bin/bash\n[ -e "%s/ran" ] && exec "%s/real" --settings\ntouch "%s/ran"\n"%s/real" %s <&0 &\ntrap "kill $!" TERM\nwait $!\ntouch "%s/ended"\n' "$dir/$1" "$dir/$1" "$dir/$1" "$dir/$1" "$2" "$dir/$1" >"$dir/$1/home"
    chmod +x "$dir/$1/home"
    SIM_OUT="$dir/$1" timeout 120 sh "$here/../sim/run.sh" drive "$4" >"$dir/$1/log" 2>&1 || { cat "$dir/$1/log"; exit 1; }
    ! grep -E 'runtime error|AddressSanitizer' "$dir/$1/log" || exit 1
}
volume() { grep -qsx "volume=$2" "$dir/$1/root/data/tinkerglass/config/home.conf"; }

# started over DJI's screen: Settings is open (the volume is changed there); Back ends Home, so the last buttons reach nobody
drive dji --settings - DOWN,DOWN,DOWN,DOWN,OK,DOWN,OK,DOWN,RIGHT,BACK,BACK,BACK,DOWN,DOWN,DOWN,DOWN,OK,DOWN,OK,DOWN,RIGHT,WAIT
volume dji 60 || fail "dji: Settings did not open, or Back stayed in Home"
# over a picture: the second one asks (SHOW), the first opens Settings; Back: the picture. Only there a second SHOW is read and taken away
drive live "" - RIGHT,OK,WAIT,SHOW,WAIT,DOWN,DOWN,DOWN,DOWN,OK,DOWN,OK,DOWN,RIGHT,BACK,BACK,BACK,WAIT,SHOW,WAIT
volume live 60 || fail "live: Settings did not open"
grep -qx source=analog "$dir/live/root/run/radio/want" || fail "live: the receiver was stopped"
[ ! -e "$dir/live/root/run/home/show" ] || fail "live: Back did not go to the picture"
echo "open: 5 checks, 0 failed"
