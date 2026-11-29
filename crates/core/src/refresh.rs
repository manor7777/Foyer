//! Which screen refresh rate suits a video, so frames are shown evenly.

/// Windows reports fractional rates as whole numbers (23.976 Hz as 23, 59.94 Hz as 59).
fn exact(hz: f64) -> f64 {
    match hz {
        h if [23.0, 29.0, 47.0, 59.0, 119.0, 143.0].contains(&h) => (h + 1.0) * 1000.0 / 1001.0,
        h => h,
    }
}

/// How unevenly `hz` shows video at `fps`: 0 when every frame lasts the same number of refreshes.
fn judder(hz: f64, fps: f64) -> f64 {
    let per_frame = exact(hz) / fps;
    (per_frame - per_frame.round().max(1.0)).abs()
}

/// 24 on a 23.976 video drops one frame in a thousand; anything worse is not worth switching to.
const GOOD: f64 = 0.0015;
const PERFECT: f64 = 0.0002;

/// The index in `rates` (Hz) to switch to for video at `fps`, or None to leave the screen alone:
/// it already shows the video evenly, or nothing on offer would.
pub fn best_refresh(fps: f64, current: f64, rates: &[f64]) -> Option<usize> {
    if !(10.0..=240.0).contains(&fps) || judder(current, fps) <= PERFECT {
        return None;
    }
    let score = |hz: f64| (judder(hz, fps) / PERFECT).floor();
    let best = rates
        .iter()
        .enumerate()
        .filter(|(_, hz)| judder(**hz, fps) <= GOOD)
        // most even first, then the highest rate (smoothest menus on top of the video)
        .min_by(|a, b| score(*a.1).total_cmp(&score(*b.1)).then(b.1.total_cmp(a.1)))?;
    (judder(*best.1, fps) < judder(current, fps)).then_some(best.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TV: [f64; 8] = [23.0, 24.0, 25.0, 30.0, 50.0, 59.0, 60.0, 120.0];

    fn pick(fps: f64, current: f64) -> Option<f64> {
        best_refresh(fps, current, &TV).map(|i| TV[i])
    }

    #[test]
    fn matches_film_and_broadcast_rates() {
        assert_eq!(pick(23.976, 60.0), Some(23.0));
        assert_eq!(pick(24.0, 60.0), Some(120.0));
        assert_eq!(pick(25.0, 60.0), Some(50.0));
        assert_eq!(pick(29.97, 60.0), Some(59.0));
        assert_eq!(pick(50.0, 60.0), Some(50.0));
    }

    #[test]
    fn leaves_a_screen_that_already_fits() {
        assert_eq!(pick(30.0, 60.0), None);
        assert_eq!(pick(60.0, 60.0), None);
        assert_eq!(pick(24.0, 120.0), None);
        assert_eq!(pick(23.976, 23.976), None);
    }

    #[test]
    fn does_nothing_when_nothing_fits_or_the_rate_is_unknown() {
        assert_eq!(best_refresh(25.0, 60.0, &[60.0, 75.0]).map(|_| ()), Some(()));
        assert_eq!(best_refresh(25.0, 60.0, &[60.0, 144.0]), None);
        assert_eq!(pick(0.0, 60.0), None);
        assert_eq!(pick(1000.0, 60.0), None);
    }
}
