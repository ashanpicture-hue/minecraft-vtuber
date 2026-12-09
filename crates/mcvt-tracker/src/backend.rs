use crate::arms::PoseLandmark;
use crate::filter::RawTracking;

#[derive(Debug, Clone, Default)]
pub struct BackendFrame {
    pub face: Option<RawTracking>,
    pub pose_landmarks: Option<Vec<PoseLandmark>>,
}

/// Trait for native tracking backends (ONNX Runtime MoveNet/FaceMesh, CoreML,
/// DirectML, or custom detectors).
pub trait TrackerBackend: Send {
    fn name(&self) -> &'static str;
    fn process_rgb(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
        timestamp_s: f64,
    ) -> Result<BackendFrame, String>;
}

/// Converts normalized 2D face landmarks into `RawTracking`.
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

    let yaw = (((kp.nose[0] as f64) - eye_mid_x) / iod * 2.2).clamp(-1.3, 1.3);
    let nose_drop = ((kp.nose[1] as f64) - eye_mid_y) / iod;
    let pitch = ((nose_drop - 0.35) * 2.0).clamp(-0.9, 0.9);
    let dx = (kp.right_eye_outer[0] - kp.left_eye_outer[0]) as f64;
    let dy = (kp.right_eye_outer[1] - kp.left_eye_outer[1]) as f64;
    let roll = dy.atan2(dx).clamp(-0.8, 0.8);

    let ear_l = dist2(kp.left_eye_top, kp.left_eye_bottom)
        / dist2(kp.left_eye_outer, kp.left_eye_inner).max(1e-4);
    let ear_r = dist2(kp.right_eye_top, kp.right_eye_bottom)
        / dist2(kp.right_eye_outer, kp.right_eye_inner).max(1e-4);
    let blink_l = (1.0 - (ear_l / 0.30)).clamp(0.0, 1.0);
    let blink_r = (1.0 - (ear_r / 0.30)).clamp(0.0, 1.0);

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

/// Converts MoveNet 17 keypoints (`[y, x, score] * 17`) into head `RawTracking`
/// and 23-element MediaPipe-indexed `PoseLandmark`s for `ArmFilter`.
pub fn solve_movenet_keypoints(kp17: &[f32], aspect: f32) -> BackendFrame {
    if kp17.len() < 17 * 3 {
        return BackendFrame::default();
    }
    let pt = |i: usize| -> (f32, f32, f32) { (kp17[i * 3 + 1], kp17[i * 3], kp17[i * 3 + 2]) };
    let (nx, ny, ns) = pt(0);
    let (lex, ley, les) = pt(1);
    let (rex, rey, res) = pt(2);
    let (lax, _lay, las) = pt(3);
    let (rax, _ray, ras) = pt(4);

    let face = if ns.min(les).min(res) >= 0.3 {
        let eye_mid_x = ((lex + rex) * 0.5) as f64;
        let eye_mid_y = ((ley + rey) * 0.5) as f64;
        let dx_eye = ((rex - lex) * aspect) as f64;
        let dy_eye = (rey - ley) as f64;
        let iod = dx_eye.hypot(dy_eye).max(1e-4);

        let nose_yaw = (((nx as f64) - eye_mid_x) * aspect as f64) / iod * 0.85;
        let yaw = if las.min(ras) >= 0.25 {
            let dl = ((nx - lax).abs() * aspect) as f64;
            let dr = ((rax - nx).abs() * aspect) as f64;
            let ear_yaw = (dl - dr) / (dl + dr).max(1e-4) * 0.9;
            (nose_yaw * 0.5 + ear_yaw * 0.5).clamp(-1.1, 1.1)
        } else {
            nose_yaw.clamp(-1.1, 1.1)
        };
        let pitch = (((ny as f64 - eye_mid_y) / iod - 0.30) * 0.75).clamp(-0.75, 0.75);
        let roll = (-dy_eye.atan2(dx_eye)).clamp(-0.65, 0.65);

        Some(RawTracking {
            yaw,
            pitch,
            roll,
            x: (eye_mid_x - 0.5) * 14.0,
            y: (eye_mid_y - 0.5) * 14.0,
            z: -iod * 50.0,
            ..Default::default()
        })
    } else {
        None
    };

    let mut lms = vec![PoseLandmark::default(); 23];
    for (mn, mp) in [(5, 11), (6, 12), (7, 13), (8, 14), (9, 15), (10, 16)] {
        let (x, y, s) = pt(mn);
        lms[mp] = PoseLandmark {
            x,
            y,
            z: 0.0,
            visibility: s,
        };
    }

    BackendFrame {
        face,
        pose_landmarks: Some(lms),
    }
}

/// Lightweight built-in brightness centroid estimator used when no ONNX model
/// file is supplied.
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
    ) -> Result<BackendFrame, String> {
        if width == 0 || height == 0 || rgb.len() < (width * height * 3) as usize {
            return Ok(BackendFrame::default());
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
            return Ok(BackendFrame::default());
        }
        let cx = (sum_x / sum_w) / width as f64 - 0.5;
        let cy = (sum_y / sum_w) / height as f64 - 0.5;
        Ok(BackendFrame {
            face: Some(RawTracking {
                yaw: -cx * 0.8,
                pitch: cy * 0.6,
                x: cx * 20.0,
                y: cy * 20.0,
                ..Default::default()
            }),
            pose_landmarks: None,
        })
    }
}

#[cfg(feature = "onnx")]
pub struct OnnxMoveNetBackend {
    _env: ort::environment::Environment,
    session: ort::session::Session,
    input_buf: Vec<i32>,
    smooth_kp: [f32; 17 * 3],
    has_prev: bool,
}

#[cfg(feature = "onnx")]
fn ort_dylib_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

#[cfg(feature = "onnx")]
impl OnnxMoveNetBackend {
    pub fn from_file(model_path: &std::path::Path) -> Result<Self, String> {
        let exe_dll = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(ort_dylib_name())));
        let env = match exe_dll.filter(|p| p.exists()) {
            Some(dll) => ort::init_from(&dll)
                .map_err(|e| format!("ort init_from {} error: {e}", dll.display()))?
                .build()
                .map_err(|e| format!("ort env build error: {e}"))?,
            None => ort::init()
                .build()
                .map_err(|e| format!("ort env init error: {e}"))?,
        };
        let mut builder = ort::session::Session::builder(&env)
            .map_err(|e| format!("ort session builder error: {e}"))?;
        let session = builder
            .commit_from_file(model_path)
            .map_err(|e| format!("failed to load ONNX model {}: {e}", model_path.display()))?;
        Ok(Self {
            _env: env,
            session,
            input_buf: vec![0i32; 192 * 192 * 3],
            smooth_kp: [0.0; 17 * 3],
            has_prev: false,
        })
    }
}

#[cfg(feature = "onnx")]
impl TrackerBackend for OnnxMoveNetBackend {
    fn name(&self) -> &'static str {
        "onnx-movenet"
    }

    fn process_rgb(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
        _timestamp_s: f64,
    ) -> Result<BackendFrame, String> {
        if width == 0 || height == 0 || rgb.len() < (width * height * 3) as usize {
            return Ok(BackendFrame::default());
        }
        const IN_SZ: usize = 192;
        if self.input_buf.len() != IN_SZ * IN_SZ * 3 {
            self.input_buf.resize(IN_SZ * IN_SZ * 3, 0);
        }
        for iy in 0..IN_SZ {
            let sy = (iy * height as usize) / IN_SZ;
            for ix in 0..IN_SZ {
                let sx = (ix * width as usize) / IN_SZ;
                let src = (sy * width as usize + sx) * 3;
                let dst = (iy * IN_SZ + ix) * 3;
                self.input_buf[dst] = rgb[src] as i32;
                self.input_buf[dst + 1] = rgb[src + 1] as i32;
                self.input_buf[dst + 2] = rgb[src + 2] as i32;
            }
        }
        let tensor = ort::value::Tensor::from_array((
            [1, IN_SZ, IN_SZ, 3],
            self.input_buf.clone().into_boxed_slice(),
        ))
        .map_err(|e| format!("tensor error: {e}"))?;
        let outputs = self
            .session
            .run(ort::inputs![tensor])
            .map_err(|e| format!("onnx run error: {e}"))?;
        let Some((_name, first)) = outputs.iter().next() else {
            return Ok(BackendFrame::default());
        };
        let (_shape, data) = first
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("output extract error: {e}"))?;
        let aspect = width as f32 / height as f32;
        if data.len() >= 17 * 3 {
            if !self.has_prev {
                self.smooth_kp.copy_from_slice(&data[..17 * 3]);
                self.has_prev = true;
            } else {
                for i in 0..17 {
                    let base = i * 3;
                    let score = data[base + 2];
                    if score >= 0.30 {
                        let a = 0.45f32;
                        self.smooth_kp[base] += (data[base] - self.smooth_kp[base]) * a;
                        self.smooth_kp[base + 1] += (data[base + 1] - self.smooth_kp[base + 1]) * a;
                    }
                    self.smooth_kp[base + 2] = score;
                }
            }
            return Ok(solve_movenet_keypoints(&self.smooth_kp, aspect));
        }
        Ok(solve_movenet_keypoints(data, aspect))
    }
}

#[cfg(feature = "mediapipe")]
pub struct MediaPipeFaceBackend {
    landmarker: mediapipe::FaceLandmarker,
}

#[cfg(feature = "mediapipe")]
impl MediaPipeFaceBackend {
    pub fn from_file(model_path: &std::path::Path) -> Result<Self, String> {
        let landmarker =
            mediapipe::FaceLandmarker::builder(mediapipe::ModelSource::path(model_path))
                .output_blendshapes(true)
                .output_transformation_matrixes(true)
                .build_for_video()
                .map_err(|e| format!("mediapipe FaceLandmarker init error: {e}"))?;
        Ok(Self { landmarker })
    }
}

#[cfg(feature = "mediapipe")]
impl TrackerBackend for MediaPipeFaceBackend {
    fn name(&self) -> &'static str {
        "mediapipe-rs"
    }

    fn process_rgb(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
        timestamp_s: f64,
    ) -> Result<BackendFrame, String> {
        let img = mediapipe::Image::from_rgb(mediapipe::Size { width, height }, rgb)
            .map_err(|e| format!("mediapipe image error: {e}"))?;
        let ts_ms = (timestamp_s * 1000.0).max(0.0) as i64;
        let ts = mediapipe::Timestamp::from_millis(ts_ms);
        let res = self
            .landmarker
            .detect_for_video(&img, ts)
            .map_err(|e| format!("mediapipe detect_for_video error: {e}"))?;

        let Some(mat) = res.transformation_matrixes.first() else {
            return Ok(BackendFrame::default());
        };
        let mut cols = [0.0f32; 16];
        for c in 0..4 {
            for r in 0..4 {
                cols[c * 4 + r] = mat.get(r, c);
            }
        }
        let m4 = glam::Mat4::from_cols_array(&cols);
        let (_scale, rot, trans) = m4.to_scale_rotation_translation();
        let (yaw, pitch, roll) = rot.to_euler(glam::EulerRot::YXZ);

        let mut blink_l = 0.0;
        let mut blink_r = 0.0;
        let mut jaw = 0.0;
        if let Some(cats) = res.blendshapes.first() {
            for c in cats {
                match c.category_name.as_deref() {
                    Some("eyeBlinkLeft") => blink_l = c.score.get() as f64,
                    Some("eyeBlinkRight") => blink_r = c.score.get() as f64,
                    Some("jawOpen") => jaw = c.score.get() as f64,
                    _ => {}
                }
            }
        }

        Ok(BackendFrame {
            face: Some(RawTracking {
                yaw: yaw as f64,
                pitch: pitch as f64,
                roll: roll as f64,
                x: trans.x as f64,
                y: trans.y as f64,
                z: trans.z as f64,
                blink_l,
                blink_r,
                jaw,
            }),
            pose_landmarks: None,
        })
    }
}

#[cfg(all(feature = "mediapipe", feature = "onnx"))]
pub struct HybridMediaPipeMoveNetBackend {
    mp: MediaPipeFaceBackend,
    mn: OnnxMoveNetBackend,
}

#[cfg(all(feature = "mediapipe", feature = "onnx"))]
impl HybridMediaPipeMoveNetBackend {
    pub fn from_files(
        face_task: &std::path::Path,
        movenet_onnx: &std::path::Path,
    ) -> Result<Self, String> {
        let mp = MediaPipeFaceBackend::from_file(face_task)?;
        let mn = OnnxMoveNetBackend::from_file(movenet_onnx)?;
        Ok(Self { mp, mn })
    }
}

#[cfg(all(feature = "mediapipe", feature = "onnx"))]
impl TrackerBackend for HybridMediaPipeMoveNetBackend {
    fn name(&self) -> &'static str {
        "mediapipe-rs+movenet"
    }

    fn process_rgb(
        &mut self,
        rgb: &[u8],
        width: u32,
        height: u32,
        timestamp_s: f64,
    ) -> Result<BackendFrame, String> {
        let face_frame = self.mp.process_rgb(rgb, width, height, timestamp_s)?;
        let body_frame = self.mn.process_rgb(rgb, width, height, timestamp_s)?;
        Ok(BackendFrame {
            face: face_frame.face.or(body_frame.face),
            pose_landmarks: body_frame.pose_landmarks,
        })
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
            left_eye_bottom: [0.39, 0.401],
            right_eye_outer: [0.65, 0.40],
            right_eye_inner: [0.57, 0.40],
            right_eye_top: [0.61, 0.38],
            right_eye_bottom: [0.61, 0.42],
            mouth_left: [0.42, 0.65],
            mouth_right: [0.58, 0.65],
            lip_top: [0.50, 0.63],
            lip_bottom: [0.50, 0.69],
        };
        let raw = solve_head_and_expressions(kp);
        assert!(raw.yaw > 0.2);
        assert!(raw.blink_l > 0.7);
        assert!(raw.blink_r < 0.2);
        assert!(raw.jaw > 0.5);
    }

    #[test]
    fn movenet_extracts_face_and_arm_landmarks() {
        let mut kp17 = vec![0.0f32; 17 * 3];
        let set = |buf: &mut [f32], i: usize, x: f32, y: f32, s: f32| {
            buf[i * 3] = y;
            buf[i * 3 + 1] = x;
            buf[i * 3 + 2] = s;
        };
        set(&mut kp17, 0, 0.55, 0.45, 0.9);
        set(&mut kp17, 1, 0.40, 0.35, 0.9);
        set(&mut kp17, 2, 0.60, 0.35, 0.9);
        set(&mut kp17, 5, 0.35, 0.60, 0.9);
        set(&mut kp17, 7, 0.30, 0.75, 0.9);
        set(&mut kp17, 9, 0.25, 0.55, 0.9);
        let frame = solve_movenet_keypoints(&kp17, 4.0 / 3.0);
        assert!(frame.face.is_some());
        let lms = frame.pose_landmarks.unwrap();
        assert_eq!(lms.len(), 23);
        assert!((lms[15].x - 0.25).abs() < 1e-5);
    }

    #[cfg(feature = "onnx")]
    #[test]
    fn onnx_movenet_loads_and_runs_dummy_frame() {
        let model = std::path::Path::new("../../models/movenet_lightning.onnx");
        if !model.exists() {
            return;
        }
        let dll = std::path::Path::new("D:/rust/target/debug/onnxruntime.dll");
        if dll.exists() {
            std::env::set_var("ORT_DYLIB_PATH", dll);
        }
        let mut backend = OnnxMoveNetBackend::from_file(model).expect("load movenet");
        let rgb = vec![128u8; 640 * 480 * 3];
        let out = backend
            .process_rgb(&rgb, 640, 480, 0.0)
            .expect("run movenet");
        assert!(out.pose_landmarks.is_some());
    }
}
