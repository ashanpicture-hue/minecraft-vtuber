/// RGBA Minecraft skin buffer (standard 64x64 or HD 128x128+, or legacy 64x32).
#[derive(Debug, Clone)]
pub struct Skin {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub slim: bool,
    pub data: Vec<u8>,
}

impl Skin {
    /// Parses raw RGBA pixel bytes into a `Skin`, detecting `scale` (`width / 64`)
    /// and slim (3px) vs classic (4px) arms.
    pub fn from_rgba(width: u32, height: u32, data: Vec<u8>) -> Result<Self, String> {
        if width < 64 || !width.is_multiple_of(64) {
            return Err(format!(
                "invalid skin width {width}: expected multiple of 64"
            ));
        }
        let expected_len = (width as usize) * (height as usize) * 4;
        if data.len() != expected_len {
            return Err(format!(
                "invalid RGBA buffer length {}: expected {expected_len}",
                data.len()
            ));
        }
        let scale = width / 64;
        let slim = if height >= width {
            detect_slim(&data, width, scale)
        } else {
            false
        };
        Ok(Self {
            width,
            height,
            scale,
            slim,
            data,
        })
    }

    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let k = ((y * self.width + x) * 4) as usize;
        [
            self.data[k],
            self.data[k + 1],
            self.data[k + 2],
            self.data[k + 3],
        ]
    }
}

/// Checks the 4th column of the right arm (u = 54..56, v = 20..32) for transparency,
/// matching `src/skin.js`.
fn detect_slim(data: &[u8], width: u32, s: u32) -> bool {
    for y in (20 * s)..(32 * s) {
        for x in (54 * s)..(56 * s) {
            let k = ((y * width + x) * 4 + 3) as usize;
            if data.get(k).copied().unwrap_or(0) > 0 {
                return false;
            }
        }
    }
    true
}

/// Generates a minimal valid 64x64 Steve-like default skin for headless tests/defaults.
pub fn default_skin() -> Skin {
    let mut data = vec![0u8; 64 * 64 * 4];
    let mut fill = |x0: u32, y0: u32, w: u32, h: u32, rgba: [u8; 4]| {
        for y in y0..(y0 + h) {
            for x in x0..(x0 + w) {
                let k = ((y * 64 + x) * 4) as usize;
                data[k..k + 4].copy_from_slice(&rgba);
            }
        }
    };
    fill(0, 0, 32, 16, [227, 176, 138, 255]); // head
    fill(16, 16, 24, 16, [52, 148, 165, 255]); // torso
    fill(40, 16, 16, 16, [227, 176, 138, 255]); // right arm (4px -> classic)
    fill(32, 48, 16, 16, [227, 176, 138, 255]); // left arm
    fill(0, 16, 16, 16, [59, 66, 145, 255]); // right leg
    fill(16, 48, 16, 16, [59, 66, 145, 255]); // left leg
    Skin::from_rgba(64, 64, data).expect("valid 64x64 default skin")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_classic_vs_slim_arms() {
        let classic = default_skin();
        assert!(!classic.slim);

        let mut slim_data = classic.data.clone();
        for y in 20..32 {
            for x in 54..56 {
                let k = ((y * 64 + x) * 4) as usize;
                slim_data[k + 3] = 0;
            }
        }
        let slim = Skin::from_rgba(64, 64, slim_data).unwrap();
        assert!(slim.slim);
    }
}
