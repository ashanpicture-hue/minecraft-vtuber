use futures_util::{SinkExt, StreamExt};
use mcvt_tracker::{
    arms::{ArmAim, ArmFilter, ArmSettings, PoseLandmark},
    backend::{CentroidProbeBackend, TrackerBackend},
    camera::{list_cameras, open_camera, CaptureConfig},
    filter::{NeutralPose, PoseFilter, TrackingSettings},
};
use nokhwa::pixel_format::RgbFormat;
use serde_json::Value;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;
use tokio_tungstenite::{connect_async, tungstenite::Message};

struct LiveConfig {
    tracking: TrackingSettings,
    arms: ArmSettings,
    camera_idx: u32,
    switch_camera: bool,
}

fn apply_state_json(cfg: &mut LiveConfig, state: &Value) {
    if let Some(tr) = state.get("tracking") {
        if let Some(v) = tr.get("mirror").and_then(|v| v.as_bool()) {
            cfg.tracking.mirror = v;
            cfg.arms.mirror = v;
        }
        if let Some(v) = tr.get("headSensitivity").and_then(|v| v.as_f64()) {
            cfg.tracking.head_sensitivity = v;
        }
        if let Some(v) = tr.get("pitchInvert").and_then(|v| v.as_bool()) {
            cfg.tracking.pitch_invert = v;
        }
        if let Some(v) = tr.get("lean").and_then(|v| v.as_f64()) {
            cfg.tracking.lean = v;
        }
        if let Some(v) = tr.get("blinkThreshold").and_then(|v| v.as_f64()) {
            cfg.tracking.blink_threshold = v;
        }
        if let Some(v) = tr.get("winks").and_then(|v| v.as_bool()) {
            cfg.tracking.winks = v;
        }
        if let Some(v) = tr.get("returnAfter").and_then(|v| v.as_f64()) {
            cfg.tracking.return_after = v;
        }
    }
    if let Some(m) = state.get("model") {
        if let Some(v) = m.get("elbows").and_then(|v| v.as_bool()) {
            cfg.arms.elbows = v;
        }
    }
    if let Some(a) = state.get("arms") {
        if let Some(v) = a.get("enabled").and_then(|v| v.as_bool()) {
            cfg.arms.enabled = v;
        }
        if let Some(v) = a.get("aim").and_then(|v| v.as_str()) {
            cfg.arms.aim = if v == "elbow" {
                ArmAim::Elbow
            } else {
                ArmAim::Wrist
            };
        }
        if let Some(v) = a.get("handTwist").and_then(|v| v.as_bool()) {
            cfg.arms.hand_twist = v;
        }
        if let Some(v) = a.get("twistAmount").and_then(|v| v.as_f64()) {
            cfg.arms.twist_amount = v as f32;
        }
        if let Some(v) = a.get("twistOffset").and_then(|v| v.as_f64()) {
            cfg.arms.twist_offset_deg = v as f32;
        }
        if let Some(v) = a.get("depth").and_then(|v| v.as_f64()) {
            cfg.arms.depth = v as f32;
        }
        if let Some(v) = a.get("smoothing").and_then(|v| v.as_f64()) {
            cfg.arms.smoothing = v as f32;
        }
        if let Some(v) = a.get("minVisibility").and_then(|v| v.as_f64()) {
            cfg.arms.min_visibility = v as f32;
        }
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--list-cameras") {
        match list_cameras() {
            Ok(cams) if cams.is_empty() => println!("No cameras found."),
            Ok(cams) => {
                for c in cams {
                    println!("[{}] {} ({})", c.index, c.name, c.description);
                }
            }
            Err(e) => {
                eprintln!("Error listing cameras: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let camera_idx: u32 = arg_value(&args, "--camera")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let fps: u32 = arg_value(&args, "--fps")
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let server_url =
        arg_value(&args, "--server").unwrap_or_else(|| "ws://127.0.0.1:8417/ws".to_string());
    let model_path = arg_value(&args, "--model").or_else(|| {
        let p = Path::new("models/movenet_lightning.onnx");
        p.exists().then(|| p.to_string_lossy().into_owned())
    });

    let live_cfg = Arc::new(Mutex::new(LiveConfig {
        tracking: TrackingSettings::default(),
        arms: ArmSettings {
            min_visibility: 0.45,
            smoothing: 0.75,
            ..Default::default()
        },
        camera_idx,
        switch_camera: false,
    }));

    let (tx, mut rx) = watch::channel(String::new());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_cap = Arc::clone(&stop);
    let cal_req = Arc::new(AtomicBool::new(false));
    let cal_cap = Arc::clone(&cal_req);
    let cfg_cap = Arc::clone(&live_cfg);

    let capture_thread = std::thread::spawn(move || {
        let mut cur_cam_idx = camera_idx;
        let mut cam = match open_camera(CaptureConfig {
            index: cur_cam_idx,
            width: 640,
            height: 480,
            fps,
        }) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{e}");
                return;
            }
        };
        let mut backend: Box<dyn TrackerBackend> = select_backend(model_path.as_deref());
        let mut filter = PoseFilter::new();
        let mut arm_filter = ArmFilter::new();
        let mut world_lms: Vec<PoseLandmark> = Vec::with_capacity(23);
        let start = Instant::now();
        let mut last = start;
        let mut seq = 0i64;
        let mut cal_samples = 0u32;
        let mut cal_acc = [0.0f64; 4];

        println!(
            "Camera {} opened ({}x{} @ target {} fps) using backend '{}'",
            cur_cam_idx,
            cam.resolution().width(),
            cam.resolution().height(),
            fps,
            backend.name()
        );

        while !stop_cap.load(Ordering::Relaxed) {
            let (tr_settings, arm_settings, want_switch, next_idx) = {
                let mut g = cfg_cap.lock().expect("live config lock");
                let sw = g.switch_camera;
                g.switch_camera = false;
                (g.tracking.clone(), g.arms.clone(), sw, g.camera_idx)
            };

            if want_switch && next_idx != cur_cam_idx {
                drop(cam);
                match open_camera(CaptureConfig {
                    index: next_idx,
                    width: 640,
                    height: 480,
                    fps,
                }) {
                    Ok(new_cam) => {
                        cur_cam_idx = next_idx;
                        cam = new_cam;
                        println!("Switched to camera {cur_cam_idx}");
                    }
                    Err(e) => {
                        eprintln!("Failed to switch to camera {next_idx}: {e}");
                        return;
                    }
                }
            }

            let Ok(frame) = cam.frame() else {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            };
            let Ok(decoded) = frame.decode_image::<RgbFormat>() else {
                continue;
            };
            let now = Instant::now();
            let dt = (now - last).as_secs_f64().clamp(1e-4, 0.25);
            last = now;
            let now_ms = now.duration_since(start).as_secs_f64() * 1000.0;
            seq += 1;

            let out = match backend.process_rgb(
                decoded.as_raw(),
                decoded.width(),
                decoded.height(),
                now_ms / 1000.0,
            ) {
                Ok(o) => o,
                Err(e) => {
                    if seq % 120 == 1 {
                        eprintln!("Tracker backend error: {e}");
                    }
                    continue;
                }
            };

            if cal_cap.swap(false, Ordering::Relaxed) {
                if let Some(raw) = filter.last_good_raw().or(out.face) {
                    let mut g = cfg_cap.lock().expect("live config lock");
                    g.tracking.neutral = NeutralPose {
                        yaw: raw.yaw,
                        pitch: raw.pitch,
                        roll: raw.roll,
                        x: raw.x,
                    };
                    println!("Calibrated neutral pose");
                }
            } else if cal_samples < 15 {
                if let Some(raw) = out.face {
                    cal_acc[0] += raw.yaw;
                    cal_acc[1] += raw.pitch;
                    cal_acc[2] += raw.roll;
                    cal_acc[3] += raw.x;
                    cal_samples += 1;
                    if cal_samples == 15 {
                        let mut g = cfg_cap.lock().expect("live config lock");
                        g.tracking.neutral = NeutralPose {
                            yaw: cal_acc[0] / 15.0,
                            pitch: cal_acc[1] / 15.0,
                            roll: cal_acc[2] / 15.0,
                            x: cal_acc[3] / 15.0,
                        };
                        println!("Auto-calibrated neutral pose");
                    }
                }
            }

            let aspect = decoded.width() as f32 / decoded.height().max(1) as f32;
            let arms = match out.pose_landmarks.as_deref() {
                Some(lms) => {
                    world_lms.clear();
                    world_lms.extend(lms.iter().map(|lm| PoseLandmark {
                        x: lm.x * aspect,
                        ..*lm
                    }));
                    arm_filter.update(Some(lms), Some(&world_lms), &arm_settings, dt as f32)
                }
                None => arm_filter.update(None, None, &arm_settings, dt as f32),
            };

            let pose = filter.update(out.face, &tr_settings, dt, now_ms, seq);
            let mut full_pose = pose.clone();
            full_pose.arms = Some(arms);
            if let Ok(json) = serde_json::to_string(&full_pose) {
                let _ = tx.send(json);
            }
        }
    });

    let cfg_ws = Arc::clone(&live_cfg);
    let ws_task = tokio::spawn(async move {
        loop {
            match connect_async(&server_url).await {
                Ok((ws, _)) => {
                    println!("Connected to {server_url}");
                    let (mut write, mut read) = ws.split();
                    let _ = write
                        .send(Message::Text(r#"{"type":"hello","role":"tracker"}"#.into()))
                        .await;
                    if let Ok(cams) = list_cameras() {
                        let devs: Vec<_> = cams
                            .iter()
                            .map(|c| serde_json::json!({ "index": c.index, "name": c.name }))
                            .collect();
                        let cam_msg =
                            serde_json::json!({ "type": "cameras", "devices": devs }).to_string();
                        let _ = write.send(Message::Text(cam_msg.into())).await;
                    }
                    let cal_ws = Arc::clone(&cal_req);
                    let cfg_in = Arc::clone(&cfg_ws);
                    let read_drain = tokio::spawn(async move {
                        while let Some(Ok(msg)) = read.next().await {
                            if let Message::Text(t) = msg {
                                let Ok(val) = serde_json::from_str::<Value>(&t) else {
                                    continue;
                                };
                                match val.get("type").and_then(|v| v.as_str()) {
                                    Some("calibrate") => {
                                        cal_ws.store(true, Ordering::Relaxed);
                                    }
                                    Some("state") => {
                                        if let Some(st) = val.get("state") {
                                            let inner = st.get("settings").unwrap_or(st);
                                            let mut g = cfg_in.lock().expect("live config lock");
                                            apply_state_json(&mut g, inner);
                                        }
                                    }
                                    Some("tracker_config") => {
                                        if let Some(idx) = val
                                            .get("camera")
                                            .and_then(|v| v.as_u64())
                                            .map(|n| n as u32)
                                        {
                                            let mut g = cfg_in.lock().expect("live config lock");
                                            g.camera_idx = idx;
                                            g.switch_camera = true;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    });
                    while rx.changed().await.is_ok() {
                        let msg = rx.borrow().clone();
                        if !msg.is_empty() && write.send(Message::Text(msg.into())).await.is_err() {
                            break;
                        }
                    }
                    read_drain.abort();
                }
                Err(e) => {
                    eprintln!("WebSocket connect failed ({e}), retrying in 1.5s...");
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                }
            }
        }
    });

    let _ = tokio::signal::ctrl_c().await;
    stop.store(true, Ordering::Relaxed);
    ws_task.abort();
    let _ = capture_thread.join();
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn select_backend(model_path: Option<&str>) -> Box<dyn TrackerBackend> {
    let face_task = Path::new("models/face_landmarker.task");
    #[cfg(all(feature = "mediapipe", feature = "onnx"))]
    if face_task.exists() {
        if let Some(p) = model_path {
            match mcvt_tracker::backend::HybridMediaPipeMoveNetBackend::from_files(
                face_task,
                Path::new(p),
            ) {
                Ok(b) => return Box::new(b),
                Err(e) => eprintln!("Hybrid MediaPipe+MoveNet init failed ({e})"),
            }
        }
    }
    #[cfg(feature = "mediapipe")]
    if face_task.exists() {
        match mcvt_tracker::backend::MediaPipeFaceBackend::from_file(face_task) {
            Ok(b) => return Box::new(b),
            Err(e) => eprintln!("MediaPipe init failed ({e})"),
        }
    }
    #[cfg(feature = "onnx")]
    if let Some(p) = model_path {
        match mcvt_tracker::backend::OnnxMoveNetBackend::from_file(Path::new(p)) {
            Ok(b) => return Box::new(b),
            Err(e) => eprintln!("ONNX init failed ({e}), falling back to centroid-probe"),
        }
    }
    #[cfg(not(feature = "onnx"))]
    if model_path.is_some() {
        eprintln!("mcvt-tracker was built without `--features onnx`; using centroid-probe");
    }
    Box::new(CentroidProbeBackend)
}
