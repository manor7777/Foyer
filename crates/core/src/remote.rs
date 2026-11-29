//! Game controllers and HDMI-CEC remotes, reduced to the handful of things Foyer can be told to do.
//! The platform layer reads the hardware; this decides what it meant. No OS calls.

/// One press, from whatever device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    PlayPause,
    Rewind,
    Forward,
    Subtitles,
    Audio,
}

/// XInput button bits.
pub mod xinput {
    pub const UP: u16 = 0x0001;
    pub const DOWN: u16 = 0x0002;
    pub const LEFT: u16 = 0x0004;
    pub const RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const VIEW: u16 = 0x0020;
    pub const LB: u16 = 0x0100;
    pub const RB: u16 = 0x0200;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

/// How far the left stick must lean before it counts as a direction.
const STICK: i32 = 16_000;
/// A held direction repeats after this long, then at this pace.
const REPEAT_AFTER_MS: u64 = 420;
const REPEAT_EVERY_MS: u64 = 130;

const DIRECTIONS: [(u16, Action); 4] = [(xinput::UP, Action::Up), (xinput::DOWN, Action::Down), (xinput::LEFT, Action::Left), (xinput::RIGHT, Action::Right)];
const BUTTONS: [(u16, Action); 8] = [
    (xinput::A, Action::Select),
    (xinput::B, Action::Back),
    (xinput::VIEW, Action::Back),
    (xinput::START, Action::PlayPause),
    (xinput::X, Action::Subtitles),
    (xinput::Y, Action::Audio),
    (xinput::LB, Action::Rewind),
    (xinput::RB, Action::Forward),
];

/// What a controller was doing at the last look.
#[derive(Default, Clone, Copy)]
pub struct PadState {
    held: u16,
    /// When the held direction next repeats.
    repeat_at: u64,
}

impl PadState {
    /// The presses since the last look. `stick` is the left stick (x right, y up).
    pub fn update(&mut self, buttons: u16, stick: (i16, i16), now_ms: u64) -> Vec<Action> {
        let (x, y) = (stick.0 as i32, stick.1 as i32);
        let mut now = buttons;
        // Only the stronger axis counts, so a diagonal lean doesn't move twice.
        if x.abs().max(y.abs()) > STICK {
            now |= match (x.abs() > y.abs(), x > 0, y > 0) {
                (true, true, _) => xinput::RIGHT,
                (true, false, _) => xinput::LEFT,
                (false, _, true) => xinput::UP,
                (false, _, false) => xinput::DOWN,
            };
        }
        let pressed = now & !self.held;
        let mut out: Vec<Action> = BUTTONS.iter().filter(|(bit, _)| pressed & bit != 0).map(|(_, a)| *a).collect();
        out.dedup();
        for (bit, action) in DIRECTIONS {
            if pressed & bit != 0 {
                out.push(action);
                self.repeat_at = now_ms + REPEAT_AFTER_MS;
            } else if now & bit != 0 && now_ms >= self.repeat_at {
                out.push(action);
                self.repeat_at = now_ms + REPEAT_EVERY_MS;
            }
        }
        self.held = now;
        out
    }
}

/// A line of `cec-client` traffic output. A remote button arrives as `>> 04:44:01`: from and to,
/// opcode 0x44 ("user control pressed"), then the button's code from the CEC specification.
pub fn cec_action(line: &str) -> Option<Action> {
    let frame = line.split_once(">> ")?.1.trim();
    let mut parts = frame.split(':');
    let (_addresses, opcode, key) = (parts.next()?, parts.next()?, parts.next()?);
    if opcode != "44" {
        return None;
    }
    Some(match u8::from_str_radix(key, 16).ok()? {
        0x00 | 0x2b => Action::Select,
        0x01 => Action::Up,
        0x02 => Action::Down,
        0x03 => Action::Left,
        0x04 => Action::Right,
        0x0d | 0x45 => Action::Back,
        0x44 | 0x46 | 0x60 | 0x61 => Action::PlayPause,
        0x48 | 0x4c => Action::Rewind,
        0x49 | 0x4b => Action::Forward,
        0x51 => Action::Subtitles,
        0x33 => Action::Audio,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_fires_once_and_a_held_direction_repeats() {
        let mut p = PadState::default();
        assert_eq!(p.update(xinput::A, (0, 0), 0), [Action::Select]);
        assert!(p.update(xinput::A, (0, 0), 5000).is_empty());
        assert!(p.update(0, (0, 0), 5010).is_empty());
        assert_eq!(p.update(xinput::DOWN, (0, 0), 6000), [Action::Down]);
        assert!(p.update(xinput::DOWN, (0, 0), 6300).is_empty());
        assert_eq!(p.update(xinput::DOWN, (0, 0), 6420), [Action::Down]);
        assert!(p.update(xinput::DOWN, (0, 0), 6500).is_empty());
        assert_eq!(p.update(xinput::DOWN, (0, 0), 6550), [Action::Down]);
    }

    #[test]
    fn the_stick_picks_one_direction_past_its_dead_zone() {
        let mut p = PadState::default();
        assert!(p.update(0, (9000, -9000), 0).is_empty());
        assert_eq!(p.update(0, (30000, 20000), 10), [Action::Right]);
        assert!(p.update(0, (0, 0), 20).is_empty());
        assert_eq!(p.update(0, (0, -30000), 30), [Action::Down]);
    }

    #[test]
    fn reads_remote_buttons_from_cec_traffic() {
        assert_eq!(cec_action("TRAFFIC: [   8123]\t>> 04:44:00"), Some(Action::Select));
        assert_eq!(cec_action(">> 04:44:0d"), Some(Action::Back));
        assert_eq!(cec_action(">> 04:44:49"), Some(Action::Forward));
        assert_eq!(cec_action("<< 40:44:00"), None); // sent by us
        assert_eq!(cec_action(">> 04:45"), None); // released
        assert_eq!(cec_action(">> 0f:82:10:00"), None);
        assert_eq!(cec_action("NOTICE: ready"), None);
    }
}
