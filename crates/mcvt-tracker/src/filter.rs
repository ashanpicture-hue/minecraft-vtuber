use crate::arms::ArmsOutput;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Adaptive One-Euro Filter: removes micro-jitter when still while staying
/// responsive during fast head turns.
#[derive(Debug, Clone)]
pub struct OneEuroFilter {
    min_cutoff: f64,
    beta: f64,
    d_cutoff: f64,
    x_prev: Option<f64>,
    dx_prev: f64,
}

impl OneEuroFilter {
    pub fn new(min_cutoff: f64, beta: f64, d_cutoff: f64) -> Self {
        Self {
            min_cutoff,
            beta,
            d_cutoff,
            x_prev: None,
            dx_prev: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.x_prev = None;
        self.dx_prev = 0.0;
    }

    fn alpha(cutoff: f64, dt: f64) -> f64 {
        let tau = 1.0 / (2.0 * PI * cutoff.max(1e-4));
        1.0 / (1.0 + tau / dt.max(1e-4))
    }

    pub fn filter(&mut self, x: f64, dt: f64) -> f64 {
        let Some(prev) = self.x_prev else {
            self.x_prev = Some(x);
            self.dx_prev = 0.0;
            return x;
        };
        let dt = dt.max(1e-4);
        let dx = (x - prev) / dt;
        let a_d = Self::alpha(self.d_cutoff, dt);
        let dx_hat = a_d * dx + (1.0 - a_d) * self.dx_prev;
        let cutoff = self.min_cutoff + self.beta * dx_hat.abs();
        let a = Self::alpha(cutoff, dt);
        let x_hat = a * x + (1.0 - a) * prev;
        self.x_prev = Some(x_hat);
        self.dx_prev = dx_hat;
        x_hat
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct RawTracking {
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub blink_l: f64,
    pub blink_r: f64,
    pub jaw: f64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct NeutralPose {
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub x: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackingSettings {
    pub head_sensitivity: f64,
    pub mirror: bool,
    pub pitch_invert: bool,
    pub lean: f64,
    pub blink_threshold: f64,
    pub winks: bool,
    pub return_after: f64,
    pub neutral: NeutralPose,
}

impl Default for TrackingSettings {
    fn default() -> Self {
        Self {
            head_sensitivity: 1.0,
            mirror: true,
            pitch_invert: false,
            lean: 1.0,
            blink_threshold: 0.45,
            winks: true,
            return_after: 1.5,
            neutral: NeutralPose::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarPose {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub head_yaw: f64,
    pub head_pitch: f64,
    pub head_roll: f64,
    pub lean: f64,
    pub blink_l: bool,
    pub blink_r: bool,
    pub mouth_level: f64,
    pub talk: f64,
    pub t: f64,
    pub lost: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arms: Option<ArmsOutput>,
}

impl Default for AvatarPose {
    fn default() -> Self {
        Self {
            kind: "pose",
            head_yaw: 0.0,
            head_pitch: 0.0,
            head_roll: 0.0,
            lean: 0.0,
            blink_l: false,
            blink_r: false,
            mouth_level: 0.0,
            talk: 0.0,
            t: 0.0,
            lost: false,
            arms: None,
        }
    }
}

/// Smooths raw tracking measurements into an `AvatarPose`, preserving
/// `src/tracking.js` jump rejection while upgrading smoothing to One-Euro.
pub struct PoseFilter {
    pub pose: AvatarPose,
    held: Option<[f64; 4]>,
    lost_since: Option<f64>,
    last_raw: Option<RawTracking>,
    last_raw_t: f64,
    suspect: u8,
    rejected: bool,
    last_seq: i64,
    f_yaw: OneEuroFilter,
    f_pitch: OneEuroFilter,
    f_roll: OneEuroFilter,
    f_lean: OneEuroFilter,
}

impl Default for PoseFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl PoseFilter {
    pub fn new() -> Self {
        Self {
            pose: AvatarPose::default(),
            held: None,
            lost_since: None,
            last_raw: None,
            last_raw_t: 0.0,
            suspect: 0,
            rejected: false,
            last_seq: -1,
            f_yaw: OneEuroFilter::new(0.85, 0.035, 1.0),
            f_pitch: OneEuroFilter::new(0.85, 0.035, 1.0),
            f_roll: OneEuroFilter::new(0.85, 0.025, 1.0),
            f_lean: OneEuroFilter::new(0.75, 0.02, 1.0),
        }
    }

    pub fn reset(&mut self) {
        self.held = None;
        self.lost_since = None;
        self.last_raw = None;
        self.last_raw_t = 0.0;
        self.suspect = 0;
        self.rejected = false;
        self.last_seq = -1;
        self.f_yaw.reset();
        self.f_pitch.reset();
        self.f_roll.reset();
        self.f_lean.reset();
    }

    pub fn update(
        &mut self,
        raw: Option<RawTracking>,
        settings: &TrackingSettings,
        dt: f64,
        now_ms: f64,
        seq: i64,
    ) -> &AvatarPose {
        self.pose.t += dt;

        if let Some(r) = raw {
            if seq != self.last_seq {
                self.last_seq = seq;
                let jump = self.last_raw.is_some_and(|prev| {
                    now_ms - self.last_raw_t < 400.0
                        && (r.yaw - prev.yaw)
                            .abs()
                            .max((r.pitch - prev.pitch).abs())
                            .max((r.roll - prev.roll).abs())
                            > 0.6
                });
                if jump && self.suspect < 3 {
                    self.suspect += 1;
                    self.rejected = true;
                } else {
                    self.suspect = 0;
                    self.rejected = false;
                    self.last_raw = Some(r);
                    self.last_raw_t = now_ms;
                }
            }
        }

        let good = raw.filter(|_| !self.rejected);
        let mut target = [0.0; 4];

        if let Some(g) = good {
            let n = settings.neutral;
            let k = settings.head_sensitivity;
            let m = if settings.mirror { -1.0 } else { 1.0 };
            let pitch_sign = if settings.pitch_invert { -1.0 } else { 1.0 };

            target = [
                ((g.yaw - n.yaw) * k * m).clamp(-1.3, 1.3),
                ((g.pitch - n.pitch) * k * pitch_sign).clamp(-0.9, 0.9),
                ((g.roll - n.roll) * k * m).clamp(-0.8, 0.8),
                (-(g.x - n.x) * 0.012 * settings.lean * m).clamp(-0.35, 0.35),
            ];
            self.held = Some(target);
            self.lost_since = None;
            self.pose.lost = false;

            let th = settings.blink_threshold;
            let (mut l, mut r) = if settings.winks {
                (g.blink_l > th, g.blink_r > th)
            } else {
                let both = (g.blink_l + g.blink_r) * 0.5 > th;
                (both, both)
            };
            if settings.mirror {
                std::mem::swap(&mut l, &mut r);
            }
            self.pose.blink_l = l;
            self.pose.blink_r = r;
            self.pose.mouth_level = g.jaw.clamp(0.0, 1.0);
        } else {
            let lost_start = *self.lost_since.get_or_insert(now_ms);
            self.pose.lost = self.held.is_some();
            self.pose.blink_l = false;
            self.pose.blink_r = false;
            if let Some(held) = self.held {
                if settings.return_after <= 0.0
                    || (now_ms - lost_start) < settings.return_after * 1000.0
                {
                    target = held;
                }
            }
        }

        self.pose.head_yaw = self.f_yaw.filter(target[0], dt);
        self.pose.head_pitch = self.f_pitch.filter(target[1], dt);
        self.pose.head_roll = self.f_roll.filter(target[2], dt);
        self.pose.lean = self.f_lean.filter(target[3], dt);
        &self.pose
    }

    pub fn last_good_raw(&self) -> Option<RawTracking> {
        self.last_raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_single_frame_outlier_jump() {
        let mut filter = PoseFilter::new();
        let settings = TrackingSettings::default();

        let base = RawTracking {
            yaw: 0.1,
            pitch: 0.05,
            roll: 0.0,
            ..Default::default()
        };
        filter.update(Some(base), &settings, 1.0 / 60.0, 100.0, 1);
        let stable_yaw = filter.pose.head_yaw;

        // Sudden 1.0 rad spike should be rejected for up to 3 frames
        let spike = RawTracking {
            yaw: 1.1,
            pitch: 0.05,
            roll: 0.0,
            ..Default::default()
        };
        filter.update(Some(spike), &settings, 1.0 / 60.0, 116.0, 2);
        assert!(filter.pose.lost || (filter.pose.head_yaw - stable_yaw).abs() < 0.2);
    }

    #[test]
    fn mirror_swaps_blinks() {
        let mut filter = PoseFilter::new();
        let settings = TrackingSettings {
            mirror: true,
            winks: true,
            ..Default::default()
        };

        let raw = RawTracking {
            blink_l: 0.9,
            blink_r: 0.1,
            ..Default::default()
        };
        let pose = filter.update(Some(raw), &settings, 1.0 / 60.0, 100.0, 1);
        assert!(!pose.blink_l);
        assert!(pose.blink_r);
    }
}
