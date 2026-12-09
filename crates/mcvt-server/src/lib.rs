use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, State,
    },
    http::{header, HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{any, get},
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{
    fs::{self, File},
    io::AsyncWriteExt,
    sync::{mpsc, RwLock},
};
use tokio_util::io::ReaderStream;
use url::Url;

pub const MAX_BACKGROUND_BYTES: usize = 200_000_000;
pub const MAX_WS_PAYLOAD_BYTES: usize = 32_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientRole {
    Unknown,
    Control,
    Overlay,
    Tracker,
}

struct ClientEntry {
    role: ClientRole,
    tx: mpsc::UnboundedSender<String>,
}

pub struct AppState {
    pub root: PathBuf,
    pub data: PathBuf,
    pub port: u16,
    clients: RwLock<HashMap<usize, ClientEntry>>,
    next_id: AtomicUsize,
}

impl AppState {
    pub async fn new(root: PathBuf, port: u16) -> std::io::Result<Arc<Self>> {
        let data = root.join("data");
        fs::create_dir_all(&data).await?;
        Ok(Arc::new(Self {
            root,
            data,
            port,
            clients: RwLock::new(HashMap::new()),
            next_id: AtomicUsize::new(1),
        }))
    }

    fn state_file(&self) -> PathBuf {
        self.data.join("state.json")
    }

    fn bg_file(&self) -> PathBuf {
        self.data.join("background.bin")
    }

    fn bg_meta(&self) -> PathBuf {
        self.data.join("background.json")
    }

    async fn broadcast(&self, msg: &str, except: Option<usize>, role: Option<ClientRole>) {
        let clients = self.clients.read().await;
        for (&id, entry) in clients.iter() {
            if except == Some(id) {
                continue;
            }
            if let Some(r) = role {
                if entry.role != r {
                    continue;
                }
            }
            let _ = entry.tx.send(msg.to_owned());
        }
    }

    async fn overlay_count(&self) -> usize {
        let clients = self.clients.read().await;
        clients
            .values()
            .filter(|c| c.role == ClientRole::Overlay)
            .count()
    }

    async fn announce_overlays(&self) {
        let count = self.overlay_count().await;
        let msg = serde_json::json!({ "type": "overlays", "count": count }).to_string();
        self.broadcast(&msg, None, Some(ClientRole::Control)).await;
    }
}

#[derive(Serialize, Deserialize)]
struct BgMeta {
    #[serde(rename = "type")]
    content_type: String,
    size: usize,
    updated: u64,
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/health", get(api_health))
        .route("/api/defaults", get(api_defaults))
        .route("/api/cameras", get(api_cameras))
        .route("/api/presets", get(api_presets))
        .route("/api/state", any(api_state))
        .route("/api/trigger", any(api_trigger))
        .route(
            "/api/background",
            any(api_background).layer(DefaultBodyLimit::max(MAX_BACKGROUND_BYTES + 1024)),
        )
        .fallback(any(static_handler))
        .with_state(state)
}

pub fn allowed_origin(headers: &HeaderMap, port: u16, require_present: bool) -> bool {
    let Some(raw) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else {
        return !require_present;
    };
    let Ok(u) = Url::parse(raw) else {
        return false;
    };
    let host_ok = matches!(u.host_str(), Some("localhost" | "127.0.0.1"));
    let origin_port = u.port().unwrap_or(80);
    host_ok && origin_port == port
}

fn check_write_origin(method: &Method, headers: &HeaderMap, port: u16) -> Option<Response> {
    if *method != Method::GET && *method != Method::HEAD && !allowed_origin(headers, port, true) {
        return Some(plain_response(StatusCode::FORBIDDEN, "Forbidden"));
    }
    None
}

fn plain_response(status: StatusCode, body: &'static str) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "text/plain"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("wasm") => "application/wasm",
        Some("ttf") => "font/ttf",
        Some("task") => "application/octet-stream",
        _ => "application/octet-stream",
    }
}

async fn serve_file(path: &Path, content_type: &str) -> Response {
    let Ok(meta) = fs::metadata(path).await else {
        return plain_response(StatusCode::NOT_FOUND, "Not found");
    };
    if !meta.is_file() {
        return plain_response(StatusCode::NOT_FOUND, "Not found");
    }
    let Ok(file) = File::open(path).await else {
        return plain_response(StatusCode::NOT_FOUND, "Not found");
    };
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, meta.len())
        .header(header::CACHE_CONTROL, "no-cache")
        .body(body)
        .unwrap_or_else(|_| plain_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal error"))
}

async fn api_defaults() -> Response {
    let body = serde_json::json!({
        "model": mcvt_core::settings::ModelSettings::default(),
        "nametag": mcvt_core::settings::NametagSettings::default(),
    })
    .to_string();
    json_ok(body)
}

async fn api_cameras() -> Response {
    let body =
        serde_json::to_string(mcvt_core::scene::CAMERA_PRESETS).unwrap_or_else(|_| "[]".into());
    json_ok(body)
}

async fn api_presets() -> Response {
    let body =
        serde_json::to_string(mcvt_core::scene::LIGHTING_PRESETS).unwrap_or_else(|_| "[]".into());
    json_ok(body)
}

fn json_ok(body: String) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

async fn api_health(State(state): State<Arc<AppState>>) -> Response {
    let body = serde_json::json!({
        "ok": true,
        "engine": "rust",
        "overlays": state.overlay_count().await,
    })
    .to_string();
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

async fn api_state(
    State(state): State<Arc<AppState>>,
    method: Method,
    headers: HeaderMap,
) -> Response {
    if let Some(resp) = check_write_origin(&method, &headers, state.port) {
        return resp;
    }
    if method != Method::GET {
        return plain_response(StatusCode::METHOD_NOT_ALLOWED, "");
    }
    serve_file(&state.state_file(), "application/json").await
}

async fn api_trigger(
    State(state): State<Arc<AppState>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !allowed_origin(&headers, state.port, false) {
        return plain_response(StatusCode::FORBIDDEN, "Forbidden");
    }
    if method == Method::GET {
        let parsed = Url::parse(&format!("http://x{}", uri)).ok();
        let mut action = String::new();
        let mut value = String::new();
        if let Some(u) = parsed {
            for (k, v) in u.query_pairs() {
                if k == "action" {
                    action = v.into_owned();
                } else if k == "value" {
                    value = v.into_owned();
                }
            }
        }
        if action.is_empty() {
            return plain_response(StatusCode::BAD_REQUEST, "Missing action");
        }
        let msg =
            serde_json::json!({ "type": "trigger", "action": action, "value": value }).to_string();
        state.broadcast(&msg, None, None).await;
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            msg,
        )
            .into_response();
    }
    if method != Method::POST {
        return plain_response(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
    }
    let Ok(mut val) = serde_json::from_slice::<Value>(&body) else {
        return plain_response(StatusCode::BAD_REQUEST, "Invalid JSON");
    };
    let Some(obj) = val.as_object_mut() else {
        return plain_response(StatusCode::BAD_REQUEST, "Expected JSON object");
    };
    obj.insert("type".to_string(), Value::String("trigger".to_string()));
    let msg = Value::Object(obj.clone()).to_string();
    state.broadcast(&msg, None, None).await;
    (
        StatusCode::NO_CONTENT,
        [(header::CACHE_CONTROL, "no-store")],
    )
        .into_response()
}

fn is_valid_media_type(ct: &str) -> bool {
    let Some((kind, sub)) = ct.split_once('/') else {
        return false;
    };
    if !matches!(kind, "image" | "video") || sub.is_empty() {
        return false;
    }
    sub.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'))
}

async fn api_background(
    State(state): State<Arc<AppState>>,
    method: Method,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Some(resp) = check_write_origin(&method, &headers, state.port) {
        return resp;
    }
    match method {
        Method::GET => {
            let Ok(raw) = fs::read_to_string(state.bg_meta()).await else {
                return plain_response(StatusCode::NOT_FOUND, "No background");
            };
            let Ok(meta) = serde_json::from_str::<BgMeta>(&raw) else {
                return plain_response(StatusCode::NOT_FOUND, "No background");
            };
            serve_file(&state.bg_file(), &meta.content_type).await
        }
        Method::PUT => {
            let content_type = headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if !is_valid_media_type(content_type) {
                return plain_response(
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "Only images and videos",
                );
            }
            let tmp = state.data.join("background.bin.tmp");
            let Ok(mut out) = File::create(&tmp).await else {
                return plain_response(StatusCode::INTERNAL_SERVER_ERROR, "Write failed");
            };
            let mut stream = body.into_data_stream();
            let mut size = 0usize;
            while let Some(chunk_res) = stream.next().await {
                let Ok(chunk) = chunk_res else {
                    drop(out);
                    let _ = fs::remove_file(&tmp).await;
                    return plain_response(StatusCode::BAD_REQUEST, "Stream error");
                };
                size = size.saturating_add(chunk.len());
                if size > MAX_BACKGROUND_BYTES {
                    drop(out);
                    let _ = fs::remove_file(&tmp).await;
                    return plain_response(StatusCode::PAYLOAD_TOO_LARGE, "Too large");
                }
                if out.write_all(&chunk).await.is_err() {
                    drop(out);
                    let _ = fs::remove_file(&tmp).await;
                    return plain_response(StatusCode::INTERNAL_SERVER_ERROR, "Write failed");
                }
            }
            if out.flush().await.is_err() {
                drop(out);
                let _ = fs::remove_file(&tmp).await;
                return plain_response(StatusCode::INTERNAL_SERVER_ERROR, "Write failed");
            }
            drop(out);

            if fs::rename(&tmp, state.bg_file()).await.is_err() {
                let _ = fs::remove_file(&tmp).await;
                return plain_response(StatusCode::INTERNAL_SERVER_ERROR, "Rename failed");
            }
            let updated = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let meta = BgMeta {
                content_type: content_type.to_owned(),
                size,
                updated,
            };
            if let Ok(json) = serde_json::to_string(&meta) {
                let _ = fs::write(state.bg_meta(), json).await;
            }
            state
                .broadcast(r#"{"type":"background"}"#, None, None)
                .await;
            (
                StatusCode::NO_CONTENT,
                [(header::CACHE_CONTROL, "no-store")],
            )
                .into_response()
        }
        Method::DELETE => {
            let _ = fs::remove_file(state.bg_file()).await;
            let _ = fs::remove_file(state.bg_meta()).await;
            state
                .broadcast(r#"{"type":"background"}"#, None, None)
                .await;
            (
                StatusCode::NO_CONTENT,
                [(header::CACHE_CONTROL, "no-store")],
            )
                .into_response()
        }
        _ => plain_response(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed"),
    }
}

async fn static_handler(
    State(state): State<Arc<AppState>>,
    method: Method,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    if let Some(resp) = check_write_origin(&method, &headers, state.port) {
        return resp;
    }
    let raw_path = uri.path();
    let decoded = percent_decode(raw_path);
    let url_path = match decoded.as_str() {
        "/" | "/overlay" | "/overlay/" => "/index.html",
        p => p,
    };
    if url_path.starts_with("/data/") {
        return plain_response(StatusCode::NOT_FOUND, "Not found");
    }

    let Some(file_path) = resolve_safe_path(&state.root, url_path) else {
        return plain_response(StatusCode::FORBIDDEN, "Forbidden");
    };
    serve_file(&file_path, mime_for_path(&file_path)).await
}

fn percent_decode(input: &str) -> String {
    let mut out = Vec::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn resolve_safe_path(root: &Path, url_path: &str) -> Option<PathBuf> {
    let rel = url_path.trim_start_matches('/');
    let mut resolved = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(part) => resolved.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if resolved == root {
        return None;
    }
    Some(resolved)
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    if !allowed_origin(&headers, state.port, false) {
        return plain_response(StatusCode::FORBIDDEN, "Forbidden");
    }
    ws.max_message_size(MAX_WS_PAYLOAD_BYTES)
        .on_upgrade(move |socket| handle_ws(socket, state))
}

async fn handle_ws(socket: WebSocket, state: Arc<AppState>) {
    let id = state.next_id.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    {
        let mut clients = state.clients.write().await;
        clients.insert(
            id,
            ClientEntry {
                role: ClientRole::Unknown,
                tx,
            },
        );
    }

    let (mut sender, mut receiver) = socket.split();
    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = receiver.next().await {
        let raw_text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Binary(b) => match String::from_utf8(b.to_vec()) {
                Ok(s) => s,
                Err(_) => continue,
            },
            Message::Close(_) => break,
            _ => continue,
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw_text) else {
            continue;
        };
        let Some(msg_type) = val.get("type").and_then(|v| v.as_str()) else {
            continue;
        };

        match msg_type {
            "hello" => {
                let role = match val.get("role").and_then(|v| v.as_str()) {
                    Some("overlay") => ClientRole::Overlay,
                    Some("tracker") => ClientRole::Tracker,
                    _ => ClientRole::Control,
                };
                {
                    let mut clients = state.clients.write().await;
                    if let Some(entry) = clients.get_mut(&id) {
                        entry.role = role;
                    }
                }
                if role == ClientRole::Tracker {
                    if let Ok(saved) = fs::read_to_string(state.state_file()).await {
                        if let Ok(parsed) = serde_json::from_str::<Value>(&saved) {
                            let init_msg =
                                serde_json::json!({ "type": "state", "state": parsed }).to_string();
                            let clients = state.clients.read().await;
                            if let Some(entry) = clients.get(&id) {
                                let _ = entry.tx.send(init_msg);
                            }
                        }
                    }
                }
                state.announce_overlays().await;
            }
            "state" => {
                let is_control = {
                    let clients = state.clients.read().await;
                    clients
                        .get(&id)
                        .is_some_and(|c| c.role == ClientRole::Control)
                };
                if !is_control {
                    continue;
                }
                let Some(inner_state) = val.get("state") else {
                    continue;
                };
                if inner_state.is_null() {
                    continue;
                }
                if let Ok(json) = serde_json::to_string(inner_state) {
                    let tmp = state.data.join("state.json.tmp");
                    if fs::write(&tmp, json).await.is_ok() {
                        let _ = fs::rename(&tmp, state.state_file()).await;
                    }
                }
                state
                    .broadcast(&raw_text, Some(id), Some(ClientRole::Overlay))
                    .await;
                state
                    .broadcast(&raw_text, Some(id), Some(ClientRole::Tracker))
                    .await;
            }
            "pose" | "camera" | "trigger" | "cameras" => {
                let sender_role = {
                    let clients = state.clients.read().await;
                    clients.get(&id).map(|c| c.role)
                };
                match sender_role {
                    Some(ClientRole::Control) => {
                        state
                            .broadcast(&raw_text, Some(id), Some(ClientRole::Overlay))
                            .await;
                    }
                    Some(ClientRole::Tracker) => {
                        state.broadcast(&raw_text, Some(id), None).await;
                    }
                    _ => {}
                }
            }
            "calibrate" | "tracker_config" => {
                let is_control = {
                    let clients = state.clients.read().await;
                    clients
                        .get(&id)
                        .is_some_and(|c| c.role == ClientRole::Control)
                };
                if is_control {
                    state
                        .broadcast(&raw_text, Some(id), Some(ClientRole::Tracker))
                        .await;
                }
            }
            _ => {}
        }
    }

    let was_overlay = {
        let mut clients = state.clients.write().await;
        clients
            .remove(&id)
            .is_some_and(|c| c.role == ClientRole::Overlay)
    };
    send_task.abort();
    if was_overlay {
        state.announce_overlays().await;
    }
}
