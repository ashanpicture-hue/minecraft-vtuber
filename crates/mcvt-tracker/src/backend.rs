use crate::filter::RawTracking;

/// Trait for native tracking backends (ONNX Runtime FaceMesh/Pose, CoreML,
/// DirectML, or custom detectors).
pub trait TrackerBackend: Send {
    fn name(&self) -> &'static str;
    fn process_rgb(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
        timestamp_s: f64,
    ) -> Result<Option<RawTracking>, String>;
}

/// Converts normalized 2D face landmarks (nose tip, left/right eye corners,
/// mouth corners, upper/lower lip, eyelids) into `RawTracking`.
#[derive(Debug, Clone, Copy)]
pub struct FaceKeypoints {
    pub nose: [f32; 2],
    pub left_eye_outer: [f32; 2],
    pub left_eye_inner: [f32; 2],
    pub left_eye_top: [f32; 2],
    pub left_eye_bottom: [f32; 2],
    pub right_eye_outer: [f32; 2],
    pub right_eye_inner: [f32; 2],
    pub right_eye_top: [f32; 2],
    pub right_eye_bottom: [f32; 2],
    pub mouth_left: [f32; 2],
    pub mouth_right: [f32; 2],
    pub lip_top: [f32; 2],
    pub lip_bottom: [f32; 2],
}

fn dist2(a: [f32; 2], b: [f32; 2]) -> f64 {
    let dx = (a[0] - b[0]) as f64;
    let dy = (a[1] - b[1]) as f64;
    (dx * dx + dy * dy).sqrt()
}

pub fn solve_head_and_expressions(kp: FaceKeypoints) -> RawTracking {
    let eye_mid_x = ((kp.left_eye_outer[0] + kp.right_eye_outer[0]) * 0.5) as f64;
    let eye_mid_y = ((kp.left_eye_outer[1] + kp.right_eye_outer[1]) * 0.5) as f64;
    let iod = dist2(kp.left_eye_outer, kp.right_eye_outer).max(1e-4);

    // Yaw: horizontal nose offset relative to inter-ocular midpoint
    let yaw = (((kp.nose[0] as f64) - eye_mid_x) / iod * 2.2).clamp(-1.3, 1.3);
    // Pitch: vertical nose-to-eye ratio relative to neutral ~0.35 * iod
    let nose_drop = ((kp.nose[1] as f64) - eye_mid_y) / iod;
    let pitch = ((nose_drop - 0.35) * 2.0).clamp(-0.9, 0.9);
    // Roll: angle of the eye line
    let dx = (kp.right_eye_outer[0] - kp.left_eye_outer[0]) as f64;
    let dy = (kp.right_eye_outer[1] - kp.left_eye_outer[1]) as f64;
    let roll = dy.atan2(dx).clamp(-0.8, 0.8);

    // Eye Aspect Ratio (EAR) -> inverted to blink score [0..1]
    let ear_l = dist2(kp.left_eye_top, kp.left_eye_bottom)
        / dist2(kp.left_eye_outer, kp.left_eye_inner).max(1e-4);
    let ear_r = dist2(kp.right_eye_top, kp.right_eye_bottom)
        / dist2(kp.right_eye_outer, kp.right_eye_inner).max(1e-4);
    let blink_l = (1.0 - (ear_l / 0.30)).clamp(0.0, 1.0);
    let blink_r = (1.0 - (ear_r / 0.30)).clamp(0.0, 1.0);

    // Mouth Aspect Ratio (MAR) -> jaw openness [0..1]
    let mar = dist2(kp.lip_top, kp.lip_bottom) / dist2(kp.mouth_left, kp.mouth_right).max(1e-4);
    let jaw = ((mar - 0.05) / 0.45).clamp(0.0, 1.0);

    RawTracking {
        yaw,
        pitch,
        roll,
        x: (eye_mid_x - 0.5) * 30.0,
        y: (eye_mid_y - 0.5) * 30.0,
        z: -iod * 50.0,
        blink_l,
        blink_r,
        jaw,
    }
}

/// Lightweight built-in brightness centroid estimator used when no ONNX model
/// file is supplied yet.
pub struct CentroidProbeBackend;

impl TrackerBackend for CentroidProbeBackend {
    fn name(&self) -> &'static str {
        "centroid-probe"
    }

    fn process_rgb(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
        _timestamp_s: f64,
    ) -> Result<Option<RawTracking>, String> {
        if width == 0 || height == 0 || rgb.len() < (width * height * 3) as usize {
            return Ok(None);
        }
        let mut sum_x = 0.0f64;
        let mut sum_y = 0.0f64;
        let mut sum_w = 0.0f64;
        for y in (0..height).step_by(4) {
            for x in (0..width).step_by(4) {
                let idx = ((y * width + x) * 3) as usize;
                let r = rgb[idx] as f64;
                let g = rgb[idx + 1] as f64;
                let b = rgb[idx + 2] as f64;
                let luma = 0.299 * r + 0.587 * g + 0.114 * b;
                if luma > 40.0 {
                    sum_x += x as f64 * luma;
                    sum_y += y as f64 * luma;
                    sum_w += luma;
                }
            }
        }
        if sum_w < 1.0 {
            return Ok(None);
        }
        let cx = (sum_x / sum_w) / width as f64 - 0.5;
        let cy = (sum_y / sum_w) / height as f64 - 0.5;
        Ok(Some(RawTracking {
            yaw: -cx * 0.8,
            pitch: cy * 0.6,
            x: cx * 20.0,
            y: cy * 20.0,
            ..Default::default()
        }))
    }
}

#[cfg(feature = "onnx")]
pub struct OnnxFaceBackend {
    session: ort::session::Session,
}

#[cfg(feature = "onnx")]
impl OnnxFaceBackend {
    /// Loads a FaceMesh / facial landmark ONNX model using DirectML (Windows),
    /// CoreML (macOS), or CPU/CUDA (Linux) automatically.
    pub fn from_file(model_path: &std::path::Path) -> Result<Self, String> {
        let env = ort::init()
            .build()
            .map_err(|e| format!("ort env init error: {e}"))?;
        let mut builder = ort::session::Session::builder(&env)
            .map_err(|e| format!("ort session builder error: {e}"))?;
        let session = builder
            .commit_from_file(model_path)
            .map_err(|e| format!("failed to load ONNX model {}: {e}", model_path.display()))?;
        Ok(Self { session })
    }
}

#[cfg(feature = "onnx")]
impl TrackerBackend for OnnxFaceBackend {
    fn name(&self) -> &'static str {
        "onnx-facemesh"
    }

    fn process_rgb(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
        _timestamp_s: f64,
    ) -> Result<Option<RawTracking>, String> {
        if width == 0 || height == 0 || rgb.len() < (width * height * 3) as usize {
            return Ok(None);
        }
        // Resize RGB frame to 192x192 NCHW float32 [0..1] for FaceMesh-style ONNX models
        const IN_SZ: usize = 192;
        let mut input = vec![0.0f32; 3 * IN_SZ * IN_SZ];
        for iy in 0..IN_SZ {
            let sy = (iy * height as usize) / IN_SZ;
            for ix in 0..IN_SZ {
                let sx = (ix * width as usize) / IN_SZ;
                let src_idx = (sy * width as usize + sx) * 3;
                let dst = iy * IN_SZ + ix;
                input[dst] = rgb[src_idx] as f32 / 255.0;
                input[IN_SZ * IN_SZ + dst] = rgb[src_idx + 1] as f32 / 255.0;
                input[2 * IN_SZ * IN_SZ + dst] = rgb[src_idx + 2] as f32 / 255.0;
            }
        }
        let tensor = ort::value::Tensor::from_array(([1, 3, IN_SZ, IN_SZ], input))
            .map_err(|e| format!("tensor error: {e}"))?;
        let outputs = self
            .session
            .run(ort::inputs![tensor])
            .map_err(|e| format!("onnx run error: {e}"))?;
        let Some((_name, first)) = outputs.iter().next() else {
            return Ok(None);
        };
        let (_shape, data) = first
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("output extract error: {e}"))?;
        // Expect at least 468*3 landmark floats; index key MediaPipe FaceMesh points
        if data.len() < 468 * 3 {
            return Ok(None);
        }
        let pt = |idx: usize| -> [f32; 2] {
            [
                data[idx * 3] / IN_SZ as f32,
                data[idx * 3 + 1] / IN_SZ as f32,
            ]
        };
        Ok(Some(solve_head_and_expressions(FaceKeypoints {
            nose: pt(1),
            left_eye_outer: pt(33),
            left_eye_inner: pt(133),
            left_eye_top: pt(159),
            left_eye_bottom: pt(145),
            right_eye_outer: pt(263),
            right_eye_inner: pt(362),
            right_eye_top: pt(386),
            right_eye_bottom: pt(374),
            mouth_left: pt(61),
            mouth_right: pt(291),
            lip_top: pt(13),
            lip_bottom: pt(14),
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solves_yaw_blink_and_jaw_from_keypoints() {
        let kp = FaceKeypoints {
            nose: [0.55, 0.50],
            left_eye_outer: [0.35, 0.40],
            left_eye_inner: [0.43, 0.40],
            left_eye_top: [0.39, 0.399],
            left_eye_bottom: [0.39, 0.401], // closed left eye
            right_eye_outer: [0.65, 0.40],
            right_eye_inner: [0.57, 0.40],
            right_eye_top: [0.61, 0.38],
            right_eye_bottom: [0.61, 0.42], // open right eye
            mouth_left: [0.42, 0.65],
            mouth_right: [0.58, 0.65],
            lip_top: [0.50, 0.63],
            lip_bottom: [0.50, 0.69], // open mouth
        };
        let raw = solve_head_and_expressions(kp);
        assert!(raw.yaw > 0.2);
        assert!(raw.blink_l > 0.7);
        assert!(raw.blink_r < 0.2);
        assert!(raw.jaw > 0.5);
    }
}
