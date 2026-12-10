use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, Request, State,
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
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    fs::{self, File},
    io::AsyncWriteExt,
    sync::{mpsc, watch, RwLock},
};
use tokio_util::io::ReaderStream;
use tower::ServiceExt;
use tower_http::{services::ServeDir, trace::TraceLayer};
use url::Url;

pub const MAX_BACKGROUND_BYTES: usize = 200_000_000;
pub const MAX_WS_PAYLOAD_BYTES: usize = 32_000_000;
const WS_QUEUE_CAPACITY: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientRole {
    Unknown,
    Control,
    Overlay,
    Tracker,
}

struct ClientEntry {
    role: ClientRole,
    tx: mpsc::Sender<Arc<str>>,
}

pub struct AppState {
    pub root: PathBuf,
    pub data: PathBuf,
    pub port: u16,
    clients: RwLock<HashMap<usize, ClientEntry>>,
    next_id: AtomicUsize,
    state_tx: watch::Sender<Option<String>>,
}

impl AppState {
    pub async fn new(root: PathBuf, port: u16) -> std::io::Result<Arc<Self>> {
        let data = root.join("data");
        fs::create_dir_all(&data).await?;
        let (state_tx, mut state_rx) = watch::channel::<Option<String>>(None);
        let state_file = data.join("state.json");
        let tmp_file = data.join("state.json.tmp");

        // Debounced background state writer (at most once per 500 ms).
        tokio::spawn(async move {
            while state_rx.changed().await.is_ok() {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let latest = state_rx.borrow_and_update().clone();
                if let Some(json) = latest {
                    if fs::write(&tmp_file, json).await.is_ok() {
                        let _ = fs::rename(&tmp_file, &state_file).await;
                    }
                }
            }
        });

        Ok(Arc::new(Self {
            root,
            data,
            port,
            clients: RwLock::new(HashMap::new()),
            next_id: AtomicUsize::new(1),
            state_tx,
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

    async fn broadcast(&self, msg: Arc<str>, except: Option<usize>, role: Option<ClientRole>) {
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
            let _ = entry.tx.try_send(Arc::clone(&msg));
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
        let msg: Arc<str> = serde_json::json!({ "type": "overlays", "count": count })
            .to_string()
            .into();
        self.broadcast(msg, None, Some(ClientRole::Control)).await;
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
    let serve_dir = ServeDir::new(&state.root);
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
        .fallback(any(move |state, method, headers, uri| {
            static_handler(state, method, headers, uri, serve_dir.clone())
        }))
        .layer(TraceLayer::new_for_http())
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

async fn serve_raw_file(path: &Path, content_type: &str) -> Response {
    let Ok(meta) = fs::metadata(path).await else {
        return plain_response(StatusCode::NOT_FOUND, "Not found");
    };
    if !meta.is_file() {
        return plain_response(StatusCode::NOT_FOUND, "Not found");
    }
    let Ok(file) = File::open(path).await else {
        return plain_response(StatusCode::NOT_FOUND, "Not found");
    };
    let body = Body::from_stream(ReaderStream::new(file));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, meta.len())
        .header(header::CACHE_CONTROL, "no-cache")
        .body(body)
        .unwrap_or_else(|_| plain_response(StatusCode::INTERNAL_SERVER_ERROR, "Internal error"))
}

async fn api_defaults() -> Response {
    json_ok(
        serde_json::json!({
            "model": mcvt_core::settings::ModelSettings::default(),
            "nametag": mcvt_core::settings::NametagSettings::default(),
        })
        .to_string(),
    )
}

async fn api_cameras() -> Response {
    json_ok(serde_json::to_string(mcvt_core::scene::CAMERA_PRESETS).unwrap_or_else(|_| "[]".into()))
}

async fn api_presets() -> Response {
    json_ok(
        serde_json::to_string(mcvt_core::scene::LIGHTING_PRESETS).unwrap_or_else(|_| "[]".into()),
    )
}

async fn api_health(State(state): State<Arc<AppState>>) -> Response {
    json_ok(
        serde_json::json!({
            "ok": true,
            "engine": "rust",
            "overlays": state.overlay_count().await,
        })
        .to_string(),
    )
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
    serve_raw_file(&state.state_file(), "application/json").await
}

async fn api_trigger(
    State(state): State<Arc<AppState>>,
    method: Method,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if !allowed_origin(&headers, state.port, false) {
        return plain_response(StatusCode::FORBIDDEN, "Forbidden");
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
    let msg: Arc<str> = val.to_string().into();
    state.broadcast(msg, None, None).await;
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
            serve_raw_file(&state.bg_file(), &meta.content_type).await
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
                let meta_tmp = state.data.join("background.json.tmp");
                if fs::write(&meta_tmp, json).await.is_ok() {
                    let _ = fs::rename(&meta_tmp, state.bg_meta()).await;
                }
            }
            state
                .broadcast(Arc::from(r#"{"type":"background"}"#), None, None)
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
                .broadcast(Arc::from(r#"{"type":"background"}"#), None, None)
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
    serve_dir: ServeDir,
) -> Response {
    if let Some(resp) = check_write_origin(&method, &headers, state.port) {
        return resp;
    }
    let path = uri.path();
    if path.starts_with("/data/") || path.contains("..") {
        return plain_response(
            if path.contains("..") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::NOT_FOUND
            },
            if path.contains("..") {
                "Forbidden"
            } else {
                "Not found"
            },
        );
    }
    let target_uri: Uri = match path {
        "/" | "/overlay" | "/overlay/" => "/index.html".parse().unwrap_or(uri),
        _ => uri,
    };
    let req = Request::builder()
        .method(method)
        .uri(target_uri)
        .body(Body::empty())
        .unwrap_or_else(|_| Request::new(Body::empty()));
    match serve_dir.oneshot(req).await {
        Ok(resp) => resp.into_response(),
        Err(_) => plain_response(StatusCode::INTERNAL_SERVER_ERROR, "Static serve error"),
    }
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
    let (tx, mut rx) = mpsc::channel::<Arc<str>>(WS_QUEUE_CAPACITY);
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
            if sender
                .send(Message::Text(msg.as_ref().into()))
                .await
                .is_err()
            {
                break;
            }
        }
    });

    let mut role = ClientRole::Unknown;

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
                role = match val.get("role").and_then(|v| v.as_str()) {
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
                            let init_msg: Arc<str> =
                                serde_json::json!({ "type": "state", "state": parsed })
                                    .to_string()
                                    .into();
                            let clients = state.clients.read().await;
                            if let Some(entry) = clients.get(&id) {
                                let _ = entry.tx.try_send(init_msg);
                            }
                        }
                    }
                }
                state.announce_overlays().await;
            }
            "state" => {
                if role != ClientRole::Control {
                    continue;
                }
                let Some(inner_state) = val.get("state") else {
                    continue;
                };
                if inner_state.is_null() {
                    continue;
                }
                if let Ok(json) = serde_json::to_string(inner_state) {
                    let _ = state.state_tx.send(Some(json));
                }
                let shared: Arc<str> = raw_text.into();
                state
                    .broadcast(Arc::clone(&shared), Some(id), Some(ClientRole::Overlay))
                    .await;
                state
                    .broadcast(shared, Some(id), Some(ClientRole::Tracker))
                    .await;
            }
            "pose" | "camera" | "trigger" | "cameras" => {
                let shared: Arc<str> = raw_text.into();
                match role {
                    ClientRole::Control => {
                        state
                            .broadcast(shared, Some(id), Some(ClientRole::Overlay))
                            .await;
                    }
                    ClientRole::Tracker => {
                        // Only the control page consumes native tracker output. It merges
                        // mouth/emotes/expressions and forwards the final pose to overlays.
                        // Relaying here too made overlays flicker between two sources.
                        state
                            .broadcast(shared, Some(id), Some(ClientRole::Control))
                            .await;
                    }
                    _ => {}
                }
            }
            "calibrate" | "tracker_config" if role == ClientRole::Control => {
                state
                    .broadcast(raw_text.into(), Some(id), Some(ClientRole::Tracker))
                    .await;
            }
            _ => {}
        }
    }

    {
        let mut clients = state.clients.write().await;
        clients.remove(&id);
    }
    send_task.abort();
    if role == ClientRole::Overlay {
        state.announce_overlays().await;
    }
}
