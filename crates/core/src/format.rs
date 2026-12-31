//! Human-readable durations, sizes and bitrates.

use emby_api::TICKS_PER_SEC;

pub fn duration_label(ticks: i64) -> String {
    let mins = ticks / TICKS_PER_SEC / 60;
    if mins >= 60 {
        format!("{}h {}m", mins / 60, mins % 60)
    } else {
        format!("{mins}m")
    }
}

pub fn clock(secs: i64) -> String {
    format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
}

/// When a video ends (seconds since 1970) if it plays on from `pos` of `dur` seconds without a stop. None when it has no
/// length. `shown` is what is on screen: it stays unless the time has really moved (a pause, a jump, another speed), as
/// each report is a little off and the text would flicker between two minutes.
pub fn ends_at(now: f64, pos: f64, dur: f64, speed: f64, shown: Option<f64>) -> Option<f64> {
    if dur <= 0.0 || speed <= 0.0 {
        return None;
    }
    let end = now + (dur - pos).max(0.0) / speed;
    Some(shown.filter(|s| (s - end).abs() < 3.0).unwrap_or(end))
}

pub fn fmt_size(bytes: i64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else {
        format!("{:.0} MB", b / 1e6)
    }
}

pub fn fmt_bps(bps: i64) -> String {
    if bps >= 1_000_000 {
        format!("{:.1} Mbps", bps as f64 / 1e6)
    } else {
        format!("{} kbps", bps / 1000)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_moves_with_pauses_jumps_and_speed_but_does_not_flicker() {
        assert_eq!(ends_at(1000.0, 60.0, 660.0, 1.0, None), Some(1600.0));
        // Playing on, reported a little early or late.
        assert_eq!(ends_at(1010.0, 71.5, 660.0, 1.0, Some(1600.0)), Some(1600.0));
        // Paused for a minute, then jumped ahead, then faster.
        assert_eq!(ends_at(1070.0, 70.0, 660.0, 1.0, Some(1600.0)), Some(1660.0));
        assert_eq!(ends_at(1070.0, 360.0, 660.0, 1.0, Some(1660.0)), Some(1370.0));
        assert_eq!(ends_at(1070.0, 360.0, 660.0, 1.5, Some(1370.0)), Some(1270.0));
        // A slow drift is caught up with, not lost.
        assert_eq!(ends_at(1004.0, 60.0, 660.0, 1.0, Some(1600.0)), Some(1604.0));
        assert_eq!(ends_at(1000.0, 700.0, 660.0, 1.0, None), Some(1000.0));
        assert_eq!(ends_at(1000.0, 0.0, 0.0, 1.0, Some(1600.0)), None, "live, or not known yet");
    }
}
