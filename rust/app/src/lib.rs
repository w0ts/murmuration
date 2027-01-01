//! Home itself: what it knows, where it is, and what it does when a page wants something. The pages are home-pages, who has the
//! radio is home-radio, and the screen and the buttons are home-ui.

mod all_drones;
mod auto_record;
mod backdrop;
mod bar;
mod browse;
mod cable_card;
mod calls;
mod card;
mod card_look;
mod clearing;
mod dji_off;
mod dji_panel;
mod djis_keys;
mod djis_own;
mod drone_values;
mod eye;
mod files;
mod go;
mod grant;
mod held;
mod here;
mod hold;
mod hud;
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
mod rest;
mod ring;
mod room;
mod run;
mod screen;
mod secret;
mod strip;
mod times;
mod top_panel;
#[cfg(test)]
mod walk_test;
mod web;
mod web_slides;

use std::cell::RefCell;
use std::ops::Range;

use home_disk::Radio;
use home_pages::back::Hold;
use home_pages::bar::Bar;
use home_pages::behind::Word;
use home_pages::beside;
use home_pages::channels::Source;
use home_pages::clearing::Why;
use home_pages::clips::{Clip, Clips};
use home_pages::core_link::Core;
use home_pages::dji_set::DjiSet;
use home_pages::favourites::Favourites;
use home_pages::first::{Focus, Tile};
use home_pages::fleet::{self, Fleet};
use home_pages::fpvos::held::Held;
use home_pages::health::Health;
use home_pages::home::{LogView, Place, Typed};
use home_pages::keyboard::Typing;
use home_pages::kit::Area;
use home_pages::life::Life;
use home_pages::link::Stands;
use home_pages::logos::Logos;
use home_pages::logs::{Errors, Line, Logs};
use home_pages::making::Making;
use home_pages::movie::Movie;
use home_pages::osd_set::OsdSet;
use home_pages::parts::Parts;
use home_pages::photo::{Crop, Photos};
use home_pages::play::Play;
use home_pages::plugins::Plugins;
use home_pages::positions::Positions;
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
use home_ui::{tg, Screen};

use crate::card_look::Looking;

pub use eye::Camera;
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
    /// Whether a recording has ended
    ended: i64,
    /// Whether files have come or gone
    watch: i64,
    /// After a look at the card that could not begin
    look: i64,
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
    /// The one whose page, or question, was opened. The list may be another one by now (find_open)
    open: Option<Clip>,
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
    /// A browser asked for the recordings
    web_wants: Option<i64>,
    movies: RefCell<Vec<Movie>>,
    /// Which have one next to them, for the web page's warning
    positions: Positions,
    /// Raised with each list: a look at the one before counts no longer
    nth: u32,
    looking: Option<Looking>,
    /// No longer in the list; their small pictures are still there
    gone: Vec<Clip>,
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
    /// With the last look Home was where Back held stops a receiver
    was_here: bool,
    /// And which receiver ran then
    of: Option<(Source, String)>,
    /// In this round somebody has looked
    looked: bool,
    /// More of the processor
    hurries: bool,
    /// Presses over the picture that have not opened Home yet
    asks: u32,
    opened: Option<i64>,
    held_at: Option<i64>,
    /// Home opens because of it
    shows: bool,
}

/// What the joystick is down on, on the first page
#[derive(Clone, Debug, PartialEq, Eq)]
enum On {
    /// An aircraft, a receiver or a recording: the one that is meant, wherever it is by now
    Tile(Tile),
    /// All others act at the press itself. It is only seen until it is let go
    Done(Focus),
}

/// The joystick is not let go yet
#[derive(Clone, Debug)]
struct Pressed {
    on: On,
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
    /// The service or part whose page is a section now
    root: Option<(Place, usize)>,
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
    logos: Logos,
    /// A photo was taken: what of it is on the tile
    crop: Option<Crop>,
    shoot: photo::Shoot,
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
    /// The last key on a page of rows
    listed: keys::Came,
    /// When a direction that was held was seen to be let go
    pushed_until: i64,
    /// When the last key was pressed
    pressed_at: i64,
    times: times::Times,
    /// The last round with one of the real buttons down
    real_at: i64,

    parts: Parts,
    plugins: Plugins,
    core: Core,
    /// The air unit's power and bandwidth
    vtx: Held,
    auto_record: auto_record::Runs,
    /// What each service said last, and how many were left out
    told: Vec<String>,
    left_out: usize,
    health: Health,
    meter: Meter,
    readings: Vec<Reading>,
    battery: Battery,
    errors: Vec<Line>,
    log_errors: Errors,
    /// Settings was opened, and nobody has looked at them since
    settings_due: bool,
    /// The rows of Status since it was opened
    on_status: Vec<(i32, String)>,
    logs: Logs,
    log: LogView,
    given: String,
    /// What a question of the Power page was asked for
    asked: Stands,

    fleet: Fleet,
    files: files::Trouble,
    /// Of all drones
    osd: OsdSet,
    drone: drone_values::DroneValues,
    brought: Vec<Brought>,
    /// None: the storage cannot be written
    radio: Option<Radio>,
    /// The program that has, or last had, the radio
    engine: String,
    receive: Receive,
    search: Search,
    all_drones: all_drones::Runs,
    dji_off: dji_off::Runs,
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
    /// What was said there last, and from which page on
    buttons_from: (Option<String>, u32),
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
    ring: ring::Ring,
    beside: beside::Word,
    beside_armed: beside::Armed,
    /// The panel over a page, and what the goggles' display is set to, by DJI's word
    top: top_panel::Top,
    display: DjiSet,
    /// Our panel over DJI's picture
    over_dji: dji_panel::OverDji,
    djis_own: djis_own::DjisOwn,
    djis_keys: djis_keys::DjisKeys,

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
    remote_off: remote::Off,
    /// Pressed there while Home is hidden
    remote_asks: Option<home_ui::Key>,
    /// What was pressed there that may end the connection, and when
    remote_cuts: Option<remote::Cut>,
    /// The page now, and the first one from which presses from there alone have led to it
    remote_way: (i64, i64),
    /// The page of `remote_way` is a question
    remote_asked: bool,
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
            root: None,
            rail: false,
            fresh: false,
            held: None,
            focus: Focus::default(),
            typing: Typing::default(),
            typed: None,
            craft: Some(0),
            draft: None,
            photos: Photos::new(places.photos()),
            logos: Logos::read(&places.logos(), |name| tg::installed(&format!("mods/home/assets/logo-{name}.tgl"))),
            crop: None,
            shoot: photo::Shoot::default(),
            receiver: Source::default(),
            notice: String::new(),
            back: Button::new(&places.root),
            backs: Backs::default(),
            next: Next::default(),
            repeat: Repeat::default(),
            held_on: None,
            lets_go: Default::default(),
            key_at: 0,
            listed: keys::Came::NEVER,
            pushed_until: i64::MIN / 2,
            pressed_at: 0,
            times: times::Times::default(),
            real_at: i64::MIN / 2,
            parts: Parts::load(),
            plugins: Plugins::load(),
            core: Core::default(),
            vtx: Held::new(&places.root),
            auto_record: auto_record::Runs::default(),
            told: Vec::new(),
            left_out: 0,
            health: Health::default(),
            meter: Meter::default(),
            readings: Vec::new(),
            battery: Battery::default(),
            errors: Vec::new(),
            log_errors: Errors::default(),
            settings_due: false,
            on_status: Vec::new(),
            logs: Logs::default(),
            log: LogView::default(),
            given: String::new(),
            asked: Stands::default(),
            fleet: fleet::load(&places.fleet()),
            files: files::Trouble::default(),
            osd: OsdSet::load(&places.osd()),
            drone: drone_values::DroneValues::default(),
            brought: Vec::new(),
            radio: None,
            engine: String::new(),
            receive: Receive::new(places.root.clone()),
            search: Search::new(false),
            all_drones: all_drones::Runs::default(),
            dji_off: dji_off::Runs::default(),
            pair: false,
            bar: Bar::default(),
            lost: None,
            signs_at: 0,
            pushed_at: None,
            pressed: None,
            behind: Word::default(),
            behind_buttons: Word::default(),
            buttons_from: (None, 0),
            buttons: vec![],
            spots: home_pages::spots::Spots::default(),
            page_said: 0,
            room: room::Room::new(&places.root),
            sky: backdrop::Behind::default(),
            room_since: None,
            ring: ring::Ring::default(),
            beside: beside::Word::default(),
            beside_armed: beside::Armed::default(),
            top: top_panel::Top::default(),
            display: DjiSet::default(),
            over_dji: dji_panel::OverDji::default(),
            djis_own: djis_own::DjisOwn::default(),
            djis_keys: djis_keys::DjisKeys::new(&places),
            recordings: Recordings { by: RecordedBy::load(places.recorded_by()), favourites: Favourites::load(places.favourites()), ..Recordings::default() },
            naming: naming::Naming::load(places.flight()),
            slot: slot::open(),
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
            remote_off: remote::Off::default(),
            remote_asks: None,
            remote_cuts: None,
            remote_way: (0, 0),
            remote_asked: false,
            places,
        }
    }
}
