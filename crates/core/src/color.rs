//! Accent-colour maths.

pub fn rgb_to_hsv(rgb: u32) -> (f32, f32, f32) {
    let (r, g, b) = (((rgb >> 16) & 0xFF) as f32 / 255.0, ((rgb >> 8) & 0xFF) as f32 / 255.0, (rgb & 0xFF) as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

pub fn parse_hex(s: &str) -> Option<u32> {
    let t = s.trim().trim_start_matches('#');
    match t.len() {
        6 => u32::from_str_radix(t, 16).ok(),
        3 => {
            let v = u32::from_str_radix(t, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
            Some(((r * 17) << 16) | ((g * 17) << 8) | (b * 17))
        }
        _ => None,
    }
}

fn channels(rgb: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((rgb >> s) & 0xFF) as f32)
}

/// WCAG relative luminance.
fn luminance(rgb: u32) -> f32 {
    let [r, g, b] = channels(rgb).map(|c| {
        let c = c / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio, 1 to 21.
pub fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Black or white, whichever reads better on this colour (always at least 4.5:1).
pub fn ink_on(rgb: u32) -> u32 {
    if contrast(rgb, 0xFFFFFF) >= contrast(rgb, 0x000000) { 0xFFFFFF } else { 0x000000 }
}

/// The nearest shade of a colour that text can have on the theme's surfaces (4.5:1): lightened on the dark theme,
/// darkened on the light one. The colour itself when that is readable already.
pub fn readable(rgb: u32, dark: bool) -> u32 {
    // The least favourable surface of each theme (a control under the pointer).
    let (surface, toward) = if dark { (0x2B2B2B, 255.0) } else { (0xEBEBEB, 0.0) };
    (0..=50)
        .map(|i| channels(rgb).iter().fold(0, |v, c| (v << 8) | (c + (toward - c) * i as f32 / 50.0).round() as u32))
        .find(|c| contrast(*c, surface) >= 4.5)
        .unwrap_or(if dark { 0xFFFFFF } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn exact_accents_stay_readable() {
        assert!((contrast(0xFFFFFF, 0x000000) - 21.0).abs() < 0.01);
        for r in (0..=255).step_by(51) {
            for g in (0..=255).step_by(51) {
                for b in (0..=255).step_by(51) {
                    let c = (r << 16) | (g << 8) | b;
                    assert!(contrast(ink_on(c), c) >= 4.5, "{c:06X}");
                    assert!(contrast(readable(c, true), 0x2B2B2B) >= 4.5, "{c:06X} dark");
                    assert!(contrast(readable(c, false), 0xEBEBEB) >= 4.5, "{c:06X} light");
                }
            }
        }
        assert_eq!(ink_on(0x0800D4), 0xFFFFFF);
        assert_eq!(readable(0xC9A96A, true), 0xC9A96A, "already readable: left alone");
    }

    #[test]
    fn parses_hex() {
        assert_eq!(parse_hex("#60CDFF"), Some(0x60CDFF));
        assert_eq!(parse_hex("60cdff"), Some(0x60CDFF));
        assert_eq!(parse_hex("#fa0"), Some(0xFFAA00));
        assert_eq!(parse_hex("nope"), None);
        assert_eq!(parse_hex("#12345"), None);
    }

    #[test]
    fn rgb_hsv_roundtrip_matches_known_colours() {
        let (h, s, v) = rgb_to_hsv(0xFF0000);
        assert!((h - 0.0).abs() < 0.01 && (s - 1.0).abs() < 0.01 && (v - 1.0).abs() < 0.01);
        let (h, _, _) = rgb_to_hsv(0x00FF00);
        assert!((h - 120.0).abs() < 0.01);
        let (h, _, _) = rgb_to_hsv(0x0000FF);
        assert!((h - 240.0).abs() < 0.01);
        // the default accent
        let (h, s, v) = rgb_to_hsv(0x60CDFF);
        assert!((h - 199.0).abs() < 1.0 && (s - 0.62).abs() < 0.01 && (v - 1.0).abs() < 0.01);
        // grey has no saturation
        assert_eq!(rgb_to_hsv(0x808080).1, 0.0);
    }
}
