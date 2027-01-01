//! "Panel transparency" does what it says, on every panel over a picture; and the letters are read over a white and over a black one.

use home_pages::bar;
use home_pages::kit::{area, Area, TEXT};
use home_pages::panel::DIM_OVER;
use home_pages::parts::HOME;
use home_ui::{HEIGHT, WIDTH};

use super::*;

/// With less than this to 1 small letters are not read (WCAG 2.2, 1.4.3)
const READ: f64 = 4.5;
/// Half of the widest stroke, and the edge round it
const NEAR: i32 = 5;

fn choose(app: &mut App, key: &str, value: i32) {
    let own = app.parts.place(HOME).unwrap();
    let fields = &mut app.parts.list[own].fields;
    fields.retain(|f| f.key != key);
    fields.push(Field { kind: Kind::Number, live: true, key: key.into(), label: key.into(), value: value.to_string(), max: 100, step: 10, ..Field::default() });
}

fn pixels(app: &mut App) -> Vec<u32> {
    app.screen.as_mut().unwrap().pixels().unwrap().to_vec()
}

/// For pictures of them: SEE_THROUGH names a folder. The pixels as they are, 0xAARRGGBB, not laid over anything
fn keep(name: &str, through: i32, all: &[u32]) {
    if let Some(folder) = std::env::var_os("SEE_THROUGH") {
        let bytes: Vec<u8> = all.iter().flat_map(|p| p.to_le_bytes()).collect();
        fs::write(Path::new(&folder).join(format!("{name} {through}.bgra")), bytes).unwrap();
    }
}

/// As over a receiver on the goggles: a window as large as the panel, and nothing below it
fn seen(app: &mut App, through: i32) -> Vec<u32> {
    // the name of now, and the one of before
    ["panel_clear", "panel_through"].iter().for_each(|key| choose(app, key, through));
    app.screen = Screen::unseen(c"home");
    app.frame = Some(app.frame().unwrap_or(area(0, 0, WIDTH, HEIGHT)));
    app.draw();
    pixels(app)
}

/// Percent of the picture at this place, of each step. Below a question the simulator has a picture of its own: then by its colour
fn comes_through(steps: &[Vec<u32>], picture: &[u32], (x, y): (i32, i32)) -> Vec<i32> {
    let at = |all: &[u32]| all[(y * WIDTH + x) as usize];
    let percent = |part: i32, of: i32| (part * 200 + of) / (2 * of);
    if at(&steps[10]) >> 24 < 255 || at(&steps[5]) >> 24 < 255 {
        return steps.iter().map(|all| percent(255 - (at(all) >> 24) as i32, 255)).collect();
    }
    let green = |p: u32| (p >> 8 & 255) as i32;
    let (none, all) = (green(at(&steps[0])), green(at(picture)));
    steps.iter().map(|step| percent((green(at(step)) - none).abs(), (all - none).abs())).collect()
}

fn light(p: u32) -> f64 {
    let one = |shift: u32| {
        let c = f64::from(p >> shift & 255) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * one(16) + 0.7152 * one(8) + 0.0722 * one(0)
}

fn on(p: u32, wall: u32) -> u32 {
    let a = p >> 24;
    [16, 8, 0].iter().fold(255, |all, shift| (all << 8) | (((p >> shift & 255) * a + wall * (255 - a)) / 255))
}

/// Of the letters in this part of the screen: how each of their pixels stands out from the darkest one beside it. The worst tenth is left
/// out: where two strokes meet there is no edge between them
fn letters(all: &[u32], b: Area, wall: u32) -> f64 {
    let at = |x: i32, y: i32| all[(y * WIDTH + x) as usize];
    let mut found = vec![];
    for y in b.y + 4..b.y + b.h - 4 {
        for x in b.x + 4..b.x + b.w - 4 {
            if [TEXT, DIM_OVER].contains(&at(x, y)) {
                let beside = (-NEAR..=NEAR).flat_map(|dy| (-NEAR..=NEAR).map(move |dx| (dx, dy)));
                let dark = beside.map(|(dx, dy)| light(on(at(x + dx, y + dy), wall))).fold(1.0, f64::min);
                found.push((light(on(at(x, y), wall)) + 0.05) / (dark + 0.05));
            }
        }
    }
    assert!(found.len() > 300, "no letters: {}", found.len());
    found.sort_by(f64::total_cmp);
    found[found.len() / 10]
}

struct Panel {
    name: &'static str,
    at: Area,
    /// Where nothing but its ground is, a tile that is not in focus, and the one that is
    ground: (i32, i32),
    tile: (i32, i32),
    lit: Option<(i32, i32)>,
}

/// What opens it, a tile, and the one in focus: from the corner of the panel
type Opened = (&'static str, Option<Key>, (i32, i32), Option<(i32, i32)>);
const PANELS: [Opened; 5] = [
    ("recorder", Some(Key::Up), (276, 80), Some((32, 80))),
    ("settings", Some(Key::Down), (276, 80), Some((32, 80))),
    ("channels", Some(Key::Right), (26, 96), None),
    ("settings from the left", Some(Key::Left), (490, 300), None),
    ("Stop Analog?", None, (1386, 114), Some((1056, 114))),
];

/// One after the other: there is one receiver
fn open(w: &World, (name, key, tile, lit): Opened) -> (App, Panel, File) {
    let (mut app, lock) = w.analog();
    match key {
        Some(key) => app.open_bar(key),
        None => app.go(Place::Stop, 0),
    }
    if key == Some(Key::Left) {
        app.section(Place::General, 0);
        app.rail = false;
    }
    let at = app.frame().unwrap_or(area(bar::X, bar::Y, bar::W, bar::H));
    let there = |p: (i32, i32)| (at.x + p.0, at.y + p.1);
    (app, Panel { name, at, ground: there((at.w / 2, at.h - 5)), tile: there(tile), lit: lit.map(there) }, lock)
}

#[test]
fn the_panels() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    let mut wrong = vec![];
    let mut screen = Screen::unseen(c"home").unwrap();
    home_pages::run_page::picture(screen.canvas());
    let below = screen.pixels().unwrap().to_vec();
    for opened in PANELS {
        let (mut app, p, _lock) = open(&w, opened);
        let steps: Vec<_> = (0..=100).step_by(10).map(|n| seen(&mut app, n)).collect();
        (0..).step_by(10).zip(&steps).for_each(|(n, all)| keep(p.name, n, all));
        let of = |at: (i32, i32)| comes_through(&steps, &below, at);
        let (ground, tile, lit) = (of(p.ground), of(p.tile), p.lit.map(of));
        println!("{}: ground {ground:?}, tile {tile:?}, in focus {lit:?}", p.name);
        // what it says, and even
        if (0..).step_by(10).zip(&ground).any(|(n, is): (i32, _)| (n - is).abs() > 1) {
            wrong.push(format!("{}: ground {ground:?}", p.name));
        }
        // as delivered, at 60 (100 before): 28 % through a tile, 17 % through the one in focus. On the simulator's own picture it is not known as well
        let liked = |t: &[i32], was: i32| p.name == "Stop Analog?" || (was - 2..=was).contains(&t[6]);
        if (tile[0], tile[10]) != (0, 100) || !liked(&tile, 28) || tile.windows(2).any(|s| s[1] - s[0] < 4) {
            wrong.push(format!("{}: tile", p.name));
        }
        // still to be found. By its colour it looks like 12 more than it is
        let most = if p.name == "Stop Analog?" { 55 } else { 45 };
        if lit.as_ref().is_some_and(|t| t[0] != 0 || !liked(t, 17) || t[10] > most || t.windows(2).any(|s| s[1] - s[0] < 2)) {
            wrong.push(format!("{}: tile in focus", p.name));
        }
        for (n, all) in [(0, &steps[0]), (60, &steps[6]), (100, &steps[10])] {
            let (white, black) = (letters(all, p.at, 255), letters(all, p.at, 0));
            println!("  at {n} %: letters {white:.1} to 1 over white, {black:.1} over black");
            if white < READ || black < READ {
                wrong.push(format!("{}: letters at {n} %: {white:.1}, {black:.1}", p.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
