use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmoteMetadata {
    pub id: &'static str,
    pub name: &'static str,
    pub hotkey: &'static str,
    pub duration_s: f32,
    pub item: Option<&'static str>,
    pub expr: Option<&'static str>,
}

pub const BUILTIN_EMOTES: &[EmoteMetadata] = &[EmoteMetadata {
    id: "coffee_sip",
    name: "Sip Coffee",
    hotkey: "8",
    duration_s: 2.8,
    item: Some("coffee"),
    expr: Some("happy"),
}];

#[derive(Debug, Clone, Copy, Default)]
pub struct EmoteHeadSample {
    pub head_yaw: f32,
    pub head_pitch: f32,
    pub head_roll: f32,
    pub lean: f32,
    pub blink: bool,
}

/// Samples the `coffee_sip` procedural emote at time `t` seconds.
pub fn sample_coffee_sip(t: f32) -> EmoteHeadSample {
    let t = t.clamp(0.0, 2.8);
    let lift = if t < 0.7 {
        t / 0.7
    } else if t > 2.1 {
        (2.8 - t) / 0.7
    } else {
        1.0
    };
    let s = lift * lift * (3.0 - 2.0 * lift);
    let sip = if t > 0.8 && t < 2.0 {
        ((t - 0.8) / 1.2 * std::f32::consts::PI).sin()
    } else {
        0.0
    };
    EmoteHeadSample {
        head_yaw: -0.08 * s,
        head_pitch: -0.18 * sip + 0.05 * s,
        head_roll: 0.06 * s,
        lean: 0.03 * s,
        blink: sip > 0.35,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coffee_sip_samples_smooth_arc() {
        let start = sample_coffee_sip(0.0);
        let mid = sample_coffee_sip(1.4);
        let end = sample_coffee_sip(2.8);
        assert_eq!(start.head_yaw, 0.0);
        assert!(mid.blink);
        assert!(mid.head_pitch < 0.0);
        assert!(end.head_yaw.abs() < 1e-4);
    }
}
