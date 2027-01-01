//! What the pages know of Home, and what they may want of it.

use crate::afresh::{File, Files};
use crate::all_drones::Found;
use crate::auto_record::Backpack;
use crate::cable_card;
use crate::channels::Source;
use crate::clearing;
use crate::fleet::{Craft, Fleet};
use crate::health::Health;
use crate::levels::Levels;
use crate::link::Stands;
use crate::logos::Logos;
use crate::logs::{Level, Line, Logs};
use crate::look;
use crate::offers;
use crate::on_now::On;
use crate::osd_set::OsdSet;
use crate::own_set::What;
use crate::parts::Parts;
use crate::photo::Photos;
use crate::plugins::Plugins;
use crate::power::Do;
use crate::readings::Reading;
use crate::receive::engine_for;
use crate::recordings::{self, Card};
use crate::region::Zone;
use crate::services::Services;
use crate::slot;
use crate::storage::Room;
use crate::tones::Tones;
use crate::transmitter_pages::NewKey;

/// A page, whatever it is about; numbered as in home.h
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub enum Place {
    #[default]
    Home = 0,
    Starting,
    Live,
    /// It did not start, or ended
    Failed,
    /// By hand
    Add,
    /// The plus of the first page (adding.rs)
    New,
    Craft,
    Delete,
    Channel,
    Name,
    Clips,
    Clip,
    ClipDelete,
    Play,
    /// A question before it plays, or before a video is made
    PlayAsk,
    Receivers,
    Sharing,
    System,
    Group,
    Part,
    Service,
    Status,
    About,
    Logs,
    Log,
    Power,
    Sure,
    /// Is the DJI aircraft on the ground?
    Ground,
    Bar,
    /// "Stop it?", over its picture
    Stop,
    /// DJI's own menu wants the radio, and an aircraft is armed
    DjiAsk,
    /// Only where Back goes: Home closes
    Out,
    /// The user's photo on a drone's tile, and what of a new one is on it (photo.rs)
    Picture,
    Crop,
    /// Back is held over a receiver's picture (back.rs)
    Hold,
    /// What can be done with a tile of the first page (tile.rs)
    Tile,
    /// What the goggles show over a picture (osd_page.rs)
    Osd,
    /// DJI as a receiver: its page, how to pair, its settings (dji_page.rs)
    Dji,
    DjiPair,
    DjiSettings,
    /// Settings: what is for the drone and its remote control
    Drone,
    /// Settings: Display, Sound, Device, Logs and About, each a row (general.rs). The numbers are addresses of the web page:
    /// 41 was "All receivers" (web.rs)
    General = 42,
    /// Of ELRS Backpack: a radio that says which drone is on, and its key (transmitter_pages.rs). 43 was the list of them
    Radio = 44,
    RadioDelete,
    RadioKey,
    /// Choosing one, seen behind the page
    Background,
    /// The drone's radio wants another channel (the app's radio_wish.rs). 48 was "Controls" (web.rs)
    VtxAsk = 49,
    /// The drone that is active now, before it is saved
    Current,
    /// Of fpvOS: whose rules count for the air unit, and the warning before another one (region_page.rs)
    Region,
    RegionAsk,
    /// The front camera, until the photo is taken
    Shoot,
    /// Analog's filters with levels (advanced.rs)
    Advanced,
    /// On/Off for each plugin (plugins.rs)
    Plugins,
    /// Whether a damaged file of Home's is to be moved aside (afresh.rs)
    Afresh,
}

impl Place {
    /// Those that are a list of rows
    pub(crate) const LISTS: [Place; 34] = [
        Place::Add,
        Place::New,
        Place::Craft,
        Place::Delete,
        Place::Clip,
        Place::ClipDelete,
        Place::Receivers,
        Place::Sharing,
        Place::System,
        Place::Group,
        Place::Part,
        Place::Service,
        Place::Status,
        Place::About,
        Place::Logs,
        Place::Log,
        Place::Power,
        Place::Sure,
        Place::Picture,
        Place::Tile,
        Place::Osd,
        Place::DjiSettings,
        Place::Drone,
        Place::General,
        Place::Radio,
        Place::RadioDelete,
        Place::RadioKey,
        Place::Background,
        Place::Current,
        Place::Region,
        Place::RegionAsk,
        Place::Advanced,
        Place::Plugins,
        Place::Afresh,
    ];

    pub fn list(number: i32) -> Option<Self> {
        Self::LISTS.into_iter().find(|p| *p as i32 == number)
    }

    pub fn from_number(number: i32) -> Option<Self> {
        let others = [
            Place::Home,
            Place::Starting,
            Place::Live,
            Place::Failed,
            Place::Channel,
            Place::Name,
            Place::Clips,
            Place::Play,
            Place::PlayAsk,
            Place::Ground,
            Place::Bar,
            Place::Dji,
            Place::DjiPair,
        ];
        Self::list(number).or_else(|| others.into_iter().find(|p| *p as i32 == number))
    }
}

/// Where Home is, and what the joystick is on
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Nav {
    pub place: Place,
    /// Which group, part, service or line the page is about
    pub at: usize,
    pub sel: usize,
    /// The row in focus, by what it is
    pub held: Option<(Place, i32)>,
    /// Settings: the focus is on its list of sections
    pub rail: bool,
    /// It has just come from there: no key since
    pub fresh: bool,
    /// It is over a picture, which is seen through it
    pub over: bool,
    /// How many pages Back goes through, and how many there were when Settings was opened
    pub depth: i32,
    pub base: i32,
    /// Settings: the page of a service or a part that has the place of a section
    pub root: Option<(Place, usize)>,
}

/// What stands against taking the radio from DJI's own link: with a DJI remote that ends the aircraft's control
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    #[default]
    Free,
    Linked,
    Lost,
    Unknown,
}

/// The receiver, and what it says about its picture
#[derive(Clone, Debug, Default)]
pub struct Receiver {
    /// What has the radio; `None`: DJI's own link
    pub running: Option<Craft>,
    pub scanning: bool,
    pub stopping: bool,
    /// One of ours has the radio, gets it or gives it back, or something listens. Not DJI's own link
    pub busy: bool,
    /// It starts, or changes its channel, behind another page
    pub quiet: bool,
    /// A drone may still fly on the last channel (Receive::goes_on): a press on a tile leads there, never to a scan
    pub goes_on: bool,
    /// `None`: it does not say
    pub picture: Option<bool>,
    pub signal: Option<i32>,
}

/// The look for an aircraft that was switched on
#[derive(Clone, Copy, Debug, Default)]
pub struct Search {
    /// The installed fpvOS can look
    pub able: bool,
    /// And one of its drones is in the list
    pub possible: bool,
    pub looking: bool,
    pub heard: Option<bool>,
}

/// The channels of a receiver, or of the aircraft that is edited
#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub receiver: Source,
    pub levels: Levels,
    /// Why there is none
    pub note: String,
    /// It was begun out of a picture: Back brings that again
    pub back: bool,
}

/// DJI's own link. `None`: it does not say
#[derive(Clone, Copy, Debug, Default)]
pub struct Dji {
    pub linked: Option<bool>,
    pub signal: Option<i32>,
    /// One was lost, and the user has not answered for it: it may still fly
    pub lost: bool,
}

/// Which log is shown
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogView {
    pub file: usize,
    pub level: Level,
    /// Empty: everybody
    pub who: String,
}

/// Home as it is at this moment
#[derive(Default)]
pub struct Home<'a> {
    pub parts: Parts,
    pub plugins: Plugins,
    pub services: Services,
    /// What it says of the aircraft, for "Auto-record"
    pub backpack: Backpack,
    pub fleet: Fleet,
    /// How the files stand that the user's own things are in
    pub files: Files,
    pub osd: OsdSet,
    /// Analog's picture for each camera, and the user's own look of HDZero's, as their page in Settings shows them
    pub tones: Tones,
    /// The drone of the list that is on. In `parts`, `tones` and `osd` are its own values where it has some
    pub on: Option<On>,
    /// The bandwidth that the receiver has, when it is not the common one (drone_values.rs)
    pub band: Option<String>,
    /// The OSD of all drones
    pub common_osd: OsdSet,
    pub own_look: look::Look,
    /// The user's photos of those that are on the screen
    pub photos: Photos,
    pub logos: Logos,
    pub health: Health,
    /// In the order of `What::ALL`
    pub readings: Vec<Reading>,
    /// Minutes until the battery is empty, or full
    pub battery_left: Option<i32>,
    pub charging: bool,
    /// Percent
    pub battery: Option<i32>,
    /// The rows that Status has had since it was opened
    pub on_status: Vec<(i32, String)>,
    /// The newest of all logs
    pub errors: Vec<Line>,
    pub logs: Logs,
    pub log: LogView,
    pub card: Card<'a>,
    /// That card: is it there, and open
    pub slot: slot::State,
    pub room: Room,
    /// The room behind Home is wanted and not there: nobody wears the goggles, or it is on its way
    pub room_waits: bool,
    /// Why, where that is known: "HDZero is running"
    pub room_why: String,
    /// It is on its way
    pub room_starts: bool,
    /// The icons of the top row with a ring round them, and where it is now, of `icons::STEPS`
    pub rings: Vec<&'static str>,
    pub ring_at: i32,
    pub clearing: clearing::Shown,
    pub cable_card: cable_card::Shown,
    pub receiver: Receiver,
    pub search: Search,
    /// Heard while nothing is connected
    pub found: Found,
    pub scan: Scan,
    /// The aircraft that is edited
    pub craft: Option<usize>,
    /// The current one, as it would be saved
    pub draft: Option<Craft>,
    /// Something says armed. Only while a drone is added
    pub armed: bool,
    /// What a question was asked for, and the aircraft it is about
    pub ground: Ground,
    pub dji: String,
    /// The number that the drone on DJI's link is known by. Empty: it does not say
    pub dji_id: String,
    pub link: Dji,
    /// What Home's part inside DJI's UI could do of the settings (radio/given.h); empty: it does not say
    pub given: String,
    /// Seconds of the clock
    pub wall: i64,
    /// What the radios say of the drones, while one may be offered
    pub calls: offers::Shown,
    /// The numbers of those that are paired
    pub radios: Vec<u8>,
    /// For the page that shows it
    pub new_key: Option<NewKey>,
    /// A computer walks through the pages, and takes pictures of them
    pub is_toured: bool,
    /// The row of this page with a password or a link that the user wants to see. Empty: none
    pub uncovered: String,
    /// The browser that asks is in a trusted network, and has not logged in
    pub is_guest: bool,
}

impl Home<'_> {
    pub fn edited(&self) -> Option<(usize, &Craft)> {
        self.craft.and_then(|i| Some((i, self.drone(i)?)))
    }

    /// The drone with this number in the list, unless its receiver is not in what is loaded: such a one is not shown, and stays in the
    /// list as it is. A receiver that is there and does not work is not missing
    pub fn drone(&self, i: usize) -> Option<&Craft> {
        self.fleet.crafts.get(i).filter(|c| self.runs(c) || self.engine(c.source).is_some())
    }

    /// The numbers of those that are shown, in the list's order
    pub fn drones(&self) -> Vec<usize> {
        (0..self.fleet.crafts.len()).filter(|i| self.drone(*i).is_some()).collect()
    }

    /// A receiver of ours has the radio
    pub fn receives(&self) -> Option<&Craft> {
        self.receiver.running.as_ref().filter(|c| c.source != Source::Dji)
    }

    /// Those on the first page, in the user's order: not those that are not in what is loaded. One that runs is there in any case: it is
    /// the way to its picture
    pub fn receivers(&self) -> Vec<Source> {
        let runs = |s: Source| self.receiver.running.as_ref().is_some_and(|c| c.source == s);
        self.fleet.order.into_iter().filter(|s| runs(*s) || !self.fleet.hidden[*s as usize] && self.engine(*s).is_some()).collect()
    }

    pub fn runs(&self, craft: &Craft) -> bool {
        self.receiver.running.as_ref().is_some_and(|c| c.is_same(craft))
    }

    /// The drone with this number is the one that is on
    pub fn is_the_one(&self, i: usize) -> bool {
        self.on.as_ref().is_some_and(|on| on.at == i)
    }

    /// The drone whose own values these are. `None`: they are those of all drones
    pub fn own_of(&self, what: What) -> Option<&str> {
        self.on.as_ref().filter(|on| on.has[what as usize]).map(|on| &*on.name)
    }

    /// Its radio says that it is on
    pub fn is_on(&self, craft: &Craft) -> bool {
        self.calls.on.iter().any(|i| self.fleet.crafts.get(*i) == Some(craft))
    }

    /// The program that receives it; `None`: not installed. DJI is always there
    pub fn engine(&self, source: Source) -> Option<&'static str> {
        engine_for(&|engine| self.parts.installed(engine), source)
    }
}

/// What a typed text is for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Typed {
    /// The name of the edited aircraft
    Name,
    /// And that on its radio
    RadioName,
    /// A setting of this part
    Part(usize),
    /// And of the service that the page is about
    Service,
    /// The goggles' name, wherever it is changed
    Goggles,
    /// The login of the whole device
    User,
    Password,
}

/// What the user wants, one after the other
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    /// To another page, on this row
    Go(Place, i32),
    /// To a page below this one, about this
    Enter(Place, usize),
    Leave,
    /// One of the sections of Settings
    Section(Place, usize),
    /// The list of aircraft as it is from now on
    Keep(Box<Fleet>),
    /// And what is shown over a picture
    KeepOsd(Box<OsdSet>),
    Tones(Tones),
    OwnLook(look::Look),
    Edit(usize),
    Draft(Box<Craft>),
    /// What the running receiver has is in the list now, with this name. Its radio is left alone
    Called(String),
    /// Of the edited aircraft, with the front camera
    TakePhoto,
    /// The first page begins at its first aircraft
    First,
    Scan(Source),
    Look,
    /// DJI's link ends. How many had been lost when the user was asked
    EndLink(i32),
    Type {
        title: String,
        text: String,
        key: String,
        most: usize,
        typed: Typed,
    },
    /// Settings of this part, until one cannot be saved
    Set(usize, Vec<(String, String)>),
    OpenPart(usize),
    /// Gives the part's program the screen: which part, and which of its entries
    Program(usize, usize),
    Press(usize, usize),
    /// The password or link in this row of a service, or covers it again
    Uncover(String),
    /// Sends away who watches: the row of the web page's program
    Unwatch(String),
    /// This plugin is loaded at the next start, or not
    Plugin(String, bool),
    /// Of the service that the page is about
    Ask {
        what: &'static str,
        a: String,
        b: String,
    },
    ShowLog(LogView),
    OpenLog {
        part: String,
        level: Level,
    },
    /// The question before it, and the answer yes to it
    Power(Do),
    PowerYes(Do),
    Card(recordings::Wish),
    Say(String),
    /// What Home has to say was read
    Quiet,
    Settings,
    /// The page of a service, or of the part that it was
    Service(&'static str),
    Start(Craft),
    /// DJI's own screen, with nothing of ours over it
    DjiLegacy,
    /// The picture that was left for a scan
    StartAgain,
    Pair,
    /// The channels of this receiver, with a scan
    Channels(Source),
    /// The same as a start: Back starts this one, the last channel
    ScanFirst(Craft),
    /// The tile in focus is pressed: let go it opens, held it shows what can be done with it
    PressTile,
    /// The tile with this number (tile.rs) is moved from now on
    Lift(usize),
    /// The last seconds of the newest recording
    Replay,
    /// Another channel, with the picture left on the screen
    Tune(Craft),
    /// A setting of the receiver that runs
    Adjust(String, String),
    /// The receiver's page in Settings; Back is the picture
    More,
    /// The goggles' own tiles: which of dji_set::KINDS, and whether up
    Display(usize, bool),
    /// Who may see the goggles' picture
    View(String),
    /// The panel with both, over the page that is open
    TopPanel,
    /// The oldest recordings are deleted by themselves, or not
    Clear(bool),
    /// Who gets the card at the cable
    CardOverUsb(cable_card::To),
    /// What is on the card
    LookAtCard,
    /// The recording that the page before is about
    About(usize),
    /// The receiver ends, and then the recording plays. Where to go when it may not end
    StopToPlay(Place, i32),
    /// To the first page, on this aircraft, or on its receiver
    HomeAt(Craft),
    /// A video is made: the user said that nothing is flying
    Make,
    /// They said of what they were asked about that it is disarmed
    Disarmed(Stands),
    /// The recording that was asked about plays, if nothing else stands against it
    PlayOn,
    /// The list of aircraft with what is not saved of it
    Remember(Box<Fleet>),
    /// This damaged file goes aside, and an empty one begins
    Afresh(File),
    /// Something looks different now
    Redraw,
    /// DJI's picture is to be seen: no question over it, and nothing that waits
    ShowPicture,
    /// Out of the player, or its question, to the page before
    LeavePlayer,
    /// In the bar over the picture
    BarSay(String),
    /// The channels are those of this receiver, not of an aircraft
    Receiver(Source),
    /// For the log
    Warn(String),
    /// A new key for this radio, on its page. Nothing is saved yet
    MakeKey(u8),
    KeepKey,
    DropRadio(u8),
    /// Whose rules count for fpvOS's air unit. `None`: DJI's file. Another one only from the page with the warning
    Region(Option<Zone>),
}
