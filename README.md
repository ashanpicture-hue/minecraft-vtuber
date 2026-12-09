# Minecraft VTuber Studio

**Turn any Minecraft skin into a real-time 3D voxel VTuber avatar** with webcam face & arm tracking, transparent **OBS Browser Source** overlay, **Elgato Stream Deck HTTP/WebSocket API**, **custom pose recording**, **custom 3D held props** (coffee mug, smartphone, `.glb`/`.obj`/`.json`), and a **native Rust tracking & server engine**.

[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-blue)]()
[![OBS Compatible](https://img.shields.io/badge/OBS-Browser%20Source%20Overlay-302E31)]()
[![Stream Deck](https://img.shields.io/badge/Stream%20Deck-HTTP%20%26%20WebSocket%20API-00A8E8)]()
[![Rust Engine](https://img.shields.io/badge/Rust-mcvt--server%20%26%20mcvt--tracker-orange)]()
[![100% Offline](https://img.shields.io/badge/privacy-100%25%20Local%20%26%20Offline-green)]()

---

## Why This Minecraft VTuber Engine?

Most Minecraft creators either settle for static 2D PNGtubers or spend hours rigging complex VRM models in Blender/Unity. **Minecraft VTuber Studio** lets you drop in any `64×64`, `64×32`, or HD Minecraft skin PNG (or fetch by username) and start streaming in under a minute—with features built specifically for **Let's Play YouTubers and Twitch/Kick streamers**:

| Feature | 2D PNGtuber | Standard 3D MC VTuber | **This Studio** |
|---|---|---|---|
| **Webcam Face, Eye, Blink & Arm Tracking** | Audio only | Yes | **Yes (MediaPipe + Rust OneEuroFilter)** |
| **OBS Transparent Browser Source** | Window capture | Yes | **Yes (`/overlay` live WebSocket sync)** |
| **Stream Deck / Touch Portal API (No Alt-Tab)** | Keyboard macro | No | **Yes (`GET/POST /api/trigger`)** |
| **Custom Pose Recorder & Hotkeys** | No | No | **Yes (record clips & bind hotkeys)** |
| **3D Props & Emotes (Coffee Mug, Phone, GLB/OBJ)** | No | Basic | **Yes (Coffee Sip, Wave, Custom `.glb`/`.obj`/`.json`)** |
| **3D Nametag & Voxel Particles (Hearts/Damage)** | No | No | **Yes (Monocraft font + 3D particles)** |
| **Native Rust Server & Anti-Throttle Tracker** | No | No | **Yes (`crates/mcvt-server`, `mcvt-tracker`)** |

---

## Preview

<img width="92" height="80" alt="Minecraft VTuber Neutral" src="https://github.com/user-attachments/assets/fd60c484-dc3f-41b7-8514-1bd04814c425" /> <img width="120" height="80" alt="Minecraft VTuber Talking" src="https://github.com/user-attachments/assets/eafa9cbd-6fe8-44a0-8ac4-7f2d9d412561" /> <img width="60" height="80" alt="Minecraft VTuber Side" src="https://github.com/user-attachments/assets/b40a3961-f3f7-4953-ab58-ebafadf1cfad" /> <img width="120" height="80" alt="Minecraft VTuber Expression" src="https://github.com/user-attachments/assets/14dfa413-58ae-456d-98e7-da8efba872e" /> <img width="120" height="80" alt="Minecraft VTuber Arms" src="https://github.com/user-attachments/assets/0592ae00-1aea-41c3-95f1-8f397b822f93" />

<img width="2529" height="1350" alt="Minecraft VTuber Studio Interface" src="https://github.com/user-attachments/assets/a177f481-4ecb-45d1-bc90-542a954ee5c8" />

---

## Key Features

### 1. Stream Deck & Zero-Focus Hotkey API
Minecraft in exclusive fullscreen often blocks or steals focus from normal keyboard hotkeys. Use the built-in local HTTP API (`http://localhost:8417/api/trigger`) with **Elgato Stream Deck** ("System → Website → Access in background"), **Touch Portal**, **Bitfocus Companion**, or **Twitch chat bots**:
- Trigger **Emotes** (`coffee_sip`, `wave`, `phone_check`, or custom emotes)
- Trigger **Recorded Poses** (`pose`)
- Switch **Expressions** (`none`, `happy`, `angry`, `surprised`, `sunglasses`)
- Equip **3D Held Props** (`coffee`, `phone`, `sword`, `pickaxe`, `mic`, `torch`, `custom`)
- Burst **3D Particles** (`hearts`, `notes`, `redstone`, `damage`)
- Switch **Lighting Presets** (`studio`, `nether`, `end`, `daylight`, `torchlight`)

See the full [Stream Deck & API Guide](docs/STREAM-DECK.md).

### 2. Custom Pose Recorder & Hotkeys
Record your own signature moves directly from your webcam (e.g., sipping coffee, waving, saluting, leaning in) and replay them anytime with a single hotkey or Stream Deck button:
- **Record**: Click **Record Pose** in the *Poses, Props & Emotes* panel to capture live head & arm motion (up to 10 seconds) or snapshot a static pose.
- **Bind Hotkey**: Assign a keyboard shortcut (e.g. `F1`–`F8`, `8`, `9`) or copy the Stream Deck trigger URL.
- **Smooth Blending**: Recorded poses blend smoothly into and out of live tracking and sync in real time to your **OBS Browser Source** overlay.

### 3. Custom 3D Props & Emotes (Coffee Mug, Phone, `.glb` / `.obj` / `.json`)
- **Built-in Let's Play Props**: Coffee Mug (`coffee`), Smartphone (`phone`), Diamond Sword (`sword`), Diamond Pickaxe (`pickaxe`), Streamer Mic (`mic`), and Torch (`torch`).
- **Import Your Own 3D Models**: Upload `.glb`, `.gltf`, `.obj`, or voxel `.json` prop files to hold in your avatar's hand—auto-scaled and oriented to the hand pivot.
- **Built-in Emotes**:
  - **Sip Coffee (`8`)**: Equips the Coffee Mug, raises your arm to sip, switches to a relaxed/happy expression, and restores your previous state afterward.
  - **Wave (`9`)**: Raises your right arm and waves with a happy expression.
  - **Check Phone**: Equips the Smartphone and tilts your head down to check it.

### 4. Webcam Face, Arm & Lip-Sync Tracking
- **Any Minecraft Skin**: `64×64`, legacy `64×32`, and HD skins. Slim (Alex) arms are detected automatically. Fetch any skin by Minecraft username or drag-and-drop a PNG.
- **Dual Lip-Sync**: Drive the mouth using your microphone, webcam mouth openness, **either**, or **must agree** (prevents mechanical keyboards or background noise from opening your mouth).
- **Pixel Expression Editor**: Paint custom 8×8 faces for **Normal**, **Eyes Closed**, **Talking**, and **Loud**.
- **Bendable Elbows & Hand Twist**: Natural arm tracking with configurable elbow joint row and smooth idle return when arms leave the frame.
- **3D Nametag & Cape**: Optional Minecraft-style floating nametag (using the [Monocraft](https://github.com/IdreesInc/Monocraft) font) and dynamic back cape.

### 5. Native Rust Engine (`crates/`)
For creators who want maximum performance and zero browser background-throttling:
- `crates/mcvt-server`: High-speed `tokio` + `axum` static, API, and WebSocket relay server.
- `crates/mcvt-tracker`: Native cross-platform camera capture (`nokhwa` on Windows/macOS/Linux) with velocity-adaptive `OneEuroFilter` smoothing.
- `crates/mcvt-core`: Shared Rust skin, voxel, nametag, particle, and scene math.

---

## Installation & Quick Start

### Requirements
- **[Node.js](https://nodejs.org/) 18+** (LTS recommended)
- **Google Chrome** or **Microsoft Edge**
- **Webcam** (and optional **microphone** for mic lip-sync)
- *(Optional)* **Rust toolchain** if running the native `mcvt-server` / `mcvt-tracker` crates

### Setup Steps
1. **Clone or download the repository:**
   ```bash
   git clone https://github.com/ashanpicture-hue/minecraft-vtuber.git
   cd minecraft-vtuber
   ```
2. **Install dependencies:**
   ```bash
   npm install
   ```
   *(On Windows, double-clicking `start.bat` runs `npm install` automatically.)*
3. **Optional — Download tracking models for 100% offline use:**
   ```bash
   mkdir models
   curl -L -o models/face_landmarker.task https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task
   curl -L -o models/pose_landmarker_lite.task https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_lite/float16/1/pose_landmarker_lite.task
   curl -L -o models/pose_landmarker_full.task https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_full/float16/1/pose_landmarker_full.task
   ```
   *(On Windows PowerShell, use `curl.exe` instead of `curl`.)*

### Running the Studio
- **Windows:** Double-click **`start.bat`**. It launches the server and opens Chrome/Edge with background throttling disabled so tracking stays smooth behind fullscreen Minecraft.
- **macOS / Linux:** Run `./start.sh` or `npm start`, then open `http://localhost:8417`.
- **Rust Native Server (Optional):**
  ```bash
  cargo run --release -p mcvt-server
  ```

---

## Streaming with OBS Studio

### Method 1: OBS Browser Source (Recommended — Transparent Background)
1. Start the studio and open the control page (`http://localhost:8417`). Start your webcam and mic.
2. In OBS Studio: **Sources → + → Browser**.
   - **URL:** `http://localhost:8417/overlay`
   - **Width / Height:** `1920` × `1080` (or your preferred canvas size)
   - Leave **Shutdown source when not visible** and **Refresh browser when scene becomes active** unchecked.
3. The studio's *OBS* indicator will show **1 connected ✔**. All skin edits, props, emotes, recorded poses, particles, and camera angles sync live.

### Method 2: Window Capture / Green Screen (Discord, Zoom, Teams)
Set the background to **Green screen**, press **H** to hide all UI, and capture the window in OBS (with a Chroma Key filter) or route it via **OBS Virtual Camera** for Discord/Zoom.

---

## Keyboard Shortcuts

| Key | Action |
|---|---|
| **C** | Calibrate neutral head pose |
| **H** | Hide / show all studio UI |
| **R** | Reset camera to upper-body view |
| **0 – 4** | Switch expression (`Normal`, `Happy`, `Angry`, `Surprised`, `Sunglasses`) |
| **5 – 7** | Trigger voxel particles (`Hearts`, `Notes`, `Damage`) |
| **8 / 9** | Play built-in emotes (`Sip Coffee`, `Wave`) |
| **Custom** | User-bound hotkeys for your recorded poses & emotes |

---

## Troubleshooting & FAQ

- **Fullscreen Minecraft stops or slows down webcam tracking:**
  Windows throttles hidden browser tabs. Always launch via `start.bat` on Windows (which disables occlusion throttling), or run the game in Borderless Windowed mode.
- **Stream Deck hotkeys don't work when Minecraft is focused:**
  Don't use keyboard-macro hotkeys—use Stream Deck's **System → Website** action with **Access in background** pointing to `http://localhost:8417/api/trigger?action=emote&value=coffee_sip`. See [docs/STREAM-DECK.md](docs/STREAM-DECK.md).
- **Webcam is black or won't start:**
  Another app (OBS, Discord, Zoom) may be holding the camera exclusively. Let this studio hold the webcam and add the `/overlay` Browser Source in OBS instead.
- **`EADDRINUSE` error on startup:**
  Another instance is already running on port `8417`. Close it, or run on another port: `PORT=9000 npm start` (macOS/Linux) or `set PORT=9000 && npm start` (Windows CMD).

---

## Project Structure

- `server.js` / `crates/mcvt-server`: Local HTTP + WebSocket relay (`/api/state`, `/api/background`, `/api/trigger`, `/api/status`, `/ws`)
- `src/main.js`: Main studio loop, input/hotkeys, OBS sync, and trigger handler
- `src/model.js`: 3D voxel Minecraft skin builder, rigging, cape, and 3D held props (`coffee`, `phone`, `sword`, `pickaxe`, `mic`, `torch`, custom `.glb`/`.obj`/`.json`)
- `src/emotes.js`: Pose recorder, keyframe playback/blending, and emote macro engine
- `src/tracking.js` & `src/arms.js`: MediaPipe Face & Pose landmark tracking and arm kinematics
- `src/faces.js` & `src/editor.js`: 8×8 pixel expression composer and editor
- `src/audio.js`: Microphone + face mouth gate
- `src/particles.js` & `src/nametag.js`: 3D voxel particles and Monocraft nametag
- `crates/mcvt-core` & `crates/mcvt-tracker`: Native Rust core and camera tracker
