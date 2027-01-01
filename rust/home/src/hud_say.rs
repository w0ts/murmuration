//! What the HUD in fpvOS's look is told (mods/home/hud/home_hud.c, which has the format): the figures that the strip shows too,
//! each in its place. What is not known, or switched off, is left out. The warnings are always said.
//!
//! ARENA's first line is its lowest one.

use home_ui::WIDTH;

use crate::goggles_osd::{time_left, Osd, LOW_BATTERY};
use crate::osd_set::{Choice, Hud, Style};
use crate::osd_signs::Space;
use crate::panel::clock;

/// How wide the black bar at each side of Analog's picture is, by its setting "Aspect ratio" (its PIC_..._W in view/picture.h)
pub fn bar(shape: Option<&str>) -> i32 {
    let picture = match shape {
        Some("16:9") => WIDTH,
        Some("Native 2x") => 1280,
        Some("Small") => 1024,
        _ => 1440,
    };
    (WIDTH - picture) / 2
}

/// Beside the strip's own
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct More {
    /// The goggles' processor, in degrees
    pub heat: Option<i32>,
    pub mhz: Option<i64>,
    /// The black bar at each side of the picture: Arena stays in it. 0: there is none
    pub bar: i32,
}

/// One message, `end` included. Shorter than what a pipe takes in one piece (4096)
pub fn say(o: &Osd, more: More, hud: Hud) -> String {
    let mut out = String::new();
    let mut line = |key: &str, parts: &[&str]| {
        if parts.iter().any(|p| !p.is_empty()) {
            let parts: Vec<String> = parts.iter().map(|p| p.chars().filter(|c| (' '..='~').contains(c)).take(47).collect()).collect();
            out.push_str(&format!("{key}={}\n", parts.join("\t")));
        }
    };
    let theme = (hud.theme as usize).to_string();
    line("style", &[hud.style.row().1]);
    line("theme", &[&theme]);
    for w in &o.warnings {
        line("w", &[if w.red { "red" } else { "amber" }, &w.text]);
    }

    let card = o.card.map_or_else(String::new, |space| match space {
        Space::Left(s) => format!("SD {}", time_left(s)),
        Space::Full => "SD full".into(),
        Space::Missing => "No SD".into(),
        Space::Away => "SD on PC".into(),
    });
    let heat = more.heat.map_or_else(String::new, |c| format!("{c}C"));
    let battery = o.battery.map(|(percent, charging)| {
        let warn = match percent {
            _ if charging => "0",
            ..=LOW_BATTERY => "2",
            _ => "0",
        };
        (percent.to_string(), warn)
    });
    // of a picture that does not come nothing measured is said
    let db = o.db.filter(|_| !o.lost).map_or_else(String::new, |db| db.to_string());
    let bars = o.antennas.and_then(|all| all.iter().filter(|a| a.used).filter_map(|a| a.bars).max()).or(o.link);
    let signal = bars.map(|n| if o.lost { 0 } else { n.clamp(0, 4) }).map(|n| ((n * 25).to_string(), if n <= 1 { "1" } else { "0" }));
    let used = o.antennas.filter(|_| !o.lost).map_or_else(String::new, |all| {
        let used: Vec<String> = (1..).zip(all).filter(|(_, a)| a.used).map(|(i, _): (i32, _)| i.to_string()).collect();
        if used.is_empty() {
            String::new()
        } else {
            format!("ANT {}", used.join(" "))
        }
    });
    let channel = o.channel.clone().unwrap_or_default();
    let mhz = more.mhz.filter(|_| o.channel.is_some()).map_or_else(String::new, |n| format!("{n} MHz"));
    let picture = o.picture.clone().filter(|_| !o.lost).unwrap_or_default();
    let on_air = joined(&[&mhz, &picture]);

    match hud.style {
        Style::Arena => {
            if more.bar > 0 {
                line("bar", &[&more.bar.to_string()]);
            }
            let recording = o.recording.map(clock).unwrap_or_default();
            line("a00", &[if recording.is_empty() { "" } else { "REC" }, &recording]);
            line("a01", &["", &joined(&[&card, o.clock.as_deref().unwrap_or_default()])]);
            let percent = battery.as_ref().map_or_else(String::new, |b| format!("GOGGLES {}%", b.0));
            line("a02", &["", &joined(&[&percent, &heat])]);
            if let Some((percent, warn)) = &battery {
                line("g0", &[percent, warn]);
            }
            let level = if db.is_empty() { String::new() } else { format!("{db} dB") };
            line("a10", &["", &joined(&[&channel, &level])]);
            line("a11", &["", &on_air]);
            line("a12", &["", &used]);
            if let Some((percent, warn)) = &signal {
                line("g1", &[percent, warn]);
            }
        }
        Style::Canopy => {
            line("rec", &[&o.recording.map_or_else(String::new, |s| s.to_string())]);
            if let Some((percent, warn)) = &battery {
                line("f00", &[percent, "% GOGGLES"]);
                line("b00", &["GOGGLES", percent, warn]);
            }
            line("r01", &[&joined(&[&heat, &card, o.clock.as_deref().unwrap_or_default()])]);
            if db.is_empty() {
                line("f10", &[&channel, ""]);
            } else {
                line("f10", &[&db, "dB"]);
                line("f11", &[&channel, ""]);
            }
            if let Some((percent, warn)) = &signal {
                line("b11", &["VIDEO", percent, warn]);
            }
            line("r10", &[&on_air]);
            line("r11", &[&used]);
        }
    }
    out.push_str("end\n");
    out
}

fn joined(parts: &[&str]) -> String {
    parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("  ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goggles_osd::{Antenna, Warning};
    use crate::osd_set::{Look, Theme};

    fn osd() -> Osd {
        let one = |used, bars| Antenna { used, bars: Some(bars) };
        Osd {
            channel: Some("R1".into()),
            antennas: Some([one(true, 3), one(false, 4), one(true, 1), one(false, 0)]),
            db: Some(-62),
            battery: Some((72, false)),
            recording: Some(140),
            clock: Some("14:32".into()),
            card: Some(Space::Left(4830)),
            ..Osd::default()
        }
    }
    const MORE: More = More { heat: Some(58), mhz: Some(5658), bar: 240 };
    const ALL: [Style; 2] = [Style::Arena, Style::Canopy];

    fn hud(style: Style) -> Hud {
        Hud { look: Look::Fpvos, style, theme: Theme::Kestrel }
    }

    #[test]
    fn arena() {
        let want = "style=arena\ntheme=0\nbar=240\na00=REC\t2:20\na01=\tSD 1h20m  14:32\na02=\tGOGGLES 72%  58C\ng0=72\t0\n\
                    a10=\tR1  -62 dB\na11=\t5658 MHz\na12=\tANT 1 3\ng1=75\t0\nend\n";
        assert_eq!(say(&osd(), MORE, hud(Style::Arena)).replace("02:20", "2:20"), want);
    }

    #[test]
    fn canopy() {
        let want = "style=canopy\ntheme=0\nrec=140\nf00=72\t% GOGGLES\nb00=GOGGLES\t72\t0\nr01=58C  SD 1h20m  14:32\n\
                    f10=-62\tdB\nf11=R1\t\nb11=VIDEO\t75\t0\nr10=5658 MHz\nr11=ANT 1 3\nend\n";
        assert_eq!(say(&osd(), MORE, hud(Style::Canopy)), want);
    }

    #[test]
    fn nothing_known_nothing_said() {
        assert_eq!(say(&Osd::default(), More::default(), hud(Style::Arena)), "style=arena\ntheme=0\nend\n");
        for style in ALL {
            let all = say(&osd(), MORE, hud(style));
            assert!(!all.to_uppercase().contains("ARMED") && !all.contains("--"), "{all}");
        }
    }

    #[test]
    fn every_warning_with_every_style() {
        let warnings = vec![Warning::red("Signal lost 12s"), Warning::red("Goggles battery 4%"), Warning::amber("SD card full")];
        for style in ALL {
            for before in [osd(), Osd::default()] {
                let all = say(&Osd { warnings: warnings.clone(), lost: true, ..before }, MORE, hud(style));
                assert!(all.contains("\nw=red\tSignal lost 12s\nw=red\tGoggles battery 4%\nw=amber\tSD card full\n"), "{all}");
                assert!(!all.contains("-62") && !all.contains("ANT ") && !all.contains("\t75\t"), "an old value: {all}");
            }
        }
    }

    #[test]
    fn the_bars_beside_analogs_picture() {
        let header = include_str!("../../../forks/analog/view/picture.h");
        let shapes = include_str!("../../../forks/analog/mod.json");
        for (shape, key) in [("4:3", "PIC_W"), ("16:9", "PIC_WIDE"), ("Native 2x", "PIC_2X_W"), ("Small", "PIC_SMALL_W")] {
            assert!(shapes.contains(&format!("\"{shape}\"")), "{shape}");
            let line = header.lines().find_map(|l| l.strip_prefix("#define ")?.strip_prefix(key)?.strip_prefix(' ')).unwrap();
            let wide: i32 = line.split_whitespace().next().unwrap().parse().unwrap();
            assert_eq!(bar(Some(shape)), (1920 - wide) / 2, "{shape}");
        }
        assert_eq!(bar(None), 240, "as delivered");
        assert!(!say(&osd(), More { bar: 0, ..MORE }, hud(Style::Arena)).contains("bar="));
    }

    #[test]
    fn it_stays_one_message() {
        let long = "x\n\tend\n".repeat(40);
        let mut o = osd();
        (o.channel, o.picture, o.clock) = (Some(long.clone()), Some(long.clone()), Some(long.clone()));
        o.warnings = vec![Warning::red(long); 3];
        for style in ALL {
            let all = say(&o, MORE, hud(style));
            assert!(all.len() < 4096 && all.lines().filter(|l| *l == "end").count() == 1 && all.ends_with("\nend\n"), "{all}");
        }
    }
}
