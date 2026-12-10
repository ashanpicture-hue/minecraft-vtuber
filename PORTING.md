# Porting Notes (`PORTING.md`)

## Implemented Crates

### 1. `crates/mcvt-server` (replaces `server.js`)
- **Item correspondence:**
  - `server.js` HTTP static + `/api/state` + `/api/background` + `/ws` relay → [crates/mcvt-server/src/lib.rs](crates/mcvt-server/src/lib.rs) and [crates/mcvt-server/src/main.rs](crates/mcvt-server/src/main.rs).
- **Test correspondence:**
  - `http_routes_origin_and_background_parity` and `ws_relay_and_state_persistence_parity` in [crates/mcvt-server/tests/parity.rs](crates/mcvt-server/tests/parity.rs) verify static routes (`/`, `/overlay`), `/data/*` blocking, path-traversal blocking (`403`), origin checks (`403`), media-type validation (`415`), background upload/fetch/delete (`204`/`200`/`404`), WebSocket role registration (`overlays` count), `state.json` persistence, and `pose` relay.
- **Intended divergences:**
  - Async `tokio` + `axum` streaming instead of Node.js `http` + `ws`.

### 2. `crates/mcvt-tracker` (native cross-platform camera & tracking)
- **Camera capture ([camera.rs](crates/mcvt-tracker/src/camera.rs)):** `nokhwa` (`input-native`) supporting Windows (Media Foundation), macOS (AVFoundation), and Linux (V4L2) on a dedicated OS thread with zero browser occlusion throttling.
- **Pose filtering ([filter.rs](crates/mcvt-tracker/src/filter.rs)):** Ports `PoseFilter` jump-rejection, mirror/wink, and `returnAfter` semantics from `src/tracking.js`, upgraded with a velocity-adaptive `OneEuroFilter` for lower latency and less jitter.
- **Extensible backend ([backend.rs](crates/mcvt-tracker/src/backend.rs)):** `TrackerBackend` trait ready for ONNX Runtime (`ort` with DirectML/CoreML/CPU) face & pose models, shipping with `CentroidProbeBackend` for zero-model smoke testing.
- **WebSocket publisher ([main.rs](crates/mcvt-tracker/src/main.rs)):** Streams `pose` frames to `mcvt-server` (`/ws`) for both the control UI and OBS `/overlay`.

## Cross-Platform Notes
- `server.js` and `src/` remain intact as the frontend/OBS overlay and reference implementation during cut-over.
- `crates/mcvt-core` houses the pure-Rust domain logic (settings, skin parser, expression compositor, greedy-meshed voxel builder, nametag math, particles, presets, emotes) for `mcvt-server` and future native (`wgpu`/WASM) rendering.
- To run on macOS/Linux: `./start.sh` (or `cargo run --release -p mcvt-server`).
- To list cameras natively: `cargo run -p mcvt-tracker -- --list-cameras`.
