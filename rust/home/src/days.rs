//! Days as the gallery's headings say them.

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
/// 1 January 1970 was the fourth of them
const WEEK: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const EPOCH: i64 = 3;
/// 2024: before it the goggles' clock was not set
pub const CLOCK_IS_SET: i64 = 1_704_067_200;
/// Today and the days before it that stand for themselves in a month that has only begun
const RECENT: i64 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    pub year: i32,
    /// 1 to 12
    pub month: i32,
    pub day: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub day: Day,
    pub hour: i32,
    pub minute: i32,
}

/// In the goggles' time zone. `None`: the clock was not set
pub fn moment(seconds: i64) -> Option<Moment> {
    let t = Some(seconds).filter(|s| *s >= CLOCK_IS_SET).and_then(tg_sys::local_time)?;
    Some(Moment { day: Day { year: t.year, month: t.month, day: t.day }, hour: t.hour, minute: t.minute })
}

/// "2026-12-27", "13:43:25" UTC, as a log has them, in the goggles' time zone. Anything else stays as it is
pub fn here(day: &str, time: &str) -> [String; 2] {
    let mut numbers = day.split('-').chain(time.split(':')).map(|n| n.parse::<i32>().ok());
    let mut next = || numbers.next().flatten();
    let there = (|| {
        let day = Day { year: next()?, month: next()?, day: next()? };
        let (hour, minute, second) = (i64::from(next()?), i64::from(next()?), next()?);
        let t = tg_sys::local_time((day.number() * 24 + hour) * 3600 + minute * 60)?;
        Some([format!("{:04}-{:02}-{:02}", t.year, t.month, t.day), format!("{:02}:{:02}:{second:02}", t.hour, t.minute)])
    })();
    there.unwrap_or_else(|| [day.into(), time.into()])
}

impl Moment {
    /// "14:32"
    pub fn time(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
}

impl Day {
    /// Days since 1970 (Howard Hinnant, days_from_civil)
    fn number(self) -> i64 {
        let (month, day) = (i64::from(self.month), i64::from(self.day));
        let year = i64::from(self.year) - i64::from(month <= 2);
        let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
    }

    fn weekday(self) -> &'static str {
        WEEK[(self.number() + EPOCH).rem_euclid(7) as usize]
    }

    fn month_name(self) -> &'static str {
        usize::try_from(self.month - 1).ok().and_then(|m| MONTHS.get(m)).unwrap_or(&"")
    }

    pub fn is_month_of(self, other: Day) -> bool {
        (self.year, self.month) == (other.year, other.month)
    }

    /// It has a heading of its own; older ones are under their month
    pub fn is_recent(self, today: Day) -> bool {
        self.is_month_of(today) || self.number() > today.number() - RECENT
    }

    /// "November", "November 2025"
    pub fn month(self, today: Day) -> String {
        if self.year == today.year {
            self.month_name().into()
        } else {
            format!("{} {}", self.month_name(), self.year)
        }
    }

    /// "13 Dec", also of today
    pub fn short(self) -> String {
        format!("{} {}", self.day, self.month_name().get(..3).unwrap_or(""))
    }

    /// "13 Dec"; nothing for today
    pub fn brief(self, today: Day) -> String {
        if self == today {
            String::new()
        } else {
            self.short()
        }
    }

    /// "Today", "Sunday 13 December"; under its month "Sunday 13"
    pub fn said(self, today: Day, short: bool) -> String {
        let end = if short { 3 } else { usize::MAX };
        let cut = |name: &'static str| name.get(..end).unwrap_or(name);
        match today.number() - self.number() {
            0 => "Today".into(),
            1 if self.is_recent(today) => "Yesterday".into(),
            _ if !self.is_recent(today) => format!("{} {}", cut(self.weekday()), self.day),
            _ if self.year == today.year => format!("{} {} {}", cut(self.weekday()), self.day, cut(self.month_name())),
            _ => format!("{} {} {}", self.day, cut(self.month_name()), self.year),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: i32, day: i32) -> Day {
        Day { year, month, day }
    }

    #[test]
    fn what_they_are_called() {
        let today = day(2026, 12, 28);
        for (d, long, short) in [
            (today, "Today", "Today"),
            (day(2026, 12, 27), "Yesterday", "Yesterday"),
            (day(2026, 12, 1), "Tuesday 1 December", "Tue 1 Dec"),
            (day(2026, 11, 29), "Sunday 29", "Sun 29"),
            (day(2024, 2, 29), "Thursday 29", "Thu 29"),
            (day(2027, 1, 2), "2 January 2027", "2 Jan 2027"), // the clock went back
        ] {
            assert_eq!((&*d.said(today, false), &*d.said(today, true)), (long, short));
        }
        assert_eq!((today.brief(today), day(2025, 5, 3).brief(today)), ("".into(), "3 May".into()));
        assert_eq!((today.month(today), day(2025, 12, 1).month(today)), ("December".into(), "December 2025".into()));
    }

    #[test]
    fn a_log_s_time() {
        // 27 December 2026, 23:43:25 UTC
        let m = moment(1_798_415_005).unwrap();
        let expected = [format!("{}-{:02}-{:02}", m.day.year, m.day.month, m.day.day), format!("{}:25", m.time())];
        assert_eq!(here("2026-12-27", "23:43:25"), expected);
        for (day, time) in [("", ""), ("2026-12-27", ""), ("2026-12", "23:43:25"), ("99999999999-1-1", "23:43:25")] {
            assert_eq!(here(day, time), [day, time]);
        }
    }

    #[test]
    fn a_month_that_has_only_begun() {
        let today = day(2027, 1, 3);
        assert_eq!(day(2026, 12, 28).said(today, false), "28 December 2026");
        assert!(day(2026, 12, 28).is_recent(today) && !day(2026, 12, 27).is_recent(today));
        assert_eq!(day(2027, 1, 2).said(today, false), "Yesterday");
    }

    #[test]
    fn numbers() {
        assert_eq!((day(1970, 1, 1).number(), day(2000, 3, 1).number(), day(2026, 12, 28).number()), (0, 11_017, 20_815));
        assert_eq!(day(2026, 12, 28).weekday(), "Monday");
        assert_eq!(moment(CLOCK_IS_SET - 1), None);
        assert_eq!(moment(1_782_000_000).map(|m| (m.day.year, m.day.month)), Some((2026, 6)));
    }
}
