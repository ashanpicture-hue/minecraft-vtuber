use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use mcvt_tracker::{
    arms::{ArmFilter, ArmSettings, PoseLandmark},
    backend::{CentroidProbeBackend, TrackerBackend},
    camera::{list_cameras, open_camera, CaptureConfig},
    filter::{NeutralPose, PoseFilter, TrackingSettings},
};
use nokhwa::pixel_format::RgbFormat;
use parking_lot::Mutex;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{error, info, warn};

#[derive(Parser, Debug)]
#[command(name = "mcvt-tracker", about = "Native Rust webcam & pose tracker")]
struct Cli {
    /// List available cameras and exit
    #[arg(long)]
    list_cameras: bool,
    /// Camera index to open
    #[arg(long, default_value_t = 0)]
    camera: u32,
    /// Target capture frame rate
    #[arg(long, default_value_t = 30)]
    fps: u32,
    /// WebSocket URL of mcvt-server
    #[arg(long, default_value = "ws://127.0.0.1:8417/ws")]
    server: String,
    /// Optional path to an ONNX MoveNet model
    #[arg(long)]
    model: Option<PathBuf>,
}

struct LiveConfig {
    tracking: TrackingSettings,
    arms: ArmSettings,
    camera_idx: u32,
    switch_camera: bool,
}

struct CapturedFrame {
    rgb: Vec<u8>,
    width: u32,
    height: u32,
}

fn apply_state_json(cfg: &mut LiveConfig, state: &Value) {
    if let Some(tr) = state.get("tracking") {
        if let Ok(parsed) = serde_json::from_value::<TrackingSettings>(tr.clone()) {
            let neutral = cfg.tracking.neutral;
            cfg.tracking = parsed;
            cfg.tracking.neutral = neutral;
            cfg.arms.mirror = cfg.tracking.mirror;
        }
    }
    if let Some(a) = state.get("arms") {
        if let Ok(mut parsed) = serde_json::from_value::<ArmSettings>(a.clone()) {
            parsed.mirror = cfg.tracking.mirror;
            if let Some(elbows) = state
                .get("model")
                .and_then(|m| m.get("elbows"))
                .and_then(|v| v.as_bool())
            {
                parsed.elbows = elbows;
            }
            cfg.arms = parsed;
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "mcvt_tracker=info".into()),
        )
        .init();

    let cli = Cli::parse();
    if cli.list_cameras {
        let cams = list_cameras().map_err(|e| anyhow::anyhow!(e))?;
        if cams.is_empty() {
            println!("No cameras found.");
        } else {
            for c in cams {
                println!("[{}] {} ({})", c.index, c.name, c.description);
            }
        }
        return Ok(());
    }

    let model_path = cli.model.or_else(|| {
        let p = PathBuf::from("models/movenet_lightning.onnx");
        p.exists().then_some(p)
    });

    let live_cfg = Arc::new(Mutex::new(LiveConfig {
        tracking: TrackingSettings::default(),
        arms: ArmSettings {
            min_visibility: 0.20,
            smoothing: 0.70,
            ..Default::default()
        },
        camera_idx: cli.camera,
        switch_camera: false,
    }));

    let (tx, mut rx) = watch::channel(String::new());
    let stop = Arc::new(AtomicBool::new(false));
    let cal_req = Arc::new(AtomicBool::new(false));

    // 1-slot "latest frame wins" channel between capture and inference
    let (frame_tx, frame_rx) = flume::bounded::<CapturedFrame>(1);
    let frame_rx_drop = frame_rx.clone();

    let stop_cap = Arc::clone(&stop);
    let cfg_cap = Arc::clone(&live_cfg);
    let cap_fps = cli.fps;
    let initial_cam = cli.camera;
    let capture_thread = std::thread::spawn(move || {
        let mut cur_cam_idx = initial_cam;
        // Keep retrying instead of exiting: the camera is often still held by the
        // browser tab ("Start webcam") or another app (Discord, Zoom, OBS).
        let mut warned = false;
        let mut cam = loop {
            if stop_cap.load(Ordering::Relaxed) {
                return;
            }
            match open_camera(CaptureConfig {
                index: cur_cam_idx,
                width: 640,
                height: 480,
                fps: cap_fps,
            }) {
                Ok(c) => break c,
                Err(e) => {
                    if !warned {
                        warn!(
                            "Could not open camera {cur_cam_idx}: {e}. Stop the browser webcam or close the other app. Retrying every 2s..."
                        );
                        warned = true;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        };
        info!(
            "Camera {} opened ({}x{} @ target {} fps)",
            cur_cam_idx,
            cam.resolution().width(),
            cam.resolution().height(),
            cap_fps
        );

        while !stop_cap.load(Ordering::Relaxed) {
            let (want_switch, next_idx) = {
                let mut g = cfg_cap.lock();
                let sw = g.switch_camera;
                g.switch_camera = false;
                (sw, g.camera_idx)
            };
            if want_switch && next_idx != cur_cam_idx {
                drop(cam);
                match open_camera(CaptureConfig {
                    index: next_idx,
                    width: 640,
                    height: 480,
                    fps: cap_fps,
                }) {
                    Ok(new_cam) => {
                        cur_cam_idx = next_idx;
                        cam = new_cam;
                        info!("Switched to camera {cur_cam_idx}");
                    }
                    Err(e) => {
                        warn!(
                            "Failed to switch to camera {next_idx}: {e}; staying on {cur_cam_idx}"
                        );
                        match open_camera(CaptureConfig {
                            index: cur_cam_idx,
                            width: 640,
                            height: 480,
                            fps: cap_fps,
                        }) {
                            Ok(old_cam) => cam = old_cam,
                            Err(e) => {
                                error!("Could not reopen camera {cur_cam_idx}: {e}");
                                return;
                            }
                        }
                    }
                }
            }
            let Ok(frame) = cam.frame() else {
                continue;
            };
            let Ok(decoded) = frame.decode_image::<RgbFormat>() else {
                continue;
            };
            let pkt = CapturedFrame {
                width: decoded.width(),
                height: decoded.height(),
                rgb: decoded.into_raw(),
            };
            if let Err(flume::TrySendError::Full(latest)) = frame_tx.try_send(pkt) {
                let _ = frame_rx_drop.try_recv();
                let _ = frame_tx.try_send(latest);
            }
        }
    });

    let stop_inf = Arc::clone(&stop);
    let cal_inf = Arc::clone(&cal_req);
    let cfg_inf = Arc::clone(&live_cfg);
    let inference_thread = std::thread::spawn(move || {
        let mut backend: Box<dyn TrackerBackend> = select_backend(model_path.as_deref());
        info!("Tracker backend '{}' ready", backend.name());
        let mut filter = PoseFilter::new();
        let mut arm_filter = ArmFilter::new();
        let mut world_lms: Vec<PoseLandmark> = Vec::with_capacity(23);
        let start = Instant::now();
        let mut last = start;
        let mut seq = 0i64;
        let mut cal_samples = 0u32;
        let mut cal_acc = [0.0f64; 4];

        while !stop_inf.load(Ordering::Relaxed) {
            let Ok(pkt) = frame_rx.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            if pkt.width == 0 || pkt.height == 0 {
                continue;
            }
            let now = Instant::now();
            let dt = (now - last).as_secs_f64().clamp(1e-4, 0.25);
            last = now;
            let now_ms = now.duration_since(start).as_secs_f64() * 1000.0;
            seq += 1;

            let out = match backend.process_rgb(&pkt.rgb, pkt.width, pkt.height, now_ms / 1000.0) {
                Ok(o) => o,
                Err(e) => {
                    if seq % 120 == 1 {
                        warn!("Tracker backend error: {e}");
                    }
                    continue;
                }
            };

            if cal_inf.swap(false, Ordering::Relaxed) {
                if let Some(raw) = filter.last_good_raw().or(out.face) {
                    let mut g = cfg_inf.lock();
                    g.tracking.neutral = NeutralPose {
                        yaw: raw.yaw,
                        pitch: raw.pitch,
                        roll: raw.roll,
                        x: raw.x,
                    };
                    info!("Calibrated neutral pose");
                }
            } else if cal_samples < 15 {
                if let Some(raw) = out.face {
                    cal_acc[0] += raw.yaw;
                    cal_acc[1] += raw.pitch;
                    cal_acc[2] += raw.roll;
                    cal_acc[3] += raw.x;
                    cal_samples += 1;
                    if cal_samples == 15 {
                        let mut g = cfg_inf.lock();
                        g.tracking.neutral = NeutralPose {
                            yaw: cal_acc[0] / 15.0,
                            pitch: cal_acc[1] / 15.0,
                            roll: cal_acc[2] / 15.0,
                            x: cal_acc[3] / 15.0,
                        };
                        info!("Auto-calibrated neutral pose");
                    }
                }
            }

            let (tr_settings, arm_settings) = {
                let g = cfg_inf.lock();
                (g.tracking.clone(), g.arms.clone())
            };

            let aspect = pkt.width as f32 / pkt.height.max(1) as f32;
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

    let server_url = cli.server;
    let cfg_ws = Arc::clone(&live_cfg);
    let cal_ws = Arc::clone(&cal_req);
    let stop_ws = Arc::clone(&stop);
    let ws_task = tokio::spawn(async move {
        while !stop_ws.load(Ordering::Relaxed) {
            match connect_async(&server_url).await {
                Ok((ws, _)) => {
                    info!("Connected to {server_url}");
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
                    let cal_in = Arc::clone(&cal_ws);
                    let cfg_in = Arc::clone(&cfg_ws);
                    let read_drain = tokio::spawn(async move {
                        while let Some(Ok(msg)) = read.next().await {
                            if let Message::Text(t) = msg {
                                let Ok(val) = serde_json::from_str::<Value>(&t) else {
                                    continue;
                                };
                                match val.get("type").and_then(|v| v.as_str()) {
                                    Some("calibrate") => cal_in.store(true, Ordering::Relaxed),
                                    Some("state") => {
                                        if let Some(st) = val.get("state") {
                                            let inner = st.get("settings").unwrap_or(st);
                                            let mut g = cfg_in.lock();
                                            apply_state_json(&mut g, inner);
                                        }
                                    }
                                    Some("tracker_config") => {
                                        if let Some(idx) = val
                                            .get("camera")
                                            .and_then(|v| v.as_u64())
                                            .map(|n| n as u32)
                                        {
                                            let mut g = cfg_in.lock();
                                            g.camera_idx = idx;
                                            g.switch_camera = true;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    });
                    while !stop_ws.load(Ordering::Relaxed) && rx.changed().await.is_ok() {
                        let msg = rx.borrow().clone();
                        if !msg.is_empty() && write.send(Message::Text(msg.into())).await.is_err() {
                            break;
                        }
                    }
                    let _ = write.send(Message::Close(None)).await;
                    read_drain.abort();
                }
                Err(e) => {
                    warn!("WebSocket connect failed ({e}), retrying in 1.5s...");
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                }
            }
        }
    });

    let _ = tokio::signal::ctrl_c().await;
    stop.store(true, Ordering::Relaxed);
    let _ = capture_thread.join();
    let _ = inference_thread.join();
    ws_task.abort();
    Ok(())
}

fn select_backend(model_path: Option<&std::path::Path>) -> Box<dyn TrackerBackend> {
    let face_task = std::path::Path::new("models/face_landmarker.task");
    #[cfg(all(feature = "mediapipe", feature = "onnx"))]
    if face_task.exists() {
        if let Some(p) = model_path {
            match mcvt_tracker::backend::HybridMediaPipeMoveNetBackend::from_files(face_task, p) {
                Ok(b) => return Box::new(b),
                Err(e) => warn!("Hybrid MediaPipe+MoveNet init failed ({e})"),
            }
        }
    }
    #[cfg(feature = "mediapipe")]
    if face_task.exists() {
        match mcvt_tracker::backend::MediaPipeFaceBackend::from_file(face_task) {
            Ok(b) => return Box::new(b),
            Err(e) => warn!("MediaPipe init failed ({e})"),
        }
    }
    #[cfg(feature = "onnx")]
    if let Some(p) = model_path {
        match mcvt_tracker::backend::OnnxMoveNetBackend::from_file(p) {
            Ok(b) => return Box::new(b),
            Err(e) => warn!("ONNX init failed ({e}), falling back to centroid-probe"),
        }
    }
    #[cfg(not(feature = "onnx"))]
    if model_path.is_some() {
        warn!("mcvt-tracker was built without `--features onnx`; using centroid-probe");
    }
    Box::new(CentroidProbeBackend)
}
