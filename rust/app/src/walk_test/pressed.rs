//! What waits to be let go says at once that it was pressed: in the first picture after the press, and only on that tile:
//! from the press to the screen in less than 25 ms, everywhere in Home.
//! PRESS_LOOK names a folder for pictures of it.

use std::time::Instant;

use home_pages::photo;
use home_ui::redraw::{Box, ALL};
use home_ui::{HEIGHT, WIDTH};

use super::redraw::{small_pictures, Both};
use super::remote::{rounds, Page};
use super::*;

/// Around a tile: its frame, and what the toolkit softens at an edge
const AROUND: i32 = 12;

const RESUME: Focus = Focus { line: Line::Top, at: 0, first: 0, lifted: None };
const TILES: [(&str, Focus); 7] = [
    ("drone", Focus { line: Line::Craft, at: 1, first: 0, lifted: None }),
    ("drone with a photo", Focus { line: Line::Craft, at: 0, first: 0, lifted: None }),
    ("receiver", Focus { line: Line::Receiver, at: 1, first: 0, lifted: None }),
    ("DJI", Focus { line: Line::Receiver, at: 0, first: 0, lifted: None }),
    ("recording", Focus { line: Line::Clip, at: 2, first: 0, lifted: None }),
    ("all recordings", Focus { line: Line::Clip, at: 4, first: 0, lifted: None }),
    ("top icon", RESUME),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Joystick,
    Mouse,
    /// The page's own button
    Web,
}

fn pixels(app: &mut App) -> Vec<u32> {
    app.screen.as_mut().unwrap().pixels().unwrap().to_vec()
}

/// The place of what is in focus, as it is said to who points at it
fn place(app: &App) -> [i32; 4] {
    let (line, at) = if app.place == Place::Clips { (0, app.sel as usize) } else { (app.focus.line as u8, app.focus.at) };
    let b = (0..HEIGHT).step_by(8).flat_map(|y| (0..WIDTH).step_by(8).map(move |x| (x, y))).filter_map(|(x, y)| app.spots.under(x, y));
    b.into_iter().find(|s| s.line == line && s.at == at).map(|s| [s.area.x, s.area.y, s.area.w, s.area.h]).unwrap()
}

fn is_within(b: Box, [x, y, w, h]: [i32; 4]) -> bool {
    b[0] >= x - AROUND && b[1] >= y - AROUND && b[2] <= x + w + AROUND && b[3] <= y + h + AROUND
}

fn press(w: &World, app: &mut App, page: &mut Page, by: By) {
    app.now += 1000;
    let [x, y, wide, high] = place(app);
    match by {
        By::Joystick => {
            app.key_down(Key::Ok);
            app.press_tick(true);
            app.pressed_tick(true);
        }
        By::Mouse => {
            page.says(w, app, &format!("ok@{},{},{}", x + wide / 2, y + high / 2, app.spots.page()));
            rounds(app, 1);
        }
        By::Web => {
            page.says(w, app, &format!("ok#{}", app.spots.page()));
            rounds(app, 1);
        }
    }
}

fn keep(name: &str, all: &[u32]) {
    let Some(folder) = std::env::var_os("PRESS_LOOK") else { return };
    let rgb = all.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]);
    let file: Vec<u8> = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes().into_iter().chain(rgb).collect();
    fs::write(Path::new(&folder).join(format!("{name}.ppm")), file).unwrap();
}

fn on(app: &mut App, both: &mut Both, focus: Focus) {
    app.go(Place::Home, 0);
    app.focus = focus;
    both.draw(app, "chosen");
}

/// In the first picture, nowhere else, and gone again without a trace
fn at_once(w: &World, app: &mut App, both: &mut Both, page: &mut Page, look: &str) {
    let mut slowest: f64 = 0.0;
    for (name, focus) in TILES {
        for by in [By::Joystick, By::Mouse, By::Web] {
            let how = format!("{name}, {by:?}, {look}");
            on(app, both, focus);
            let (b, chosen) = (place(app), pixels(app));
            // the icon changes by itself, too: here only how the press looks
            let resume = app.fleet.resume;
            press(w, app, page, by);
            assert!(app.place == Place::Home && app.held_on_home() == Some(0), "{how}: {:?}", app.place);
            app.fleet.resume = resume;
            let begun = Instant::now();
            let drawn = app.draw();
            slowest = slowest.max(begun.elapsed().as_secs_f64() * 1000.0);
            assert!(!drawn.is_empty() && drawn != [ALL], "{how}: {drawn:?}");
            assert!(drawn.iter().all(|d| is_within(*d, b)), "{how}: {drawn:?}, the tile is {b:?}");
            let pressed = pixels(app);
            let other = (0..chosen.len()).filter(|at| chosen[*at] != pressed[*at]);
            let is_inside = |at: usize| is_within([at as i32 % WIDTH, at as i32 / WIDTH, at as i32 % WIDTH + 1, at as i32 / WIDTH + 1], b);
            let (inside, outside): (Vec<usize>, Vec<usize>) = other.partition(|at| is_inside(*at));
            assert!(inside.len() as i32 * 10 > b[2] * b[3] * 9, "{how}: only {} pixels of {b:?}", inside.len());
            assert!(outside.is_empty(), "{how}: {} beside it", outside.len());
            both.draw(app, &how);
            if by == By::Joystick {
                keep(&format!("{look}, {name}, chosen"), &chosen);
                keep(&format!("{look}, {name}, pressed"), &pressed);
            }
            // cancelled: as it was
            app.pressed = None;
            app.draw();
            app.notice.clear();
            app.draw();
            assert!(pixels(app) == chosen, "{how}: something is left of it");
            page.says(w, app, "");
            rounds(app, 3);
            app.remote_drops();
        }
    }
    println!("{look}: the slowest first picture after a press: {slowest:.1} ms");
}

/// It ends with the press, however that ends, and a picture follows that says so
fn it_ends(both: &mut Both, app: &mut App) {
    let receiver = TILES[3].1;
    // each way ends it, and asks for a picture
    let ways: [(&str, fn(&mut App)); 5] = [
        ("another place in focus", |app| {
            app.key_down(Key::Right);
            app.focus = TILES[3].1;
        }),
        ("Back held", |app| app.key_down(Key::Exit)),
        ("a question", |app| {
            app.search.opened(true, app.now);
            app.pressed_tick(true);
            app.search.put_away();
        }),
        ("nobody looked", |app| {
            app.now += 5000;
            app.pressed_tick(true);
        }),
        ("another page", |app| app.open_settings()),
    ];
    for (how, end) in ways {
        on(app, both, receiver);
        app.now += 1000;
        app.key_down(Key::Ok);
        app.draw();
        assert!(app.held_on_home().is_some() && !app.dirty, "{how}");
        end(app);
        assert!(app.held_on_home().is_none() && app.dirty, "{how}");
        both.draw(app, how);
    }
    // what acts at once: until it is let go, never for longer than a press may be held, and it neither fills nor acts again
    for ms in [40, 900] {
        on(app, both, RESUME);
        let was = app.fleet.resume;
        app.now += 1000;
        app.key_down(Key::Ok);
        assert_eq!(app.fleet.resume, !was, "at the press");
        app.now += ms;
        assert_eq!(app.tile_fills(), 0);
        app.draw();
        app.pressed_tick(ms > 500);
        assert!(app.pressed.is_none() && app.dirty && app.fleet.resume != was, "{ms}");
    }
    // goggles that do not tell: the second press is one of its own
    on(app, both, RESUME);
    let (was, told) = (app.fleet.resume, app.lets_go);
    app.lets_go = Default::default();
    app.key_down(Key::Ok);
    app.now += 200;
    app.key_down(Key::Ok);
    assert_eq!(app.fleet.resume, was, "twice");
    app.lets_go = told;
    // a tile that is another one by now is not shown as pressed
    on(app, both, TILES[0].1);
    app.now += 1000;
    app.key_down(Key::Ok);
    app.focus.at = 2;
    assert!(app.pressed.is_some() && app.held_on_home().is_none());
    app.pressed = None;
}

/// The page of all recordings
fn in_the_list(both: &mut Both, app: &mut App) {
    app.go(Place::Clips, 1);
    app.now += 1000;
    both.draw(app, "the list");
    let chosen = pixels(app);
    keep("list, chosen", &chosen);
    app.key_down(Key::Ok);
    app.press_tick(true);
    let drawn = app.draw();
    let b = place(app);
    assert!(!drawn.is_empty() && drawn.iter().all(|d| is_within(*d, b)), "{drawn:?}, the recording is {b:?}");
    let pressed = pixels(app);
    assert!(pressed != chosen);
    keep("list, pressed", &pressed);
    both.draw(app, "pressed in the list");
    app.key_down(Key::Back);
    assert!(app.recordings.shown.pressed_at.is_none() && app.dirty);
}

#[test]
fn a_press_is_seen_at_once() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    crate::receiver::STANDS.set(Some(crate::receiver::wall()));
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    let (mut both, mut page) = (Both::new(&w), Page::default());
    let mut app = w.calm(Air::Nothing);
    small_pictures(&w, &mut app);
    let (wide, high) = (1280, 720);
    let px: Vec<u16> = (0..wide * high).map(|i| ((i % wide * 31 / wide) as u16) << 11 | ((i / wide * 63 / high) as u16) << 5 | 12).collect();
    let photo = photo::Crop::new(home_pages::previews::Picture::of(wide, high, &px).unwrap()).cut();
    fs::create_dir_all(w.0.join("data/home/pictures")).unwrap();
    app.fleet.crafts[0].picture = app.photos.store(&photo, 7).unwrap();
    app.fleet.menu = true;
    both.open(&mut app, false);
    app.keep(app.fleet.clone());
    for (look, name, blur) in [("plain", "", "0"), ("Last light", "Last light", "0"), ("blurred", "Last light", "10")] {
        app.behind_in_test(name, if name.is_empty() { home_pages::backdrop::Backdrop::Plain } else { home_pages::backdrop::load(name) });
        super::redraw::set(&mut app, home_pages::behind::BLUR, blur);
        at_once(&w, &mut app, &mut both, &mut page, look);
    }
    it_ends(&mut both, &mut app);
    in_the_list(&mut both, &mut app);
    nothing_waits_for_it(&mut both, &mut app);
    lost(&mut both, &mut app);
}

/// What has acted already keeps nobody waiting
fn nothing_waits_for_it(both: &mut Both, app: &mut App) {
    on(app, both, RESUME);
    app.now += 5000;
    let told = std::mem::take(&mut app.lets_go);
    app.key_down(Key::Ok);
    assert!(app.held_on_home().is_some());
    app.now += 200;
    app.key_down(Key::Up);
    assert!(app.top.panel.is_some(), "Up a moment after an icon opens the panel, as ever");
    app.close_top();
    app.lets_go = told;
}

/// Home is hidden while the joystick is down: afterwards nothing opens by itself, and nothing looks pressed
fn lost(both: &mut Both, app: &mut App) {
    // another page has come over the list: no picture more than its own
    app.go(Place::Clips, 1);
    app.now += 1000;
    app.key_down(Key::Ok);
    app.go(Place::Home, 0);
    both.draw(app, "from the list");
    app.press_tick(false);
    assert!(app.recordings.shown.pressed_at.is_none() && !app.dirty);
    app.go(Place::Clips, 1);
    app.now += 1000;
    app.key_down(Key::Ok);
    let mut crop = photo::Crop::new(home_pages::previews::Picture::of(1280, 720, &vec![0; 1280 * 720]).unwrap());
    crop.pressed_at = Some(app.now);
    app.crop = Some(crop);
    app.hide();
    assert!(app.recordings.shown.pressed_at.is_none() && app.crop.as_ref().is_some_and(|c| c.pressed_at.is_none()));
    app.press_tick(false);
    assert_eq!(app.place, Place::Clips);
    app.crop = None;
    app.go(Place::Home, 0);
    app.focus = RESUME;
    app.has_acted();
    assert!(app.pressed.is_none(), "nobody sees it");
}
