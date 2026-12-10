use futures_util::{SinkExt, StreamExt};
use mcvt_server::{router, AppState};
use reqwest::StatusCode;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::net::TcpListener;
use tokio_tungstenite::{connect_async, tungstenite::Message};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(1);

async fn spawn_test_server() -> (u16, PathBuf) {
    let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("mcvt_test_{}_{}", std::process::id(), id));
    tokio::fs::create_dir_all(&tmp).await.unwrap();
    tokio::fs::write(tmp.join("index.html"), "<h1>MCVT</h1>")
        .await
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = AppState::new(tmp.clone(), port).await.unwrap();
    let app = router(state);
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (port, tmp)
}

#[tokio::test]
async fn http_routes_origin_and_background_parity() {
    let (port, root) = spawn_test_server().await;
    let base = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::new();

    // Static / and /overlay
    let r = client.get(format!("{base}/")).send().await.unwrap();
    let st = r.status();
    let body = r.text().await.unwrap();
    assert_eq!(st, StatusCode::OK, "GET / body: {body}");
    assert_eq!(body, "<h1>MCVT</h1>");

    let r = client.get(format!("{base}/overlay")).send().await.unwrap();
    let st = r.status();
    let body = r.text().await.unwrap();
    assert_eq!(st, StatusCode::OK, "GET /overlay body: {body}");

    // /data/* is blocked
    let r = client
        .get(format!("{base}/data/state.json"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);

    // Path traversal blocked (raw TCP so client URL normalization doesn't strip `..`)
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(format!("127.0.0.1:{port}"))
        .await
        .unwrap();
    stream
        .write_all(b"GET /../secret.txt HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let raw_resp = String::from_utf8_lossy(&buf);
    assert!(
        raw_resp.starts_with("HTTP/1.1 403 Forbidden"),
        "got: {raw_resp}"
    );

    // Missing state -> 404
    let r = client
        .get(format!("{base}/api/state"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);

    // PUT /api/background without Origin -> 403
    let r = client
        .put(format!("{base}/api/background"))
        .header("content-type", "image/png")
        .body(vec![1, 2, 3])
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);

    // PUT /api/background with invalid media type -> 415
    let r = client
        .put(format!("{base}/api/background"))
        .header("origin", format!("http://localhost:{port}"))
        .header("content-type", "text/plain")
        .body("bad")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

    // PUT /api/background valid -> 204, then GET -> 200
    let r = client
        .put(format!("{base}/api/background"))
        .header("origin", format!("http://localhost:{port}"))
        .header("content-type", "image/png")
        .body(vec![9, 8, 7, 6])
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);

    let r = client
        .get(format!("{base}/api/background"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers().get("content-type").unwrap(), "image/png");
    assert_eq!(r.bytes().await.unwrap().as_ref(), &[9, 8, 7, 6]);

    // DELETE /api/background -> 204, then GET -> 404
    let r = client
        .delete(format!("{base}/api/background"))
        .header("origin", format!("http://localhost:{port}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);

    let r = client
        .get(format!("{base}/api/background"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);

    let _ = tokio::fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn ws_relay_and_state_persistence_parity() {
    let (port, root) = spawn_test_server().await;
    let ws_url = format!("ws://127.0.0.1:{port}/ws");

    let (mut ctrl_ws, _) = connect_async(&ws_url).await.unwrap();
    ctrl_ws
        .send(Message::Text(
            json!({"type": "hello", "role": "control"})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let msg: Value =
        serde_json::from_str(&ctrl_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(msg, json!({"type": "overlays", "count": 0}));

    let (mut ov_ws, _) = connect_async(&ws_url).await.unwrap();
    ov_ws
        .send(Message::Text(
            json!({"type": "hello", "role": "overlay"})
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let msg: Value =
        serde_json::from_str(&ctrl_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(msg, json!({"type": "overlays", "count": 1}));

    // Control sends state -> persisted & relayed to overlay
    let state_msg = json!({"type": "state", "state": {"settings": {"fps": 60}}});
    ctrl_ws
        .send(Message::Text(state_msg.to_string().into()))
        .await
        .unwrap();
    let relayed: Value =
        serde_json::from_str(&ov_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(relayed, state_msg);

    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    let saved = tokio::fs::read_to_string(root.join("data/state.json"))
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&saved).unwrap(),
        json!({"settings": {"fps": 60}})
    );

    // Control sends pose -> relayed to overlay
    let pose_msg = json!({"type": "pose", "headYaw": 0.25});
    ctrl_ws
        .send(Message::Text(pose_msg.to_string().into()))
        .await
        .unwrap();
    let relayed_pose: Value =
        serde_json::from_str(&ov_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(relayed_pose, pose_msg);

    // Overlay disconnects -> control notified
    drop(ov_ws);
    let msg: Value =
        serde_json::from_str(&ctrl_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(msg, json!({"type": "overlays", "count": 0}));

    // POST /api/trigger broadcasts to control
    let client = reqwest::Client::new();
    let r = client
        .post(format!("http://127.0.0.1:{port}/api/trigger"))
        .json(&json!({"action": "particle", "value": "hearts"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    let trig: Value =
        serde_json::from_str(&ctrl_ws.next().await.unwrap().unwrap().into_text().unwrap()).unwrap();
    assert_eq!(
        trig,
        json!({"type": "trigger", "action": "particle", "value": "hearts"})
    );

    let _ = tokio::fs::remove_dir_all(&root).await;
}
