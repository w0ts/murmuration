//! Our part has to be out of USB before another mode has it: there it would come first and give the others different numbers. Nobody else
//! takes it out, init's file knows nothing of it. So a small script of the system looks after that as long as our part is linked, also when we,
//! the core or the whole session have ended.

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::gadget::{Gadget, GADGET, MODE};
use crate::{script, KEPT};

pub const NAME: &str = "usbnet-away";
/// The number of the script that counts: the newest.
const NOTE: &str = "away";
/// A look that finds no script starts one: a list of all programs each time.
const LOOKS: Duration = Duration::from_secs(10);

/// How often it looks. The tests have shorter ones.
struct Pace {
    /// Seconds between two looks.
    look: &'static str,
    /// So many looks it waits until our part is linked, then so many after it is gone.
    waits: [&'static str; 2],
    /// Looks with nobody at the parts until USB is taken: when the script let go of it in a complete mode, and when it was let go already.
    /// Then init is at it, and tgd's pause between two modes is 1 s.
    settles: [&'static str; 2],
    /// 1/100 s after another mode has USB: later somebody may be copying.
    late: &'static str,
}

const PACE: Pace = Pace {
    look: "0.2",
    waits: ["150", "10"],
    settles: ["5", "15"],
    late: "200",
};

/// `$1`: the gadget, `$2`: its controller, `$3`: our mode, `$4`: tinkerglass' data, `$5`: the note, `$6`: `/proc`, then [`Pace`]. It looks with
/// the shell's own words and waits at an empty pipe, where the shell can do that: then no program is started each time. Taking a part out lets
/// go of USB, whoever has it. Then it is taken again as soon as nobody is at it any more, also when a newer script is there. A note that
/// cannot be read ends nobody. Armed is what surely says so: a file `flying`, also an old one of an earlier start, Home's word from Backpack
/// (`rust/home/src/beside.rs`), and fpvOS (`rust/home/src/armed.rs`). Not known holds nothing up.
const SCRIPT: &str = r#"
g=$1 udc=$2 mode=$3 data=$4 note=$5 proc=$6 look=$7 most=$8 after=$9; shift 9; settles=$1 slow=$2 late=$3
c=$g/configs/c.1
read -r up _ < "$proc/uptime"; me=$$-$up
echo "$me" > "$note.$$" && mv "$note.$$" "$note" || exit 4
at() { read -r up _ < "$proc/uptime"; now=${up%.*}${up#*.}; }
# a pipe in which never is anything
waits=sleep
if mkfifo "$note.$$"; then
    exec 3<> "$note.$$"; rm -f "$note.$$"
    at; since=$now; read -r -t $look _ <&3; at
    [ $((now - since)) -lt 5 ] || waits=pipe
fi
(
look() { if [ $waits = pipe ]; then read -r -t $look _ <&3; else sleep $look; fi; }
is_newest() { newest=; read -r newest < "$note"; [ -z "$newest" ] || [ "$newest" = "$me" ]; }
# the first line of a file; what cannot be read gets a second look
get() {
    for turn in 1 2; do
        got= can=no end=; { can=yes; read -r got && end=yes; } < "$1"
        [ -z "$got$end" ] || return 0
        [ $turn = 2 ] || look
    done
    return 1
}
field() { found=; [ -f "$1" ] || return; while IFS='=' read -r key value || [ -n "$key" ]; do [ "$key" = "$2" ] && found=$value; done < "$1"; }
is_in() { [ -L "$c/f11" ]; }
has_others() { for one in "$c"/*; do [ -L "$one" ] && [ "$one" != "$c/f11" ] && return 0; done; return 1; }
is_free() { get "$g/UDC" && [ -z "$got" ]; }
is_bound() { get "$g/UDC" && [ -n "$got" ]; }
# said within 5 s, on the goggles' clock in 1/1000 s
is_young() { case $1 in ''|?|0*|*[!0-9]*|???????????*) return 1 ;; esac; age=$((now - ${1%?})); [ $age -le 500 ] && [ $age -ge -100 ]; }
is_armed() {
    for one in "$data"/run/*/flying "$data"/data/*/flying; do [ -e "$one" ] && return 0; done
    field "$data/run/radio/beside.armed" at; is_young "$found" && return 0
    said=$data/run/radio/status
    field "$said" source; [ "$found" = fpvos ] || return
    field "$said" armed; [ "$found" = 1 ] || return
    field "$said" at; is_young "$found"
}
is_lent() { get "$g/functions/mass_storage.0/lun.0/file"; [ -n "$got" ] || [ $can = no ]; }
no_stream() { grep -qE ' 03 +[0-9]+ /data/tinkerglass/run/.*/(stream|usb)\.sock$' "$proc/net/unix"; [ $? = 1 ]; }
# $1: so many looks with nobody at the parts
take_out() {
    is_newest && is_in || return
    rm -f "$c/f11"
    parts= still=0 tries=0
    while [ $tries -lt 20 ] && ! is_bound && has_others; do
        set -- "$1" "$c"/*
        if [ "$*" = "$parts" ]; then still=$((still + 1)); else still=0 parts=$*; fi
        [ $still -lt $1 ] || { echo "$udc" > "$g/UDC"; still=0 tries=$((tries + 1)); }
        look
    done
}
gone=0 is_cut=no last=
while is_newest; do
    at
    if ! is_in; then
        gone=$((gone + 1)); [ $gone -lt $most ] || break
        last=$now
    elif gone=0 most=$after; ! get "$c/strings/0x409/configuration"; then
        : # which mode it is nobody can tell: nothing is changed
    elif [ "$got" = "$mode" ] && [ -L "$c/f1" ] && [ -L "$c/f10" ]; then
        is_cut=no last=$now
    elif is_free; then
        last=$now; take_out $slow
    elif [ $is_cut = no ] && [ -n "$last" ] && [ -n "$now" ] && [ $((now - last)) -le $late ] && is_bound && ! is_lent && no_stream && ! is_armed; then
        is_cut=yes; take_out $settles
    fi
    has_others || is_cut=no
    look
done
) > /dev/null 2>&1 &"#;

/// To be started before our part is linked. `Err`: without it our part may not go in.
pub fn start(root: &Path, gadget: &Gadget) -> io::Result<()> {
    start_with(root, gadget, &PACE)
}

fn start_with(root: &Path, gadget: &Gadget, pace: &Pace) -> io::Result<()> {
    let controller = gadget.controller()?;
    let [most, after] = pace.waits;
    let [gadget, data, note, proc] = [
        GADGET.into(),
        "data/tinkerglass".into(),
        format!("{KEPT}/{NOTE}"),
        "proc".into(),
    ]
    .map(|at: String| root.join(at));
    let (g, d, n, p) = (gadget.as_os_str(), data.as_os_str(), &note, &proc);
    let words = [
        g,
        controller.as_ref(),
        MODE.as_ref(),
        d,
        n.as_ref(),
        p.as_ref(),
    ];
    let [settles, slow] = pace.settles;
    let paces = [pace.look, most, after, settles, slow, pace.late].map(AsRef::as_ref);
    script::start(root, NAME, SCRIPT, words.into_iter().chain(paces), true)
}

/// While our part is in, one has to be there: it may have been ended.
#[derive(Default)]
pub struct Watch {
    next: Option<Instant>,
}

impl Watch {
    /// `Some`: there was none, and how the start of a new one went.
    pub fn look(&mut self, root: &Path, gadget: &Gadget) -> Option<io::Result<()>> {
        let now = Instant::now();
        if !gadget.is_added() || self.next.is_some_and(|next| now < next) {
            return None;
        }
        self.next = Some(now + LOOKS);
        (!script::is_there(root, NAME)).then(|| start(root, gadget))
    }
}

#[cfg(test)]
#[path = "away_tests.rs"]
mod tests;
