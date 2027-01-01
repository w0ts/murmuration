//! Home draws only what has changed. Whatever it shows, that is the picture as if all of it was drawn anew, on its canvas and in what
//! core.display gets of it.

use home_pages::backdrop::{self, Backdrop};
use home_pages::behind::{BLUR, DARKNESS, THROUGH};
use home_pages::field::Field;
use home_pages::grain;
use home_pages::icons::{self, Icon};
use home_pages::parts::HOME;
use home_pages::previews;
use home_ui::redraw::ALL;
use home_ui::{Canvas, Font, HEIGHT, WIDTH};

use super::*;
use crate::receiver::{wall, STANDS};

/// The header of tg_popup.h
const HEAD: usize = 40;

/// The screen, and one on which each page is drawn whole
pub(super) struct Both {
    whole: Screen,
    file: PathBuf,
    pages: usize,
    /// Of them, those that were drawn whole, and all pixels that were drawn, in thousandths of a page
    all: usize,
    parts: Vec<(Place, i64)>,
}

impl Both {
    pub(super) fn new(w: &World) -> Self {
        fs::create_dir_all(w.0.join("data/tinkerglass/run/display")).unwrap();
        let file = w.0.join("data/tinkerglass/run/display/popup");
        Self { whole: Screen::unseen(c"home").unwrap(), file, pages: 0, all: 0, parts: vec![] }
    }

    /// Opened as screen.rs does, all of it or as large as a panel
    pub(super) fn open(&self, app: &mut App, hides: bool) {
        app.screen = None;
        app.places.hides = hides;
        app.frame = app.frame().filter(|_| hides);
        app.open();
        assert!(app.screen.is_some());
    }

    /// What core.display gets is what is on the canvas
    fn is_handed_over(&self, app: &mut App, how: &str) {
        let given = fs::read(&self.file).unwrap();
        let (head, px) = given.split_at(HEAD);
        let n = |i: usize| i32::from_le_bytes(head[i * 4..i * 4 + 4].try_into().unwrap());
        let (x, y, w, h) = (n(2), n(3), n(4), n(5));
        let canvas = app.screen.as_mut().unwrap().pixels().unwrap();
        for (row, line) in (y..y + h).zip(px.chunks_exact(w as usize * 4)) {
            let from = (row * WIDTH + x) as usize;
            let canvas = &canvas[from..from + w as usize];
            let is: Vec<u32> = line.as_chunks::<4>().0.iter().map(|p| u32::from_le_bytes(*p)).collect();
            if is == canvas && canvas.iter().all(|p| *p == 0 || p >> 24 == 255) {
                continue;
            }
            for (at, (is, p)) in is.iter().zip(canvas).enumerate() {
                let a = p >> 24;
                let one = |shift: u32| ((((p >> shift) & 255) * a + 127) / 255) << shift;
                assert_eq!(*is, a << 24 | one(16) | one(8) | one(0), "{how}: {} {row} is not told", x + at as i32);
            }
        }
    }

    pub(super) fn draw(&mut self, app: &mut App, how: &str) {
        let drawn = app.draw();
        let how = format!("{how}, {:?}, joystick on {}", app.place, app.sel);
        self.is_handed_over(app, &how);
        let is = app.screen.as_mut().unwrap().pixels().unwrap().to_vec();
        self.whole.canvas().wipe([0, 0, WIDTH, HEIGHT]);
        app.draw_all(self.whole.canvas());
        let whole = self.whole.pixels().unwrap();
        // beside a panel nothing is seen
        let b = app.frame.unwrap_or(home_pages::kit::area(0, 0, WIDTH, HEIGHT));
        let differs = |at: &usize| {
            let (x, y) = (*at as i32 % WIDTH, *at as i32 / WIDTH);
            is[*at] != whole[*at] && (b.x..b.x + b.w).contains(&x) && (b.y..b.y + b.h).contains(&y)
        };
        let wrong: Vec<usize> = if is == whole { vec![] } else { (0..is.len()).filter(differs).collect() };
        if let Some(at) = wrong.first() {
            for (name, px) in [("is", &is[..]), ("whole", whole)] {
                let Some(folder) = std::env::var_os("REDRAW_OUT") else { break };
                let rgb = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
                let all: Vec<u8> = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes().into_iter().chain(rgb).collect();
                fs::write(Path::new(&folder).join(format!("{name}.ppm")), all).unwrap();
            }
            panic!(
                "{how}: {} pixels are not as they should be, the first at {} {}: {:x}, {:x}",
                wrong.len(),
                *at as i32 % WIDTH,
                *at as i32 / WIDTH,
                is[*at],
                whole[*at]
            );
        }
        self.pages += 1;
        let size: i64 = drawn.iter().map(|b| i64::from(b[2] - b[0]) * i64::from(b[3] - b[1])).sum();
        self.parts.push((app.place, size * 1000 / i64::from(WIDTH * HEIGHT)));
        self.all += usize::from(drawn == [home_ui::redraw::ALL]);
    }
}

pub(crate) fn set(app: &mut App, key: &str, value: &str) {
    let i = app.parts.place(HOME).unwrap();
    let fields = &mut app.parts.list[i].fields;
    fields.retain(|f| f.key != key);
    fields.push(Field { key: key.into(), value: value.into(), ..Field::default() });
}

fn photo() -> Backdrop {
    Backdrop::Picture((0..(WIDTH * HEIGHT) as u32).map(|at| 0xff00_0000 | (at % 1920 / 25) << 16 | (at / 1920 / 15) << 8 | (at * 7) & 63).collect())
}

/// One for each recording, by turns 16:9 and 4:3 as they are made
pub(super) fn small_pictures(w: &World, app: &mut App) {
    let folder = w.0.join("small");
    fs::create_dir_all(&folder).unwrap();
    let clips = app.recordings.clips.list.to_vec();
    assert!(clips.len() > 3);
    for (clip, (w, h)) in clips.iter().zip([(328, 184), (246, 185)].into_iter().cycle()) {
        let px: Vec<u16> = (0..w * h).map(|i| (i % w * 31 / w) as u16 | ((i / w) as u16) << 6).collect();
        fs::write(previews::file(&folder, clip), previews::Picture::of(w, h, &px).unwrap().bytes()).unwrap();
    }
    let mut album = previews::Album::new(folder);
    let nowhere = Path::new("/nowhere");
    let quiet = previews::Quiet::default();
    assert!(album.step(&previews::Around { program: nowhere, card: nowhere, clips: &clips, open: true, quiet, ms: 0, now: 0 }));
    app.recordings.album = Some(album);
}

/// Each page: as it is, with the joystick somewhere else, with a notice, a while later, and as the next one of another
fn each_page(w: &World, both: &mut Both, app: &mut App, pages: &[Place]) {
    // without a question that one is empty
    for place in pages.iter().copied().filter(|p| *p != Place::VtxAsk) {
        let how = format!("{:?} after another", app.background_name());
        put_on(app, place, usize::from(place == Place::Sure));
        both.draw(app, &how);
        for key in [Key::Down, Key::Down, Key::Right, Key::Left, Key::Up] {
            app.key(key);
            app.program = None;
            both.draw(app, &format!("{key:?}"));
        }
        app.notice = "Not saved: storage error".into();
        both.draw(app, "a notice");
        app.notice.clear();
        app.search.opened(true, app.now - 2000);
        both.draw(app, "a question");
        app.search.put_away();
        later(app, 700);
        both.draw(app, "later");
    }
    assert_eq!(w.want(), "", "the radio was asked for");
}

#[derive(Clone, Copy)]
struct Look {
    text: u32,
    x: i32,
    icon: u32,
    tile: u32,
    grained: u32,
}

fn one_page(c: &mut impl Canvas, l: Look) {
    c.rect(0, 0, WIDTH, HEIGHT, 0, 0xff10_1418);
    c.rect(100, 100, 300, 200, 24, l.tile);
    c.tile([500, 100, 300, 200], 24, l.grained, std::rc::Rc::new(grain::tile));
    c.text(Font::Strong, l.x, 400, "Channel R5", l.text);
    icons::draw(c, Icon::Star, 1000, 200, l.icon);
}

/// Only a colour or a place is another one: that is drawn, and the pixels are those of a whole drawing
#[test]
fn one_thing_is_another() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    let [mut screen, mut whole] = [(), ()].map(|()| Screen::unseen(c"home").unwrap());
    let first = Look { text: 0xffff_ffff, x: 100, icon: 0xffff_ffff, tile: 0xff30_3840, grained: 0xc030_3840 };
    let others = [
        ("text colour", Look { text: 0xffff_8040, ..first }),
        ("text x", Look { x: 101, ..first }),
        ("icon colour", Look { icon: 0xffff_8040, ..first }),
        ("tile colour", Look { tile: 0xff30_3841, ..first }),
        ("colour of a tile with grain", Look { grained: 0xc030_3848, ..first }),
    ];
    let mut draw = |look: Look, how: &str| {
        one_page(screen.page(), look);
        let drawn = screen.show_page(&|_, _| {});
        one_page(whole.canvas(), look);
        assert!(screen.pixels().unwrap() == whole.pixels().unwrap(), "{how}");
        drawn
    };
    assert_eq!(draw(first, "the first"), [ALL]);
    for (what, other) in others {
        for look in [other, first] {
            let drawn = draw(look, what);
            assert!(drawn.len() == 1 && drawn != [ALL], "{what}: {drawn:?}");
        }
    }
}

#[test]
fn only_what_has_changed() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    // both drawings of a page have the same minute
    let mut at = wall();
    STANDS.set(Some(at));
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    let mut both = Both::new(&w);

    let mut app = w.calm(Air::Nothing);
    small_pictures(&w, &mut app);
    both.open(&mut app, false);
    both.draw(&mut app, "the first");
    for name in ["Last light", "Dusk", "Long exposure", "Photo", "Plain"] {
        app.behind_in_test(name, if name == "Photo" { photo() } else { backdrop::load(name) });
        both.draw(&mut app, "another background");
        let few = [Place::Home, Place::Clips, Place::Receivers, Place::Channel];
        each_page(&w, &mut both, &mut app, if name == "Last light" { &PAGES } else { &few });
    }
    // blurred behind the tiles, another radius, and sharp again
    for name in ["Last light", "Long exposure", "Photo"] {
        app.behind_in_test(name, if name == "Photo" { photo() } else { backdrop::load(name) });
        for radius in ["0", "1", "5", "10", "15"] {
            set(&mut app, BLUR, radius);
            both.draw(&mut app, "another blur");
            each_page(&w, &mut both, &mut app, &[Place::Home, Place::Clips, Place::Receivers]);
        }
    }
    // without a background nothing blurred is kept
    assert!(app.soft_background().is_some());
    app.behind_in_test("", Backdrop::Plain);
    both.draw(&mut app, "no background");
    assert!(app.soft_background().is_none());
    // more or less seen through
    for (dark, through) in [("80", "100"), ("30", "0"), ("80", "60")] {
        app.behind_in_test("Last light", backdrop::load("Last light"));
        set(&mut app, DARKNESS, dark);
        set(&mut app, THROUGH, through);
        both.draw(&mut app, "another tint");
        each_page(&w, &mut both, &mut app, &[Place::Home, Place::Receivers]);
    }
    // the same name, and another picture
    for _ in 0..2 {
        app.behind_in_test(
            "Photo",
            if app.background_name() == "Photo" { Backdrop::Sky(Box::new(home_pages::sky::Sky::new(&home_pages::sky::LOOKS[0]))) } else { photo() },
        );
        app.go(Place::Home, 0);
        both.draw(&mut app, "the same name");
    }

    // the front camera behind it, and gone again, more or less seen through
    app.behind_in_test("Last light", backdrop::load("Last light"));
    for place in [Place::Home, Place::Receivers, Place::Clips, Place::Background] {
        put_on(&mut app, place, 0);
        for (dark, through) in [("80", "50"), ("20", "90"), ("100", "0")] {
            set(&mut app, DARKNESS, dark);
            set(&mut app, THROUGH, through);
            for on in [true, false, true] {
                app.room.is_shown_in_test(on);
                both.draw(&mut app, "the room");
                app.key(Key::Down);
                both.draw(&mut app, "the room");
            }
        }
        app.room.is_shown_in_test(false);
        both.draw(&mut app, "no room");
    }

    // whatever is pressed
    let (mut dice, mut key) = (Dice(number("WALK_SEED", 1)), Key::Down);
    for _ in 0..number("WALK_STEPS", 20_000) / 100 {
        if picture(&app) {
            app.quit = false;
            app.go(Place::Home, 0);
        }
        if dice.below(3) > 0 {
            key = [Key::Up, Key::Down, Key::Down, Key::Left, Key::Right, Key::Ok, Key::Ok, Key::Back][dice.below(8)];
        }
        app.key(key);
        app.program = None;
        both.draw(&mut app, "at random");
    }

    // a minute later: the clock is drawn, and not the page
    app.go(Place::Home, 0);
    both.draw(&mut app, "before the minute");
    for _ in 0..3 {
        at += 60;
        STANDS.set(Some(at));
        let drawn = app.draw();
        assert!(drawn.len() == 1 && drawn != [ALL], "{drawn:?}");
        both.draw(&mut app, "a minute later");
    }

    // drawn whole while the file is there, without a restart
    both.draw(&mut app, "before the file");
    assert!(app.draw().is_empty());
    w.put("run/home/redraw_whole", "");
    for _ in 0..2 {
        assert_eq!(app.draw(), [ALL]);
        both.draw(&mut app, "with the file");
    }
    w.away("run/home/redraw_whole");
    assert!(app.draw().is_empty());

    // over a receiver's picture, all of the screen and only as large as the panel
    drop(app); // one popup at a time
    let (mut app, _lock) = w.analog();
    for hides in [true, false] {
        for (dark, through) in [("80", "50"), ("20", "90")] {
            set(&mut app, DARKNESS, dark);
            set(&mut app, THROUGH, through);
            for place in [Place::Live, Place::Bar, Place::Hold, Place::Stop, Place::Status] {
                app.go(Place::Live, 0);
                match place {
                    Place::Status => app.open_settings(),
                    Place::Live => {}
                    _ => app.enter(place, 0),
                }
                both.open(&mut app, hides);
                for key in [Key::Down, Key::Right, Key::Down, Key::Up] {
                    both.draw(&mut app, "over a picture");
                    if app.place == place {
                        app.key(key);
                    }
                    if app.frame().filter(|_| hides) != app.frame {
                        both.open(&mut app, hides);
                    }
                }
                both.draw(&mut app, "over a picture");
            }
        }
    }

    let mut parts: Vec<i64> = both.parts.iter().map(|p| p.1).collect();
    parts.sort_unstable();
    println!("{} pages, {} of them drawn whole; half of them less than {} of 1000 pixels", both.pages, both.all, parts[parts.len() / 2]);
    assert!(both.pages > 800 && parts[parts.len() / 2] < 200);
}

/// What is kept of the background for the next press: only while it is on the screen
#[test]
fn the_sky_is_kept_only_while_it_is_seen() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    let both = Both::new(&w);
    let mut app = w.calm(Air::Nothing);
    both.open(&mut app, false);
    set(&mut app, "background", "Last light");
    app.draw();
    assert_eq!(app.sky_keeps(), 0);
    app.background_step();
    app.draw();
    assert!(app.background_name() == "Last light" && app.sky_keeps() > 0);
    // another sky: nothing of the one before is kept. A pixel in the corner, where nothing lies on it
    let corner = |app: &mut App| app.screen.as_mut().unwrap().pixels().unwrap()[0];
    let fresh = |name: &str| {
        let mut px = vec![0; (WIDTH * HEIGHT) as usize];
        backdrop::load(name).fill(&mut px);
        px[0]
    };
    assert_eq!(corner(&mut app), fresh("Last light"));
    set(&mut app, "background", "Dusk");
    app.background_step();
    app.draw();
    assert!(app.background_name() == "Dusk" && app.sky_keeps() > 0 && fresh("Dusk") != fresh("Last light"));
    assert_eq!(corner(&mut app), fresh("Dusk"));
    // the front camera
    app.room.is_shown_in_test(true);
    app.draw();
    assert_eq!(app.sky_keeps(), 0);
    app.room.is_shown_in_test(false);
    app.draw();
    assert!(app.sky_keeps() > 0);
    // Home closes
    app.screen = None;
    app.background_step();
    assert_eq!(app.sky_keeps(), 0);
    // one colour
    both.open(&mut app, false);
    set(&mut app, "background", "Plain");
    app.background_step();
    app.draw();
    assert_eq!(app.sky_keeps(), 0);
}

/// Who lays the room behind the buttons waits for the page that they are said for: that is the one that comes next, and none after it
#[test]
fn the_buttons_are_those_of_their_page() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    let both = Both::new(&w);
    let mut app = w.calm(Air::Nothing);
    both.open(&mut app, false);
    set(&mut app, home_pages::behind::BLUR, "10");
    app.draw();
    app.room.is_shown_in_test(true);
    // the toolkit's own folder, as on the goggles
    app.places.root = w.0.join("data/tinkerglass");
    let (mut was, mut others) = (String::new(), 0);
    for place in [Place::Home, Place::Receivers, Place::Home, Place::Channel, Place::Receivers] {
        put_on(&mut app, place, 0);
        app.draw();
        let file = app.places.root.join(home_pages::behind::BUTTONS_FILE);
        // a page without any says nothing
        assert_eq!(file.exists(), !app.buttons.is_empty(), "{place:?}");
        let Ok(said) = fs::read_to_string(file) else { continue };
        let (places, rest) = said.split_once("page=").unwrap();
        let head = fs::read(&both.file).unwrap();
        let seq = u32::from_le_bytes(head[4..8].try_into().unwrap());
        if places != was {
            assert_eq!(rest.lines().next().unwrap(), seq.to_string(), "{place:?}");
            (was, others) = (places.into(), others + 1);
        }
    }
    assert!(others >= 3, "{others}");
}
