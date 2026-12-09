use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AudioSettings {
    pub gain_db: f64,
    pub quiet_db: f64,
    pub loud_db: f64,
    pub face_quiet: f64,
    pub face_loud: f64,
    pub hold_ms: f64,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            gain_db: 0.0,
            quiet_db: -45.0,
            loud_db: -28.0,
            face_quiet: 0.15,
            face_loud: 0.45,
            hold_ms: 140.0,
        }
    }
}

fn apply_hold(level: &mut u8, hold_until: &mut f64, target: u8, hold_ms: f64, now_ms: f64) -> u8 {
    if target >= *level || now_ms >= *hold_until {
        *level = target;
        if target > 0 {
            *hold_until = now_ms + hold_ms;
        }
    }
    *level
}

/// Microphone dB level -> mouth level 0 (closed) / 1 (talking) / 2 (loud).
#[derive(Debug, Clone)]
pub struct MouthGate {
    pub level: u8,
    pub hold_until: f64,
    pub talk: f64,
    pub db: f64,
}

impl Default for MouthGate {
    fn default() -> Self {
        Self {
            level: 0,
            hold_until: 0.0,
            talk: 0.0,
            db: -100.0,
        }
    }
}

impl MouthGate {
    pub fn update(&mut self, raw_db: f64, a: &AudioSettings, now_ms: f64, dt: f64) -> u8 {
        let db = raw_db + a.gain_db;
        self.db = if db > self.db {
            db
        } else {
            self.db + (db - self.db) * (dt * 12.0).min(1.0)
        };
        let target = if db >= a.loud_db {
            2
        } else if db >= a.quiet_db {
            1
        } else {
            0
        };
        apply_hold(
            &mut self.level,
            &mut self.hold_until,
            target,
            a.hold_ms,
            now_ms,
        );
        let t = ((self.db - a.quiet_db) / (a.loud_db - a.quiet_db + 10.0).max(6.0)).clamp(0.0, 1.0);
        self.talk += (t - self.talk) * (dt * 15.0).min(1.0);
        self.level
    }
}

/// Face-tracked mouth openness (jawOpen 0..1) -> mouth level 0 / 1 / 2.
#[derive(Debug, Clone, Default)]
pub struct FaceMouthGate {
    pub level: u8,
    pub hold_until: f64,
    pub talk: f64,
    pub jaw: f64,
}

impl FaceMouthGate {
    pub fn update(&mut self, jaw: f64, a: &AudioSettings, now_ms: f64, dt: f64) -> u8 {
        self.jaw += (jaw - self.jaw) * (dt * 25.0).min(1.0);
        let target = if self.jaw >= a.face_loud {
            2
        } else if self.jaw >= a.face_quiet {
            1
        } else {
            0
        };
        apply_hold(
            &mut self.level,
            &mut self.hold_until,
            target,
            a.hold_ms,
            now_ms,
        );
        let t = ((self.jaw - a.face_quiet) / (a.face_loud - a.face_quiet).max(0.1)).clamp(0.0, 1.0);
        self.talk += (t - self.talk) * (dt * 20.0).min(1.0);
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouth_gate_holds_before_closing() {
        let mut gate = MouthGate::default();
        let cfg = AudioSettings::default();
        assert_eq!(gate.update(-20.0, &cfg, 100.0, 0.016), 2);
        // Drop below threshold within holdMs (140ms): stays open at 2
        assert_eq!(gate.update(-80.0, &cfg, 150.0, 0.016), 2);
        // Past holdUntil (240ms): closes to 0
        assert_eq!(gate.update(-80.0, &cfg, 250.0, 0.016), 0);
    }
}
