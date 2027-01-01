//! Who may see which picture: one setting for each, the same for all who show it.

/// What there is to see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// All that is in the goggles.
    View,
    /// Only what the receiver gets, made for this: without menus, and with less to send.
    Feed,
}

impl Picture {
    pub const ALL: [Picture; 2] = [Picture::View, Picture::Feed];

    pub fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == word)
    }

    pub fn name(self) -> &'static str {
        match self {
            Picture::View => "view",
            Picture::Feed => "feed",
        }
    }

    /// For the user, when it is switched off.
    pub fn off(self) -> &'static str {
        match self {
            Picture::View => OFF,
            Picture::Feed => "Drone view is off",
        }
    }
}

/// The settings "Goggles view" and "Drone view".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Off,
    Password,
    Open,
}

/// In the order in which they are shown. The view has only the first two, see [`modes`].
pub const MODES: [(Mode, &str); 3] = [
    (Mode::Off, "Off"),
    (Mode::Password, "With password"),
    (Mode::Open, "Open"),
];

/// What the user can choose. The view has all menus in it: without the login nobody gets it over the Wi-Fi.
pub fn modes(picture: Picture) -> &'static [(Mode, &'static str)] {
    match picture {
        Picture::View => &MODES[..2],
        Picture::Feed => &MODES,
    }
}

/// What somebody asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// DJI's camera.
    Camera,
    Of(Picture),
}

impl Wanted {
    pub const ALL: [Wanted; 3] = [
        Wanted::Camera,
        Wanted::Of(Picture::View),
        Wanted::Of(Picture::Feed),
    ];

    pub fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == word)
    }

    pub fn name(self) -> &'static str {
        match self {
            Wanted::Camera => "camera",
            Wanted::Of(picture) => picture.name(),
        }
    }
}

impl Mode {
    /// What nobody knows is off.
    pub fn of(value: &str) -> Self {
        let known = MODES.iter().find(|(_, name)| *name == value);
        known.map_or(Mode::Off, |(mode, _)| *mode)
    }

    pub fn name(self) -> &'static str {
        let known = MODES.iter().find(|(mode, _)| *mode == self);
        known.map_or("Off", |(_, name)| name)
    }
}

/// Who asks for the picture, each for its own viewers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// The web page. It asks each browser for the login itself, see [`crate::client::Share::rights`].
    Page,
    /// A computer on the USB cable: who may use `adb` there may do everything already.
    PcUsb,
    /// A computer in a network that the user trusts.
    PcTrusted,
    /// Any other one. Its program knows no password.
    Pc,
    /// Chosen on the goggles, and paired with a code.
    Tv,
}

const NAMES: [(Who, &str); 5] = [
    (Who::Page, "page"),
    (Who::PcUsb, "pc-usb"),
    (Who::PcTrusted, "pc-trusted"),
    (Who::Pc, "pc"),
    (Who::Tv, "tv"),
];

impl Who {
    /// Whether it may get pictures with login data in them. The web page knows its browsers, and keeps them from those that may not. The
    /// other computers' programs have no login, and a TV stands where others see it.
    pub fn sees_all(self) -> bool {
        matches!(self, Who::Page | Who::PcUsb)
    }

    /// Its pictures go over the Wi-Fi, once. The web page says itself how much its browsers get.
    pub fn is_far(self) -> bool {
        !matches!(self, Who::Page | Who::PcUsb)
    }

    pub fn of(word: &str) -> Option<Self> {
        let known = NAMES.iter().find(|(_, name)| *name == word);
        known.map(|(who, _)| *who)
    }

    pub fn name(self) -> &'static str {
        let known = NAMES.iter().find(|(who, _)| *who == self);
        known.map_or("", |(_, name)| name)
    }
}

/// For the user.
pub const OFF: &str = "Goggles view is off";
pub const NEEDS_PASSWORD: &str = "Password required. Use USB, trusted Wi-Fi or the web page";
/// The view, to a computer's program over the Wi-Fi: it knows no password.
pub const NEEDS_LOGIN: &str = "Goggles view: USB or web page with login";

/// What the user has set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    pub view: Mode,
    pub feed: Mode,
    /// These goggles had Screen mirroring before there were these settings, and nobody has chosen since: PC and TV get what they got.
    pub as_before: bool,
}

impl Rules {
    pub fn mode(self, picture: Picture) -> Mode {
        match picture {
            // goggles in use before may still say so
            Picture::View if self.view == Mode::Open => Mode::Password,
            Picture::View => self.view,
            Picture::Feed => self.feed,
        }
    }

    /// Whether viewers get the front cameras' picture. It shows the pilot's room: only where the goggles' view itself is switched on, not by
    /// `as_before` alone. Else Home closes the cameras while somebody watches (`rust/app/src/room.rs`).
    pub fn has_room(self) -> bool {
        self.mode(Picture::View) != Mode::Off
    }

    /// PC and TV as they were before: they had the whole view. Over the Wi-Fi a PC has it no more: nobody asks its user for a login.
    fn is_kept(self, who: Who, picture: Picture) -> bool {
        self.as_before && matches!(who, Who::PcUsb | Who::Tv) && picture == Picture::View
    }

    /// Whether it may see DJI's camera, which has no setting of its own yet: any PC as the drone's video, or as before.
    pub fn lets_in(self, who: Who) -> Result<(), &'static str> {
        match who {
            Who::Pc if !self.as_before && self.feed != Mode::Open => Err(NEEDS_PASSWORD),
            _ => Ok(()),
        }
    }

    /// Whether the camera stops for a receiver or a drone: who comes in without any password gets nothing of a flight.
    pub fn is_camera_bound(self, who: Who) -> bool {
        who == Who::Pc && !self.as_before
    }

    fn knows(self, who: Who, picture: Picture) -> Result<(), &'static str> {
        match (who, picture) {
            (Who::Pc | Who::PcTrusted, Picture::View) => Err(NEEDS_LOGIN),
            (Who::Pc, Picture::Feed) if self.feed != Mode::Open => Err(NEEDS_PASSWORD),
            _ => Ok(()),
        }
    }

    pub fn shows(self, who: Who, picture: Picture) -> Result<(), &'static str> {
        if self.mode(picture) == Mode::Off && !self.is_kept(who, picture) {
            return Err(picture.off());
        }
        self.knows(who, picture)
    }

    /// Whether it stops for a receiver or a drone.
    pub fn is_bound(self, who: Who, picture: Picture) -> bool {
        !self.is_kept(who, picture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Who; 5] = [Who::Page, Who::PcUsb, Who::PcTrusted, Who::Pc, Who::Tv];

    fn seen_by(view: Mode, as_before: bool) -> Vec<Who> {
        let rules = Rules {
            view,
            as_before,
            ..Rules::default()
        };
        assert!(ALL.iter().all(|w| rules.shows(*w, Picture::Feed).is_err()));
        ALL.into_iter()
            .filter(|w| rules.shows(*w, Picture::View).is_ok())
            .collect()
    }

    #[test]
    fn each_picture_has_its_own_setting() {
        let rules = Rules {
            feed: Mode::Open,
            as_before: true,
            ..Rules::default()
        };
        assert!(ALL.iter().all(|w| rules.shows(*w, Picture::Feed).is_ok()));
        assert_eq!(rules.shows(Who::Page, Picture::View), Err(OFF));
        assert!(ALL.iter().all(|w| rules.lets_in(*w).is_ok()));
        assert!(ALL.iter().all(|w| rules.is_bound(*w, Picture::Feed)));
        assert_eq!(
            Picture::ALL.map(|p| Picture::of(p.name())),
            Picture::ALL.map(Some)
        );
    }

    #[test]
    fn one_setting_for_all() {
        assert_eq!(seen_by(Mode::Off, false), []);
        // the web page asks each browser itself
        let known = [Who::Page, Who::PcUsb, Who::Tv];
        assert_eq!(seen_by(Mode::Password, false), known);
        assert_eq!(Rules::default().view, Mode::Off, "closed until it is known");
    }

    /// With all menus in it, it is for who has logged in, for the cable, and for a TV that the user has chosen on the goggles.
    #[test]
    fn nobody_opens_the_view_to_everybody() {
        let known = [Who::Page, Who::PcUsb, Who::Tv];
        for as_before in [false, true] {
            assert_eq!(seen_by(Mode::Open, as_before), known);
        }
        let rules = Rules {
            view: Mode::Open,
            ..Rules::default()
        };
        assert_eq!(rules.mode(Picture::View), Mode::Password);
        for who in [Who::Pc, Who::PcTrusted] {
            assert_eq!(rules.shows(who, Picture::View), Err(NEEDS_LOGIN));
        }
        assert_eq!(
            Picture::ALL.map(|p| modes(p).iter().any(|(m, _)| *m == Mode::Open)),
            [false, true]
        );
    }

    #[test]
    fn until_somebody_chooses_usb_and_tv_go_on() {
        assert_eq!(
            seen_by(Mode::Password, true),
            [Who::Page, Who::PcUsb, Who::Tv]
        );
        let rules = Rules {
            view: Mode::Password,
            as_before: true,
            ..Rules::default()
        };
        let is_bound = |who| rules.is_bound(who, Picture::View);
        assert!(is_bound(Who::Page) && !is_bound(Who::PcUsb) && !is_bound(Who::Tv));
        assert!(rules.lets_in(Who::Pc).is_ok() && !rules.is_camera_bound(Who::Pc));
        let rules = Rules {
            as_before: false,
            ..rules
        };
        assert!(ALL.into_iter().all(|w| rules.is_bound(w, Picture::View)));
    }

    #[test]
    fn off_closes_the_port_for_djis_camera_too() {
        let rules = Rules::default();
        assert!(rules.lets_in(Who::Pc).is_err() && rules.lets_in(Who::PcUsb).is_ok());
    }

    /// The pilot's room is as private as the goggles' own screen, and never for who may only see the drone.
    #[test]
    fn the_front_cameras_are_for_who_may_see_the_goggles_screen() {
        for (view, has) in [
            (Mode::Off, false),
            (Mode::Password, true),
            (Mode::Open, true),
        ] {
            for as_before in [false, true] {
                let rules = Rules {
                    view,
                    feed: Mode::Open,
                    as_before,
                };
                assert_eq!(rules.has_room(), has, "{view:?} {as_before}");
            }
        }
        assert!(!Rules::default().has_room(), "closed until it is known");
    }

    #[test]
    fn words_there_and_back() {
        assert!(ALL.into_iter().all(|w| Who::of(w.name()) == Some(w)));
        assert!(Wanted::ALL
            .into_iter()
            .all(|w| Wanted::of(w.name()) == Some(w)));
        assert!(MODES.into_iter().all(|(m, _)| Mode::of(m.name()) == m));
        assert_eq!((Who::of("x"), Mode::of("x")), (None, Mode::Off));
    }
}
