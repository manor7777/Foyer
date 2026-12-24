//! Seasonal effects: which UK holiday it is, and the clock drawn into the logo at New Year.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Season {
    Christmas,
    NewYear,
    BurnsNight,
    Valentines,
    PancakeDay,
    StDavid,
    MothersDay,
    StPatrick,
    AprilFools,
    Easter,
    StGeorge,
    MayDay,
    FathersDay,
    SummerBankHoliday,
    Halloween,
    BonfireNight,
    Movember,
    Remembrance,
    StAndrew,
}

/// Every season with its name, for the `FOYER_SEASON` preview override.
pub const SEASONS: [(Season, &str); 19] = [
    (Season::Christmas, "christmas"),
    (Season::NewYear, "newyear"),
    (Season::BurnsNight, "burns"),
    (Season::Valentines, "valentines"),
    (Season::PancakeDay, "pancake"),
    (Season::StDavid, "stdavid"),
    (Season::MothersDay, "mothers"),
    (Season::StPatrick, "stpatrick"),
    (Season::AprilFools, "aprilfools"),
    (Season::Easter, "easter"),
    (Season::StGeorge, "stgeorge"),
    (Season::MayDay, "mayday"),
    (Season::FathersDay, "fathers"),
    (Season::SummerBankHoliday, "summer"),
    (Season::Halloween, "halloween"),
    (Season::BonfireNight, "bonfire"),
    (Season::Movember, "movember"),
    (Season::Remembrance, "remembrance"),
    (Season::StAndrew, "standrew"),
];

/// Days since 1 January 1970 (Gregorian).
fn day_number(year: i32, month: u32, day: u32) -> i32 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((month as i32 + 9) % 12) + 2) / 5 + day as i32 - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// 0 = Sunday.
fn weekday(day_number: i32) -> i32 {
    (day_number + 4).rem_euclid(7)
}

/// Easter Sunday (Western), as a day number.
fn easter(year: i32) -> i32 {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let g = (8 * b + 13) / 25;
    let h = (19 * a + b - b / 4 - g + 15) % 30;
    let m = (a + 11 * h) / 319;
    let r = (2 * (b % 4) + 2 * (c / 4) - c % 4 - h + m + 32) % 7;
    let month = (h - m + r + 90) / 25;
    let day = (h - m + r + month + 19) % 32;
    day_number(year, month as u32, day as u32)
}

impl Season {
    /// The number the interface knows it by (`Seasonal.event` in main.slint; 0 = none).
    pub fn id(self) -> i32 {
        self as i32 + 1
    }

    pub fn from_name(name: &str) -> Option<Season> {
        SEASONS.into_iter().find(|(_, n)| n.eq_ignore_ascii_case(name.trim())).map(|(s, _)| s)
    }

    /// The season at a local date (month and day from 1) and hour. Where two overlap, Remembrance comes first, then
    /// the shorter one.
    pub fn on(year: i32, month: u32, day: u32, hour: u32) -> Option<Season> {
        let today = day_number(year, month, day);
        let week = weekday(today);
        let after_easter = today - easter(year);
        // which one of its weekday in the month this is (1 = the first)
        let nth = (day - 1) / 7 + 1;
        let one_day = match (month, day) {
            (11, 11) => Some(Season::Remembrance),
            (11, _) if week == 0 && nth == 2 => Some(Season::Remembrance),
            (12, 31) | (1, 1) => Some(Season::NewYear),
            (1, 25) => Some(Season::BurnsNight),
            (2, 14) => Some(Season::Valentines),
            _ if after_easter == -47 => Some(Season::PancakeDay),
            _ if after_easter == -21 => Some(Season::MothersDay),
            (3, 1) => Some(Season::StDavid),
            (3, 17) => Some(Season::StPatrick),
            // the joke ends at noon
            (4, 1) if hour < 12 => Some(Season::AprilFools),
            (4, 23) => Some(Season::StGeorge),
            (5, _) if week == 1 && nth == 1 => Some(Season::MayDay),
            (6, _) if week == 0 && nth == 3 => Some(Season::FathersDay),
            (11, 30) => Some(Season::StAndrew),
            _ => None,
        };
        // Saturday to Monday of the last Monday in August
        let monday = day_number(year, 8, 31) - (weekday(day_number(year, 8, 31)) - 1).rem_euclid(7);
        one_day.or(match (month, day) {
            _ if (-2..=1).contains(&after_easter) => Some(Season::Easter),
            _ if (monday - 2..=monday).contains(&today) => Some(Season::SummerBankHoliday),
            (10, 24..=31) => Some(Season::Halloween),
            (11, 4..=6) => Some(Season::BonfireNight),
            (11, _) => Some(Season::Movember),
            // Advent to Twelfth Night
            (12, _) | (1, 2..=5) => Some(Season::Christmas),
            _ => None,
        })
    }
}

/// August bank holiday weather: mostly sun, with an hour of drizzle now and then.
pub fn drizzle(day: u32, hour: u32) -> bool {
    (day * 7 + hour * 5) % 3 == 0
}

/// A clock face showing the time, as an SVG: it stands in for the O of the logo at New Year.
pub fn clock_svg(hour: u32, minute: u32) -> String {
    let hand = |turn: f64, length: f64, width: f64| {
        let a = turn * std::f64::consts::TAU;
        format!(r##"<path d="M32 32L{:.2} {:.2}" stroke="#1b1a17" stroke-width="{width}" stroke-linecap="round"/>"##, 32.0 + a.sin() * length, 32.0 - a.cos() * length)
    };
    let minutes = f64::from(minute % 60) / 60.0;
    let hours = (f64::from(hour % 12) + minutes) / 12.0;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 64 64"><circle cx="32" cy="32" r="28.5" fill="#fffaf0" stroke="#b8892f" stroke-width="6"/><path d="M32 8V12M32 52V56M8 32H12M52 32H56" stroke="#1b1a17" stroke-width="3"/>{}{}<circle cx="32" cy="32" r="3.5" fill="#1b1a17"/></svg>"##,
        hand(hours, 12.0, 5.5),
        hand(minutes, 19.0, 4.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use Season::*;

    fn at(year: i32, month: u32, day: u32) -> Option<Season> {
        Season::on(year, month, day, 9)
    }

    #[test]
    fn christmas_runs_from_advent_to_twelfth_night_around_new_year() {
        for (m, d, want) in [(12, 1, Some(Christmas)), (12, 30, Some(Christmas)), (12, 31, Some(NewYear)), (1, 1, Some(NewYear)), (1, 2, Some(Christmas)), (1, 5, Some(Christmas)), (1, 6, None), (7, 1, None)] {
            assert_eq!(at(2027, m, d), want, "{d}/{m}");
        }
    }

    #[test]
    fn easter_moves_with_the_moon() {
        for (y, m, d) in [(2024, 3, 31), (2025, 4, 20), (2026, 4, 5), (2027, 3, 28), (2028, 4, 16), (2038, 4, 25), (2285, 3, 22)] {
            assert_eq!(easter(y), day_number(y, m, d), "{y}");
            assert_eq!(weekday(easter(y)), 0);
        }
        assert_eq!(at(2027, 3, 25), None);
        assert_eq!(at(2027, 3, 26), Some(Easter));
        assert_eq!(at(2027, 3, 29), Some(Easter));
        assert_eq!(at(2027, 3, 30), None);
        assert_eq!(at(2027, 2, 9), Some(PancakeDay));
        assert_eq!(at(2027, 3, 7), Some(MothersDay));
    }

    #[test]
    fn fixed_and_nth_weekday_days_in_2027() {
        for (m, d, want) in [
            (1, 25, BurnsNight), (2, 14, Valentines), (3, 1, StDavid), (3, 17, StPatrick), (4, 23, StGeorge), (5, 3, MayDay), (6, 20, FathersDay),
            (8, 28, SummerBankHoliday), (8, 30, SummerBankHoliday), (10, 24, Halloween), (10, 31, Halloween), (11, 30, StAndrew),
        ] {
            assert_eq!(at(2027, m, d), Some(want), "{d}/{m}");
        }
        for (m, d) in [(5, 10), (6, 13), (6, 27), (8, 27), (8, 31), (10, 23)] {
            assert_eq!(at(2027, m, d), None, "{d}/{m}");
        }
        // 31 August is itself the Monday
        assert_eq!(at(2026, 8, 31), Some(SummerBankHoliday));
    }

    #[test]
    fn november_gives_way_to_its_shorter_days() {
        for (d, want) in [(1, Movember), (4, BonfireNight), (6, BonfireNight), (7, Movember), (11, Remembrance), (12, Movember), (14, Remembrance), (21, Movember), (29, Movember), (30, StAndrew)] {
            assert_eq!(at(2027, 11, d), Some(want), "{d}");
        }
    }

    #[test]
    fn april_fools_ends_at_noon() {
        assert_eq!(Season::on(2027, 4, 1, 11), Some(AprilFools));
        assert_eq!(Season::on(2027, 4, 1, 12), None);
        // Good Friday 1956 to Easter Monday 2 April: back to Easter after the joke
        assert_eq!(Season::on(1956, 4, 1, 12), Some(Easter));
    }

    #[test]
    fn every_season_has_its_own_id_and_name() {
        for (i, (s, name)) in SEASONS.into_iter().enumerate() {
            assert_eq!(s.id(), i as i32 + 1);
            assert_eq!(Season::from_name(&name.to_uppercase()), Some(s));
        }
        assert_eq!(Season::from_name("tuesday"), None);
    }

    #[test]
    fn the_clock_points_the_right_way() {
        // 3 o'clock: the hour hand points right, the minute hand up.
        let svg = clock_svg(15, 0);
        assert!(svg.contains("M32 32L44.00 32.00") && svg.contains("M32 32L32.00 13.00"), "{svg}");
    }
}
