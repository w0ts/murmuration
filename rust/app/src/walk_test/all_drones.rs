//! Looking for all drones at once (rust/app/src/all_drones.rs), with a made-up tg-listen: when it is started, that it goes, and what is
//! shown of it. The switch is never asked for anything by it.

use std::os::unix::fs::PermissionsExt;
use std::thread::sleep;

use super::*;

const HEARD: &str = "heard=analog mhz=5807 db=-60\\nheard=open_ofdm mhz=5659 db=-60\\nheard=fpvos mhz=5770 db=-60";

/// Says when it began and that it was told to go; ends when "go" is there, as if it had listened
fn listener(w: &World, code: i32) {
    let dir = w.0.join("vendor/tinkerglass/current/mods/listener/bin");
    fs::create_dir_all(&dir).unwrap();
    let root = w.0.display();
    let text = format!(
        "#!/bin/sh\ncd '{root}'\ntrap 'echo told >> rounds; exit 5' TERM\necho \"$@\" >> rounds\nwhile [ ! -e go ]; do sleep 0.01; done\nrm go\n\
         printf 'boot={BOOT}\\nrun=%s\\n{HEARD}\\nend=ok looks=17\\n' $$ > run/radio/heard\nexit {code}\n"
    );
    fs::write(dir.join("tg_listen"), text).unwrap();
    fs::set_permissions(dir.join("tg_listen"), fs::Permissions::from_mode(0o755)).unwrap();
}

fn rounds(w: &World) -> Vec<String> {
    fs::read_to_string(w.0.join("rounds")).unwrap_or_default().lines().map(str::to_owned).collect()
}

/// In real time: another program is waited for
fn until(app: &mut App, what: &str, is: impl Fn(&mut App) -> bool) {
    for _ in 0..500 {
        if is(app) {
            return;
        }
        sleep(Duration::from_millis(10));
        app.tick();
    }
    panic!("never: {what}");
}

fn listens(app: &mut App) -> bool {
    app.with_home(|h| h.found.listening)
}

fn heard(app: &mut App) -> (Vec<usize>, Vec<String>) {
    app.with_home(|h| (h.found.own.clone(), h.found.tiles.iter().map(home_pages::fleet::Craft::sub).collect()))
}

/// DJI's radio itself said that nobody is there
fn nobody(w: &World, more: &str) {
    let pid = std::process::id();
    w.put("run/radio/dji", &format!("boot={BOOT}\npid={pid}\nlinked=0\narmed=0\nlost=0\n{more}\nheard=1\nat={}\n", tg::since_power_on()));
}

/// While it listens DJI's radio is off
fn silent(w: &World) {
    w.put("run/radio/dji", &format!("boot={BOOT}\npid={}\nlinked=-1\narmed=-1\nlost=0\nlosses=0\nat={}\n", std::process::id(), tg::since_power_on()));
}

fn turn(app: &mut App, on: bool) {
    let own = app.parts.place(home_pages::parts::HOME).unwrap();
    let field = app.parts.list[own].fields.iter_mut().find(|f| f.key == home_pages::all_drones::SETTING).unwrap();
    field.value = if on { "on" } else { "off" }.into();
}

fn ready(w: &World, on: bool) -> App {
    ["rounds", "go", "run/radio/heard"].iter().for_each(|f| w.away(f));
    let mut app = w.calm(Air::Nothing);
    nobody(w, "losses=0");
    app.screen = Screen::unseen(c"home");
    turn(&mut app, on);
    app
}

fn begun(w: &World) -> App {
    let mut app = ready(w, true);
    later(&mut app, 200);
    assert!(listens(&mut app));
    until(&mut app, "it begins", |_| rounds(w).len() == 1);
    silent(w);
    app
}

pub fn all(w: &World) {
    let mut app = ready(w, true);
    later(&mut app, 500);
    assert!(!listens(&mut app) && app.notice.is_empty(), "it is not in what is loaded");
    listener(w, 0);
    not_begun(w);
    a_round(w);
    gives_way(w);
    fails(w);
    fs::remove_dir_all(w.0.join("vendor/tinkerglass/current/mods/listener")).unwrap();
    ["rounds", "go", "run/radio/heard"].iter().for_each(|f| w.away(f));
}

fn not_begun(w: &World) {
    let mut app = ready(w, false);
    later(&mut app, 1000);
    assert!(!listens(&mut app), "off as delivered");
    for (why, change) in [
        ("DJI's radio did not say it itself", (|w, _| w.air(Air::Nothing)) as fn(&World, &mut App)),
        ("linked", |w, _| w.air(Air::StateUnknown)),
        ("unknown", |w, _| w.air(Air::NobodyKnows)),
        ("lost, and answered for", |w, _| nobody(w, "losses=1")),
        ("armed", |w, _| w.put("run/radio/flying", "1\n")),
        ("not a minute after power-on", |_, app| app.now = 30_000),
        ("Home is away", |_, app| app.screen = None),
        ("a recording plays", |_, app| app.place = Place::Play),
        ("DJI's page: its radio is looked at there", |_, app| app.place = Place::Dji),
        ("a question", |_, app| app.search.opened(false, app.now)),
    ] {
        let mut app = ready(w, true);
        change(w, &mut app);
        app.tick();
        assert!(!listens(&mut app), "{why}");
        w.away("run/radio/flying");
    }
    assert!(rounds(w).is_empty());
}

fn a_round(w: &World) {
    let mut app = begun(w);
    let want = w.want();
    let said = rounds(w).remove(0);
    assert!(said.contains("mods/listener/assets --ear=") && said.ends_with("mods/home/bin/home --from=5645 --to=5945"), "{said}");
    assert!(!app.has_radio(), "the front camera stays");
    app.focus = Focus { line: Line::Craft, at: 4, ..Focus::default() };
    w.put("go", "");
    until(&mut app, "it ends", |app| !listens(app));
    // fpvOS on a channel that none of the list has: it may be anybody's
    assert_eq!(heard(&mut app), (vec![1], vec!["HDZero, R1".into()]));
    assert_eq!(app.focus.at, 5, "the plus is still in focus");
    assert_eq!(want, w.want(), "the switch was asked");
    nobody(w, "losses=0");
    later(&mut app, 29_000);
    assert!(!listens(&mut app), "DJI's radio has its time");
    // two more, then only for somebody who is there
    for n in [2, 3] {
        until(&mut app, "the next round", |app| {
            later(app, 1000);
            listens(app)
        });
        w.put("go", "");
        until(&mut app, "it ends again", |app| !listens(app));
        assert_eq!(rounds(w).len(), n);
    }
    later(&mut app, 60_000);
    assert_eq!((listens(&mut app), heard(&mut app).1.len()), (false, 1));
    later(&mut app, 40_000);
    assert_eq!(heard(&mut app), (vec![], vec![]), "too long ago");
    app.key_down(Key::Up);
    later(&mut app, 200);
    assert!(listens(&mut app));
    turn(&mut app, false);
    until(&mut app, "switched off", |app| !listens(app));
}

/// A tile wins, without a question about DJI's link, which nobody can tell now
fn gives_way(w: &World) {
    let mut app = begun(w);
    app.start(r5());
    assert_eq!(app.place, Place::Starting, "{}", app.notice);
    until(&mut app, "it was told", |app| !listens(app));
    assert_eq!(rounds(w).last().unwrap(), "told");
    // just after it, too: DJI's radio has not answered yet
    let mut app = begun(w);
    app.go(Place::Home, 0);
    w.put("go", "");
    until(&mut app, "it ends", |app| !listens(app));
    app.start(Craft { source: Source::Hdzero, channel: "R1".into(), ..Craft::default() });
    assert_ne!(app.place, Place::Ground, "{}", app.notice);
    for (why, change) in [
        ("linked", (|w, _| w.air(Air::StateUnknown)) as fn(&World, &mut App)),
        ("lost", |w, _| w.air(Air::Lost)),
        ("armed", |w, _| w.put("run/radio/flying", "1\n")),
        ("Home goes away", |_, app| app.screen = None),
    ] {
        let mut app = begun(w);
        change(w, &mut app);
        until(&mut app, why, |app| !listens(app));
        assert_eq!(rounds(w).last().unwrap(), "told", "{why}");
        w.away("run/radio/flying");
    }
}

fn fails(w: &World) {
    listener(w, 4);
    let mut app = begun(w);
    w.put("go", "");
    until(&mut app, "it ends", |app| !listens(app));
    assert_eq!(heard(&mut app), (vec![], vec![]));
    assert_eq!(app.notice, "DJI radio not responding. Restart the goggles");
    // its link is silent, and that is no "nobody" now: the user is asked
    app.start(r5());
    assert_eq!(app.place, Place::Ground);
    app.go(Place::Home, 0);
    nobody(w, "losses=0");
    app.key_down(Key::Up);
    later(&mut app, 100_000);
    assert!(!listens(&mut app), "never again until the next start");
}
