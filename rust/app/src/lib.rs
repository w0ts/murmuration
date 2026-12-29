//! Home itself: what it knows, where it is, and what it does when a page wants something. The pages are home-pages, who has the
//! radio is home-radio, and the screen and the buttons are home-ui.

mod auto_record;
mod backdrop;
mod bar;
mod cable_card;
mod calls;
mod card;
mod clearing;
mod dji_panel;
mod djis_own;
mod go;
mod grant;
mod here;
mod hold;
mod keys;
mod leads;
mod look;
mod naming;
mod open_page;
mod photo;
mod picture;
mod places;
mod point;
mod power;
mod press;
mod radio_wish;
mod receiver;
mod remote;
mod room;
mod run;
mod screen;
mod secret;
mod strip;
#[cfg(test)]
mod walk_test;
mod web;

use std::cell::RefCell;
use std::ops::Range;

use home_disk::Radio;
use home_pages::back::Hold;
use home_pages::bar::Bar;
use home_pages::behind::Word;
use home_pages::beside;
use home_pages::channels::Source;
use home_pages::clearing::Why;
use home_pages::clips::Clips;
use home_pages::core_link::Core;
use home_pages::favourites::Favourites;
use home_pages::first::{Focus, Tile};
use home_pages::fleet::{self, Fleet};
use home_pages::health::Health;
use home_pages::home::{LogView, Place, Typed};
use home_pages::keyboard::Typing;
use home_pages::kit::Area;
use home_pages::life::Life;
use home_pages::link::Stands;
use home_pages::logs::{Line, Logs};
use home_pages::making::Making;
use home_pages::movie::Movie;
use home_pages::osd_set::OsdSet;
use home_pages::parts::Parts;
use home_pages::photo::{Crop, Photos};
use home_pages::play::Play;
use home_pages::previews::Album;
use home_pages::readings::{Meter, Reading};
use home_pages::receive::Receive;
use home_pages::receivers::Brought;
use home_pages::recorded_by::RecordedBy;
use home_pages::remote::Remote;
use home_pages::repeat::{LetsGo, Repeat};
use home_pages::search::Search;
use home_pages::slot::{self, Slot};
use home_pages::storage::Room;
use home_ui::arrows::Arrows;
use home_ui::button::Button;
use home_ui::Screen;

pub use places::Places;
pub use run::run;

const NOT_SAVED: &str = "Not saved: storage error";
/// Opening a page, with the storage busy
const SHOW_MS: u32 = 5000;

/// Where Back goes
#[derive(Clone, Copy, Debug)]
struct Step {
    place: Place,
    sel: i32,
    at: usize,
}

/// A program of a part has the screen, or gets it
#[derive(Debug)]
struct Program {
    part: usize,
    entry: usize,
    /// It has to have the screen by then. None: it was not asked yet
    until: Option<i64>,
    has_it: bool,
}

/// Asked for over another program's picture
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    Asked,
    /// Back leads from this page to the picture again
    Settings(Place),
}

#[derive(Debug, Default)]
struct Battery {
    percent: Option<i32>,
    charging: bool,
    /// Of the clock beside it
    minute: i64,
    /// The next look: it is a search in DJI's log
    next: i64,
}

/// The next looks
#[derive(Debug, Default)]
struct Next {
    parts: i64,
    readings: i64,
    log: i64,
    given: i64,
    /// The card
    slot: i64,
    room: i64,
    /// Whose turn it is at the recorder
    turn: i64,
    /// When Home says that it is there, for the notes about the recordings
    here: i64,
    cover: i64,
    /// The screen was refused: not before
    screen: i64,
}

/// The recordings, and what is read of each when it is needed
#[derive(Default)]
struct Recordings {
    clips: Clips,
    /// The card they are on
    slot: slot::State,
    room: Room,
    /// The card goes to a computer at the cable
    lends: bool,
    /// DJI's system was asked for the card, then
    slot_asked: Option<i64>,
    /// It was asked for since the computer has let go of it
    slot_tried: bool,
    /// Why it did not come, for the page
    slot_trouble: &'static str,
    movies: RefCell<Vec<Movie>>,
    by: RecordedBy,
    favourites: Favourites,
    /// The next look whether the oldest has to go, and why the last one deleted nothing
    clear_at: i64,
    not_cleared: Option<Why>,
    shown: Shown,
    /// Made with the first look at them
    album: Option<Album>,
    making: Making,
    /// The video that is made has no on-screen data
    bare: bool,
}

/// The gallery as it is on the screen
#[derive(Default)]
struct Shown {
    /// How far it is moved up
    scroll: i32,
    /// These are seen
    seen: Range<usize>,
    /// Since when it moves through the months
    moved_at: Option<i64>,
    /// The joystick is pressed on one, since then
    pressed_at: Option<i64>,
}

/// Another program's picture, as AirPlay's: Home is out of its way
#[derive(Default)]
struct Cover {
    is: bool,
    /// When it was last there
    at: i64,
    away: bool,
    over: Option<Over>,
}

/// What Back did last, and whether it is held
#[derive(Default)]
struct Backs {
    hold: Hold,
    /// Presses over the picture that have not opened Home yet
    asks: u32,
    opened: Option<i64>,
    held_at: Option<i64>,
    /// Home opens because of it
    shows: bool,
}

/// A tile of an aircraft or a receiver on the first page, and the joystick is not let go yet
#[derive(Clone, Debug)]
struct Pressed {
    /// The one that is meant, wherever it is by now
    tile: Tile,
    at: i64,
    /// Somebody has looked whether it is let go
    seen: i64,
}

pub struct App {
    places: Places,
    now: i64,
    screen: Option<Screen>,
    /// The joystick, while Home is hidden
    arrows: Arrows,
    /// The screen that is open is only as large as this
    frame: Option<Area>,
    life: Life,
    dirty: bool,
    quit: bool,
    drew: bool,

    place: Place,
    /// The row, the cell or the answer in focus. Below 0: none
    sel: i32,
    /// Which group, part, service or line the page is about
    at: usize,
    trail: Vec<Step>,
    /// Settings: how deep it was opened, and the focus is on its list of sections
    base: usize,
    rail: bool,
    /// No key since it went from the list into the section
    fresh: bool,
    held: Option<(Place, i32)>,
    focus: Focus,
    typing: Typing,
    typed: Option<(Typed, String)>,
    /// The aircraft that is edited; or the receiver whose channel is chosen
    craft: Option<usize>,
    /// The current drone, before it is saved
    draft: Option<fleet::Craft>,
    photos: Photos,
    /// A photo was taken: what of it is on the tile
    crop: Option<Crop>,
    receiver: Source,
    notice: String,
    back: Button,
    backs: Backs,
    next: Next,
    repeat: Repeat,
    /// Where a direction began to be held
    held_on: Option<keys::Here>,
    /// The directions, and the press: they may be two devices
    lets_go: [LetsGo; 2],
    key_at: i64,
    /// The last round with one of the real buttons down
    real_at: i64,

    parts: Parts,
    core: Core,
    auto_record: auto_record::Runs,
    /// What each service said last, and how many were left out
    told: Vec<String>,
    left_out: usize,
    health: Health,
    meter: Meter,
    readings: Vec<Reading>,
    battery: Battery,
    errors: Vec<Line>,
    logs: Logs,
    log: LogView,
    given: String,
    /// What a question of the Power page was asked for
    asked: Stands,

    fleet: Fleet,
    osd: OsdSet,
    brought: Vec<Brought>,
    /// None: the storage cannot be written
    radio: Option<Radio>,
    /// The program that has, or last had, the radio
    engine: String,
    receive: Receive,
    search: Search,
    /// fpvOS pairs as soon as its picture has the screen
    pair: bool,
    bar: Bar,
    /// Seconds without a signal, for an open panel, and the next look
    lost: Option<i64>,
    signs_at: i64,
    /// The push that opened it, until its first picture is there
    pushed_at: Option<i64>,
    /// The tile in focus is pressed
    pressed: Option<Pressed>,
    /// Where our panel is, for the receiver below it
    behind: Word,
    behind_buttons: Word,
    /// Of the page as it was drawn last, over the room
    buttons: Vec<(Area, i32)>,
    spots: home_pages::spots::Spots,
    /// The page that the web server was told
    page_said: i64,
    /// The goggles' cameras behind Home, and since when nothing stands against them
    room: room::Room,
    /// What is behind the pages else
    sky: backdrop::Behind,
    room_since: Option<i64>,
    beside: beside::Word,
    /// Our panel over DJI's picture
    over_dji: dji_panel::OverDji,
    djis_own: djis_own::DjisOwn,
    heard_at: i64,

    recordings: Recordings,
    naming: naming::Naming,
    slot: Slot,
    play: Play,
    program: Option<Program>,
    cover: Cover,
    calls: calls::Calls,
    radio_wishes: radio_wish::RadioWishes,
    here: here::Here,
    open_page: open_page::OpenPage,
    secret: secret::Secret,
    web: web::Web,
    remote: Remote,
    /// Why the page's buttons do not count, and when that was looked at
    remote_off: (Option<&'static str>, i64),
    /// Pressed there while Home is hidden
    remote_asks: Option<home_ui::Key>,
}

impl App {
    /// `life`: the lock is ours. Nothing is looked at yet
    fn new(places: Places, life: Life, now: i64) -> Self {
        Self {
            now,
            screen: None,
            arrows: Arrows::new(),
            frame: None,
            life,
            dirty: true,
            quit: false,
            drew: false,
            place: Place::Home,
            sel: 0,
            at: 0,
            trail: Vec::new(),
            base: 0,
            rail: false,
            fresh: false,
            held: None,
            focus: Focus::default(),
            typing: Typing::default(),
            typed: None,
            craft: Some(0),
            draft: None,
            photos: Photos::new(places.photos()),
            crop: None,
            receiver: Source::default(),
            notice: String::new(),
            back: Button::new(&places.root),
            backs: Backs::default(),
            next: Next::default(),
            repeat: Repeat::default(),
            held_on: None,
            lets_go: Default::default(),
            key_at: 0,
            real_at: i64::MIN / 2,
            parts: Parts::load(),
            core: Core::default(),
            auto_record: auto_record::Runs::default(),
            told: Vec::new(),
            left_out: 0,
            health: Health::default(),
            meter: Meter::default(),
            readings: Vec::new(),
            battery: Battery::default(),
            errors: Vec::new(),
            logs: Logs::default(),
            log: LogView::default(),
            given: String::new(),
            asked: Stands::default(),
            fleet: fleet::load(&places.fleet()),
            osd: OsdSet::load(&places.osd()),
            brought: Vec::new(),
            radio: None,
            engine: String::new(),
            receive: Receive::new(places.root.clone()),
            search: Search::new(false),
            pair: false,
            bar: Bar::default(),
            lost: None,
            signs_at: 0,
            pushed_at: None,
            pressed: None,
            behind: Word::default(),
            behind_buttons: Word::default(),
            buttons: vec![],
            spots: home_pages::spots::Spots::default(),
            page_said: 0,
            room: room::Room::default(),
            sky: backdrop::Behind::default(),
            room_since: None,
            beside: beside::Word::default(),
            over_dji: dji_panel::OverDji::default(),
            djis_own: djis_own::DjisOwn::default(),
            heard_at: 0,
            recordings: Recordings { by: RecordedBy::load(places.recorded_by()), favourites: Favourites::load(places.favourites()), ..Recordings::default() },
            naming: naming::Naming::load(places.flight()),
            slot: Slot::default(),
            play: Play::default(),
            program: None,
            cover: Cover::default(),
            calls: calls::Calls::load(&places),
            radio_wishes: radio_wish::RadioWishes::new(&places),
            here: here::Here::default(),
            open_page: open_page::OpenPage::default(),
            secret: secret::Secret::default(),
            web: web::Web::default(),
            remote: Remote::default(),
            remote_off: (None, i64::MIN / 2),
            remote_asks: None,
            places,
        }
    }
}
