use futures_util::{SinkExt, StreamExt};
use mcvt_tracker::{
    backend::{CentroidProbeBackend, TrackerBackend},
    camera::{list_cameras, open_camera, CaptureConfig},
    filter::{PoseFilter, TrackingSettings},
};
use nokhwa::pixel_format::RgbFormat;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::watch;
use tokio_tungstenite::{connect_async, tungstenite::Message};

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
        .unwrap_or(60);
    let server_url =
        arg_value(&args, "--server").unwrap_or_else(|| "ws://127.0.0.1:8417/ws".to_string());
    let model_path = arg_value(&args, "--model");

    let cfg = CaptureConfig {
        index: camera_idx,
        width: 640,
        height: 480,
        fps,
    };

    let (tx, mut rx) = watch::channel(String::new());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_cap = Arc::clone(&stop);

    // Dedicated OS thread for zero-throttling camera capture + tracking
    let capture_thread = std::thread::spawn(move || {
        let mut cam = match open_camera(cfg) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{e}");
                return;
            }
        };
        let mut backend: Box<dyn TrackerBackend> = select_backend(model_path.as_deref());
        let mut filter = PoseFilter::new();
        let settings = TrackingSettings::default();
        let start = Instant::now();
        let mut last = start;
        let mut seq = 0i64;

        println!(
            "Camera {} opened ({}x{} @ target {} fps) using backend '{}'",
            cfg.index,
            cam.resolution().width(),
            cam.resolution().height(),
            cfg.fps,
            backend.name()
        );

        while !stop_cap.load(Ordering::Relaxed) {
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

            let raw = backend
                .process_rgb(
                    decoded.as_raw(),
                    decoded.width(),
                    decoded.height(),
                    now_ms / 1000.0,
                )
                .ok()
                .flatten();

            let pose = filter.update(raw, &settings, dt, now_ms, seq);
            if let Ok(json) = serde_json::to_string(pose) {
                let _ = tx.send(json);
            }
        }
    });

    // Publish latest pose to mcvt-server WebSocket
    let ws_task = tokio::spawn(async move {
        loop {
            match connect_async(&server_url).await {
                Ok((ws, _)) => {
                    println!("Connected to {server_url}");
                    let (mut write, mut read) = ws.split();
                    let _ = write
                        .send(Message::Text(r#"{"type":"hello","role":"tracker"}"#.into()))
                        .await;
                    let read_drain =
                        tokio::spawn(async move { while let Some(Ok(_)) = read.next().await {} });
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
    #[cfg(feature = "onnx")]
    if let Some(p) = model_path {
        match mcvt_tracker::backend::OnnxFaceBackend::from_file(std::path::Path::new(p)) {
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
