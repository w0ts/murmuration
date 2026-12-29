#!/bin/sh
# The networks the goggles know, from a computer with the goggles on its USB:
#   sh wifi.sh add "<name>" [24|5low|5|both]     asks for the password, or takes one line of input; an empty one: open
#   sh wifi.sh forget "<name>"
#   sh wifi.sh list
# The password is never on a command line. Tinkerglass has to run; Network may be on or off.
set -eu
usage() { sed -n '2,5s/^# *//p' "$0" >&2; exit 2; }
quoted() { printf "'%s'" "$(printf %s "$1" | sed "s/'/'\\\\''/g")"; }
[ $# -ge 1 ] || usage
what=$1; shift
case $what in
    add) [ $# -ge 1 ] && [ $# -le 2 ] || usage ;;
    forget) [ $# -eq 1 ] || usage ;;
    list) [ $# -eq 0 ] || usage ;;
    *) usage ;;
esac
# beside the core that runs: the same for an installed tinkerglass and for a try from memory
line='exec "$(dirname "$(readlink /proc/$(pidof tinkerglass_core)/exe)")/tinkerglass_plugins" network'" --$what"
for word in "$@"; do line="$line $(quoted "$word")"; done
if [ "$what" != add ]; then exec adb shell "$line" </dev/null; fi
if [ -t 0 ]; then
    trap 'stty echo' EXIT
    trap 'exit 1' INT TERM
    stty -echo
    printf 'Password of the network: ' >&2
    IFS= read -r password
    printf '\n' >&2
else
    IFS= read -r password || [ -n "$password" ]
fi
# printf is part of the shell: no other program sees it
printf '%s\n' "$password" | adb shell "$line"
