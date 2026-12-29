use std::mem::MaybeUninit;

/// A moment on the clock of the time zone that is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
}

const FIRST_YEAR: i32 = 1900;

/// `seconds` since 1970. `None` for a moment the system has no date for.
pub fn local_time(seconds: i64) -> Option<LocalTime> {
    let seconds = libc::time_t::try_from(seconds).ok()?;
    let mut tm = MaybeUninit::<libc::tm>::uninit();
    // SAFETY: both pointers are to live variables of the right type; the function keeps neither
    let done = unsafe { libc::localtime_r(&seconds, tm.as_mut_ptr()) };
    if done.is_null() {
        return None;
    }
    // SAFETY: the function filled it in, as its answer says
    let tm = unsafe { tm.assume_init() };
    Some(LocalTime {
        year: tm.tm_year + FIRST_YEAR,
        month: tm.tm_mon + 1,
        day: tm.tm_mday,
        hour: tm.tm_hour,
        minute: tm.tm_min,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_has_a_date() {
        // the middle of a year: the same year and nearly the same day in every time zone
        let t = local_time(1_782_000_000).unwrap();
        assert_eq!((t.year, t.month), (2026, 6));
        assert!((20..=22).contains(&t.day));
    }

    #[test]
    fn a_moment_too_far_away_has_none() {
        assert_eq!(local_time(i64::MAX), None);
    }
}
