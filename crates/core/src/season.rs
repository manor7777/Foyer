//! Seasonal effects: which UK holiday it is today, and the clock drawn into the logo at New Year.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Season {
    Christmas,
    NewYear,
}

/// Every season, for the `FOYER_SEASON` preview override.
pub const SEASONS: [Season; 2] = [Season::Christmas, Season::NewYear];

impl Season {
    /// The number the interface knows it by (`Seasonal.event` in main.slint; 0 = none).
    pub fn id(self) -> i32 {
        match self {
            Season::Christmas => 1,
            Season::NewYear => 2,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Season::Christmas => "christmas",
            Season::NewYear => "newyear",
        }
    }

    pub fn from_name(name: &str) -> Option<Season> {
        SEASONS.into_iter().find(|s| s.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The season on a date (month and day from 1). Where two overlap, the shorter one wins.
    pub fn on(month: u32, day: u32) -> Option<Season> {
        match (month, day) {
            (12, 31) | (1, 1) => Some(Season::NewYear),
            // Advent to Twelfth Night
            (12, _) | (1, 2..=5) => Some(Season::Christmas),
            _ => None,
        }
    }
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

    #[test]
    fn christmas_runs_from_advent_to_twelfth_night_around_new_year() {
        assert_eq!(Season::on(11, 30), None);
        assert_eq!(Season::on(12, 1), Some(Season::Christmas));
        assert_eq!(Season::on(12, 30), Some(Season::Christmas));
        assert_eq!(Season::on(12, 31), Some(Season::NewYear));
        assert_eq!(Season::on(1, 1), Some(Season::NewYear));
        assert_eq!(Season::on(1, 2), Some(Season::Christmas));
        assert_eq!(Season::on(1, 5), Some(Season::Christmas));
        assert_eq!(Season::on(1, 6), None);
        assert_eq!(Season::on(7, 1), None);
    }

    #[test]
    fn every_season_has_its_own_id_and_name() {
        for (i, s) in SEASONS.into_iter().enumerate() {
            assert_eq!(s.id(), i as i32 + 1);
            assert_eq!(Season::from_name(&s.name().to_uppercase()), Some(s));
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
