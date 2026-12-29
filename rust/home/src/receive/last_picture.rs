//! When there was a picture last, for the Home that starts next: a drone that has lost its video looks as if there were none. In run/,
//! which a restart of the goggles empties.

use std::fs;

use super::{Receive, Turn};
use crate::channels::Source;
use crate::home::Wish;
use crate::notes::{beginning, field, of_boot, read, store};

const FILE: &str = "picture";
/// While there is one
const EVERY_MS: i64 = 5_000;
/// The first Home after power-on begins within it
const JUST_ON_MS: i64 = 300_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Kept {
    of: (Source, String, i64),
    armed: Option<bool>,
}

impl Kept {
    fn parse(text: &str, now: i64) -> Option<Self> {
        let at = field(text, "at")?.parse::<i64>().ok().filter(|at| *at >= 0)?;
        let source = Source::from_id(field(text, "source")?)?;
        let armed = match field(text, "armed") {
            None => None,
            Some("0") => Some(false),
            Some("1") => Some(true),
            Some(_) => return None,
        };
        Some(Self { of: (source, field(text, "channel")?.into(), at.min(now)), armed })
    }

    fn text(&self) -> String {
        let (source, channel, at) = &self.of;
        let armed = self.armed.map_or("", |armed| if armed { "armed=1\n" } else { "armed=0\n" });
        format!("at={at}\nsource={}\nchannel={channel}\n{armed}", source.about().id)
    }

    /// Whether the file has to be written for this one, after `was`
    fn is_news(&self, was: Option<&Self>, there: bool) -> bool {
        was.is_none_or(|was| {
            let same = (self.of.0, &self.of.1, self.armed) == (was.of.0, &was.of.1, was.armed);
            !same || if there { self.of.2 - was.of.2 >= EVERY_MS } else { self.of.2 != was.of.2 }
        })
    }
}

impl Receive {
    /// For Home when it starts
    pub fn load_picture(&mut self, t: &mut Turn) {
        let (now, boot) = (t.a.now, t.radio.boot().to_owned());
        let text = read(&self.file(FILE), 255);
        let ours = text.as_deref().and_then(|text| of_boot(text, &boot));
        match ours {
            // none so far
            Some(text) if field(text, "at").is_none() => {}
            Some(text) => match Kept::parse(text, now) {
                Some(kept) => {
                    self.picture_of = Some(kept.of.clone());
                    self.last_armed = kept.armed;
                    self.kept = Some(kept);
                }
                None => self.unknown_at = Some(now),
            },
            None if now < JUST_ON_MS && self.is_first(&boot) => self.write_picture(t, ""),
            None => self.unknown_at = Some(now),
        }
    }

    /// No Home has begun since power-on
    fn is_first(&self, boot: &str) -> bool {
        let began = beginning(&self.root.join("run/home/boot"), 63).unwrap_or_default();
        !boot.is_empty() && began.lines().next() != Some(boot)
    }

    /// `there`: there is one at this moment
    pub(super) fn keep_picture(&mut self, t: &mut Turn, there: bool) {
        let Some(of) = self.picture_of.clone() else { return };
        let new = Kept { of, armed: self.last_armed };
        if new.is_news(self.kept.as_ref(), there) {
            let text = new.text();
            self.kept = Some(new);
            self.write_picture(t, &text);
        }
    }

    fn write_picture(&self, t: &mut Turn, text: &str) {
        let path = self.file(FILE);
        if let Err(why) = store(&path, &format!("boot={}\n{text}", t.radio.boot())) {
            // an older one would say that it was longer ago; without one nobody knows
            let _ = fs::remove_file(&path);
            t.wishes.push(Wish::Warn(format!("the time of the last picture was not noted: {why}")));
        }
    }
}
