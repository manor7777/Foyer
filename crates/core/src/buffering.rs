//! Noticing that a video keeps stopping to load, so Foyer can offer a lower quality.

use std::collections::VecDeque;

/// Shorter stops are hardly seen.
const SHORT: f64 = 0.7;
/// Loading is normal for this long after starting or jumping.
const SETTLE: f64 = 10.0;
/// Only what happened this recently counts.
const WINDOW: f64 = 300.0;
/// This many stops, or this long stopped in all, is too much. (One stop is rarely under ten seconds on a slow connection:
/// the player waits for ten seconds of video before it goes on.)
const STOPS: usize = 3;
const STOPPED: f64 = 20.0;

/// Watches one title. Times are seconds on any steady clock.
#[derive(Default)]
pub struct Watch {
    /// When each stop began, and how long it lasted.
    stops: VecDeque<(f64, f64)>,
    since: Option<f64>,
    settled_at: Option<f64>,
}

impl Watch {
    /// Call a few times a second. `loading`: stopped to load more, and not because someone paused it. `jumped`: playing on
    /// from another place. True while it stops too much.
    pub fn look(&mut self, now: f64, loading: bool, jumped: bool) -> bool {
        if jumped || self.settled_at.is_none() {
            self.settled_at = Some(now + SETTLE);
            self.since = None;
        }
        if self.settled_at.is_some_and(|t| now < t) {
            return false;
        }
        if loading {
            self.since.get_or_insert(now);
        } else if let Some(from) = self.since.take() {
            if now - from >= SHORT {
                self.stops.push_back((from, now - from));
            }
        }
        while self.stops.front().is_some_and(|(at, _)| now - at > WINDOW) {
            self.stops.pop_front();
        }
        let current = self.since.map_or(0.0, |from| now - from);
        let count = self.stops.len() + (current >= SHORT) as usize;
        count >= STOPS || self.stops.iter().map(|s| s.1).sum::<f64>() + current >= STOPPED
    }
}

/// What the connection can be trusted with after a video of this bitrate kept stopping, whatever a speed test says.
/// `Quality::Auto` then picks a lower quality for it. An unknown bitrate counts as a large file.
pub fn limit_after(src_bps: Option<i64>) -> f64 {
    src_bps.filter(|b| *b > 0).unwrap_or(UNKNOWN_BPS) as f64 * 0.9
}

/// Whether Auto has something lighter than this video once it keeps stopping. Without that there is nothing to offer.
pub fn can_go_lower(src_bps: Option<i64>) -> bool {
    let src = src_bps.filter(|b| *b > 0).unwrap_or(UNKNOWN_BPS);
    crate::decide(crate::Quality::Auto, Some(src), Some(limit_after(Some(src)))).0.is_some()
}

/// Stands in for a file whose bitrate the server does not know.
pub const UNKNOWN_BPS: i64 = 20_000_000;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{decide, Quality, PRESETS};

    /// Plays the stops (start, length) for `until` seconds, four looks a second; when it was first too much.
    fn run(stops: &[(f64, f64)], jumps: &[f64], until: f64) -> Option<f64> {
        let mut w = Watch::default();
        (0..(until * 4.0) as i32).map(|i| i as f64 / 4.0).find(|t| w.look(*t, stops.iter().any(|(a, l)| t >= a && *t < a + l), jumps.contains(t)))
    }

    #[test]
    fn nothing_is_offered_below_the_lowest_quality() {
        let lowest = PRESETS[PRESETS.len() - 1].bps as i64;
        assert!(can_go_lower(Some(15_000_000)) && can_go_lower(None) && can_go_lower(Some(0)) && can_go_lower(Some(lowest * 2)));
        assert!(!can_go_lower(Some(lowest)) && !can_go_lower(Some(lowest / 2)));
    }

    #[test]
    fn a_video_that_keeps_stopping_is_noticed() {
        assert_eq!(run(&[(20.0, 2.0), (60.0, 2.0), (100.0, 2.0)], &[], 200.0), Some(100.75), "while it is stopped for the third time");
        assert_eq!(run(&[(30.0, 60.0)], &[], 200.0), Some(50.0), "one very long stop");
        assert_eq!(run(&[(20.0, 8.0), (40.0, 20.0)], &[], 200.0), Some(52.0), "two long ones");
    }

    #[test]
    fn ordinary_loading_is_not() {
        assert_eq!(run(&[(0.0, 9.0)], &[], 100.0), None, "starting");
        assert_eq!(run(&[(20.0, 2.0), (60.0, 2.0)], &[], 600.0), None, "twice");
        assert_eq!(run(&[(20.0, 0.5), (30.0, 0.5), (40.0, 0.5), (50.0, 0.5)], &[], 100.0), None, "hardly seen");
        assert_eq!(run(&[(20.0, 2.0), (200.0, 2.0), (400.0, 2.0), (600.0, 2.0)], &[], 900.0), None, "now and then in a long film");
        let jumps = [20.0, 40.0, 60.0, 80.0];
        assert_eq!(run(&jumps.map(|j| (j, 5.0)), &jumps, 200.0), None, "jumping about");
    }

    #[test]
    fn auto_then_goes_lower_whatever_the_speed_test_said() {
        for src in [60_000_000, 25_000_000, 9_000_000, 3_500_000, 1_600_000] {
            let fast = 500e6f64;
            assert_eq!(decide(Quality::Auto, Some(src), Some(fast)).0, None);
            let (p, _) = decide(Quality::Auto, Some(src), Some(fast.min(limit_after(Some(src)))));
            assert!((PRESETS[p.expect("a lower quality")].bps as i64) < src, "{src}");
        }
        assert!(decide(Quality::Auto, Some(UNKNOWN_BPS), Some(limit_after(None))).0.is_some());
    }
}
