# Parity Contract — `minecraft-vtuber` Rust Port

## End State
**End State A (Replacement):** Standalone cross-platform Rust binaries (`mcvt-server`, plus `mcvt-tracker` in Phase 2) that run natively on **Windows, macOS (Apple Silicon & Intel), and Linux** without requiring Node.js.

## Phase 1: `mcvt-server` (replaces `server.js`)

### Unit of Parity
HTTP request/response and WebSocket JSON message relay on `127.0.0.1:${PORT}` (default `8417`).

### Observable Contract (Non-Negotiable)
1. **Static & SPA Routes**
   - `GET /`, `GET /overlay`, `GET /overlay/` → `index.html` (`text/html; charset=utf-8`).
   - `GET /data/*` → `404 Not found`.
   - Path traversal outside `ROOT` → `403 Forbidden`.
   - MIME types: `.html`, `.js`, `.mjs`, `.css`, `.json`, `.png`, `.svg`, `.wasm`, `.task`, `.map`, fallback `application/octet-stream`.
2. **Origin Enforcement**
   - Non-`GET`/`HEAD` HTTP requests require `Origin` header with `localhost` or `127.0.0.1` and matching `PORT` (defaulting to `80` if omitted in URL), else `403 Forbidden`.
   - WebSocket `/ws` allows missing `Origin` (OBS Browser Source), or validates `Origin` against `localhost`/`127.0.0.1` and `PORT`.
3. **REST API**
   - `GET /api/state` → `data/state.json` (`404` if absent); non-`GET` → `405`.
   - `GET /api/background` → `data/background.bin` with `Content-Type` from `data/background.json` (`404` if absent).
   - `PUT /api/background` → validates `Content-Type` `^(image|video)/[\w.+-]+$` (`415` otherwise), enforces `200_000_000` byte max (`413` otherwise), atomically saves `background.bin` + `background.json`, broadcasts `{"type":"background"}` on `/ws`, returns `204`.
   - `DELETE /api/background` → deletes `background.bin` + `background.json`, broadcasts `{"type":"background"}`, returns `204`.
4. **WebSocket `/ws`**
   - Max payload 32 MB.
   - `hello` (`role: "overlay" | "control"`) → updates role and broadcasts `{"type":"overlays","count":N}` to all `control` clients.
   - `state` (from `control` with `state` field) → atomically writes `data/state.json` and relays raw JSON to `overlay` clients.
   - `pose` / `camera` (from `control`) → relays raw JSON to `overlay` clients.
   - Disconnect of `overlay` → broadcasts updated `{"type":"overlays","count":N}` to `control` clients.

### Acceptable Differences
- Startup log formatting / minor error body text when status codes match.
- Async file write scheduling (atomic rename preserved).

## Phase 2: `mcvt-tracker` (replaces browser MediaPipe WASM in `src/tracking.js`)
- Native cross-platform webcam capture (`nokhwa`: Windows Media Foundation, macOS AVFoundation, Linux V4L2).
- Native inference (`ort` / ONNX Runtime with DirectML/CoreML/CPU) + `OneEuroFilter` / `PoseFilter` smoothing.
- Streams `pose` JSON over `/ws` with `control` role so existing Three.js frontend & OBS `/overlay` work seamlessly.
