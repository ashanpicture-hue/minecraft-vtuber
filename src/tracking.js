// Webcam + MediaPipe Face Landmarker -> raw head pose & expression values.
import { FaceLandmarker, PoseLandmarker, FilesetResolver } from '@mediapipe/tasks-vision';
import * as THREE from 'three';

const WASM = '/node_modules/@mediapipe/tasks-vision/wasm';
const LOCAL_MODEL = '/models/face_landmarker.task';
const REMOTE_MODEL = 'https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task';
const POSE_LOCAL = (q) => `/models/pose_landmarker_${q}.task`;
const POSE_REMOTE = (q) => `https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_${q}/float16/1/pose_landmarker_${q}.task`;
const exists = (url) => fetch(url, { method: 'HEAD' }).then((r) => r.ok).catch(() => false);

export class FaceTracker {
  constructor(video) {
    this.video = video;
    this.landmarker = null;
    this.stream = null;
    this.lastVideoTime = -1;
    this.raw = null;          // latest measurement
    this.landmarks = null;    // latest face landmarks (normalised image coords)
    this.lastLandmarks = null;
    this.seq = 0;             // increments for every processed video frame
    this.bodyEvery = 1;       // run the body tracker every Nth frame
    this.faceMs = 0; this.poseMs = 0;   // smoothed cost of each tracker, milliseconds
    this.pose = null;         // body pose landmarker (arms), created on demand
    this.poseQuality = null;
    this.poseImage = null;    // latest pose landmarks, normalised image coords (+ visibility)
    this.poseWorld = null;    // latest pose landmarks, metres, hip-centred
    this.lastSeen = 0;
    this.fps = 0;
    this._frames = 0; this._fpsT = performance.now();
    this._m = new THREE.Matrix4();
    this._e = new THREE.Euler();
    this._q = new THREE.Quaternion();
    this._p = new THREE.Vector3();
    this._s = new THREE.Vector3();
  }

  async init() {
    const fileset = (this.fileset = await FilesetResolver.forVisionTasks(WASM));
    const opts = (path, delegate) => ({
      baseOptions: { modelAssetPath: path, delegate },
      runningMode: 'VIDEO',
      numFaces: 1,
      minFaceDetectionConfidence: 0.5,
      minFacePresenceConfidence: 0.4,   // a bit lower than default: keeps tracking at wider angles
      minTrackingConfidence: 0.4,
      outputFaceBlendshapes: true,
      outputFacialTransformationMatrixes: true,
    });
    const ok = await fetch(LOCAL_MODEL, { method: 'HEAD' }).then((r) => r.ok).catch(() => false);
    const model = ok ? LOCAL_MODEL : REMOTE_MODEL;
    try {
      this.landmarker = await FaceLandmarker.createFromOptions(fileset, opts(model, 'GPU'));
    } catch (e) {
      console.warn('GPU delegate failed, using CPU', e);
      this.landmarker = await FaceLandmarker.createFromOptions(fileset, opts(model, 'CPU'));
    }
  }

  /** Turn body/arm tracking on (quality: 'lite' | 'full') or off (null). */
  async setPose(quality) {
    if (quality === this.poseQuality) return;
    this.pose?.close();
    this.pose = null;
    this.poseQuality = quality;
    this.poseImage = this.poseWorld = null;
    if (!quality) return;
    const model = (await exists(POSE_LOCAL(quality))) ? POSE_LOCAL(quality) : POSE_REMOTE(quality);
    const opts = (delegate) => ({
      baseOptions: { modelAssetPath: model, delegate },
      runningMode: 'VIDEO',
      numPoses: 1,
      minPoseDetectionConfidence: 0.5,
      minPosePresenceConfidence: 0.5,
      minTrackingConfidence: 0.5,
    });
    let pose;
    try { pose = await PoseLandmarker.createFromOptions(this.fileset, opts('GPU')); }
    catch (e) { console.warn('Pose GPU delegate failed, using CPU', e); pose = await PoseLandmarker.createFromOptions(this.fileset, opts('CPU')); }
    if (this.poseQuality === quality) this.pose = pose; else pose.close();   // switched again while loading
  }

  /** opts: { fps: 30 | 60, res: '480p' | '720p' } */
  async start(deviceId, opts = {}) {
    this.stop();
    const [w, h] = opts.res === '720p' ? [1280, 720] : [640, 480];
    this.stream = await navigator.mediaDevices.getUserMedia({
      video: { deviceId: deviceId ? { exact: deviceId } : undefined, width: { ideal: w }, height: { ideal: h }, frameRate: { ideal: opts.fps || 30 } },
      audio: false,
    });
    this.video.srcObject = this.stream;
    await this.video.play();
    // Windows (or another app) can switch the camera off under us, e.g. when a fullscreen
    // game takes over. Report it so the app can reconnect. (Our own stop() doesn't fire this.)
    const stream = this.stream;
    stream.getVideoTracks()[0]?.addEventListener('ended', () => { if (this.stream === stream) this.onEnded?.(); });
    // Browsers may pause a video nobody can see; the tracker still needs its frames.
    this.video.onpause = () => { if (this.stream === stream) this.video.play().catch(() => {}); };
    // A live video's currentTime keeps advancing between frames, so it can't tell us
    // when a *new* webcam frame arrived. requestVideoFrameCallback can.
    this.newFrame = false;
    if ('requestVideoFrameCallback' in this.video) {
      const onFrame = () => {
        if (this.stream !== stream) return;           // camera restarted/stopped
        this.newFrame = true;
        this.video.requestVideoFrameCallback(onFrame);
      };
      this.video.requestVideoFrameCallback(onFrame);
    }
    this._frames = 0; this._fpsT = performance.now();
  }

  stop() {
    if (this.stream) for (const t of this.stream.getTracks()) t.stop();
    this.stream = null;
    this.video.srcObject = null;
    this.raw = null;
    this.landmarks = this.lastLandmarks = null;
    this.poseImage = this.poseWorld = null;
  }

  get running() { return !!this.stream; }

  /** What the webcam actually delivers (it may ignore what we asked for). */
  get cameraInfo() {
    const s = this.stream?.getVideoTracks()[0]?.getSettings();
    return s ? { fps: s.frameRate, width: s.width, height: s.height } : null;
  }

  static async cameras() {
    const devices = await navigator.mediaDevices.enumerateDevices();
    return devices.filter((d) => d.kind === 'videoinput');
  }

  /** Call every animation frame. Returns true when a new measurement arrived. */
  poll() {
    const v = this.video;
    if (!this.landmarker || !this.stream || v.readyState < 2) return false;
    if ('requestVideoFrameCallback' in v && !document.hidden) {   // frame callbacks pause while hidden
      if (!this.newFrame) return false;              // no new webcam frame since last time
      this.newFrame = false;
    } else {
      if (v.currentTime === this.lastVideoTime) return false;
      this.lastVideoTime = v.currentTime;
    }
    const ts = performance.now();
    const res = this.landmarker.detectForVideo(v, ts);
    const tFace = performance.now();
    this._poseTick = (this._poseTick || 0) + 1;
    if (this.pose && this._poseTick >= this.bodyEvery) {
      this._poseTick = 0;
      const pr = this.pose.detectForVideo(v, ts);
      this.poseImage = pr.landmarks?.[0] ?? null;
      this.poseWorld = pr.worldLandmarks?.[0] ?? null;
      this.poseMs += (performance.now() - tFace - this.poseMs) * 0.1;
    }
    this.faceMs += (tFace - ts - this.faceMs) * 0.1;
    this._frames++;
    const now = performance.now();
    if (now - this._fpsT > 1000) { this.fps = (this._frames * 1000) / (now - this._fpsT); this._frames = 0; this._fpsT = now; }

    this.seq++;
    this.landmarks = res.faceLandmarks?.[0] ?? null;
    if (this.landmarks) this.lastLandmarks = this.landmarks;
    if (!res.facialTransformationMatrixes?.length) { this.raw = null; return true; }
    this._m.fromArray(res.facialTransformationMatrixes[0].data);
    this._m.decompose(this._p, this._q, this._s);
    this._e.setFromQuaternion(this._q, 'YXZ');
    const bs = {};
    for (const c of res.faceBlendshapes?.[0]?.categories ?? []) bs[c.categoryName] = c.score;
    this.raw = {
      yaw: this._e.y, pitch: this._e.x, roll: this._e.z,
      x: this._p.x, y: this._p.y, z: this._p.z,            // centimetres-ish, camera space
      blinkL: bs.eyeBlinkLeft ?? 0, blinkR: bs.eyeBlinkRight ?? 0,  // subject's own left/right
      jaw: bs.jawOpen ?? 0,
    };
    this.lastSeen = now;
    return true;
  }
}

class OneEuroFilter {
  constructor(minCutoff = 1.5, beta = 0.08, dCutoff = 1.0) {
    this.minCutoff = minCutoff;
    this.beta = beta;
    this.dCutoff = dCutoff;
    this.xPrev = null;
    this.dxPrev = 0;
  }
  reset() { this.xPrev = null; this.dxPrev = 0; }
  alpha(cutoff, dt) {
    const tau = 1 / (2 * Math.PI * Math.max(1e-4, cutoff));
    return 1 / (1 + tau / Math.max(1e-4, dt));
  }
  filter(x, dt) {
    if (this.xPrev === null) { this.xPrev = x; this.dxPrev = 0; return x; }
    const d = Math.max(1e-4, dt);
    const dx = (x - this.xPrev) / d;
    const ad = this.alpha(this.dCutoff, d);
    const dxHat = ad * dx + (1 - ad) * this.dxPrev;
    const cutoff = this.minCutoff + this.beta * Math.abs(dxHat);
    const a = this.alpha(cutoff, d);
    const xHat = a * x + (1 - a) * this.xPrev;
    this.xPrev = xHat;
    this.dxPrev = dxHat;
    return xHat;
  }
}

/** Turns raw tracker output into a smoothed avatar pose. */
export class PoseFilter {
  constructor() {
    this.pose = { headYaw: 0, headPitch: 0, headRoll: 0, lean: 0, blinkL: false, blinkR: false, mouthLevel: 0, talk: 0, t: 0, lost: false };
    this._euro = {
      headYaw: new OneEuroFilter(1.6, 0.10, 1.0),
      headPitch: new OneEuroFilter(1.6, 0.10, 1.0),
      headRoll: new OneEuroFilter(1.5, 0.07, 1.0),
      lean: new OneEuroFilter(1.2, 0.04, 1.0),
    };
    this.reset();
  }

  /** Forget the held pose (e.g. when the webcam is switched off). */
  reset() {
    this.held = null;       // last good target pose, kept while the face is lost
    this.lostSince = 0;
    this.lastRaw = null; this.lastRawT = 0; this.suspect = 0; this.rejected = false; this.lastSeq = -1;
    for (const f of Object.values(this._euro)) f.reset();
  }

  update(raw, settings, dt, now, seq = 0) {
    const tr = settings.tracking;
    const p = this.pose;
    p.t += dt;

    // At extreme angles MediaPipe sometimes returns one or two wildly wrong poses
    // just before losing the face. Ignore sudden jumps unless they persist.
    if (raw && seq !== this.lastSeq) {
      this.lastSeq = seq;
      const prev = this.lastRaw;
      const jump = prev && now - this.lastRawT < 400 &&
        Math.max(Math.abs(raw.yaw - prev.yaw), Math.abs(raw.pitch - prev.pitch), Math.abs(raw.roll - prev.roll)) > 0.6;
      if (jump && this.suspect < 3) { this.suspect++; this.rejected = true; }
      else { this.suspect = 0; this.rejected = false; this.lastRaw = raw; this.lastRawT = now; }
    }
    const good = raw && !this.rejected ? raw : null;

    let target, returning = false;
    if (good) {
      const n = tr.neutral, k = tr.headSensitivity, m = tr.mirror ? -1 : 1;
      const clamp = (v, a) => Math.max(-a, Math.min(a, v));
      target = {
        headYaw: clamp((good.yaw - n.yaw) * k * m, 1.3),
        headPitch: clamp((good.pitch - n.pitch) * k * (tr.pitchInvert ? -1 : 1), 0.9),
        headRoll: clamp((good.roll - n.roll) * k * m, 0.8),
        lean: clamp(-(good.x - n.x) * 0.012 * tr.lean * m, 0.35),
      };
      this.held = target;
      this.lostSince = 0;
      p.lost = false;
      // Blinks: snap, no smoothing. Mirror swaps which avatar eye responds.
      const th = tr.blinkThreshold;
      let L = good.blinkL > th, R = good.blinkR > th;
      if (!tr.winks) L = R = (good.blinkL + good.blinkR) / 2 > th;
      if (tr.mirror) [L, R] = [R, L];
      p.blinkL = L; p.blinkR = R;
    } else {
      // Face lost: stay where we were (optionally drift back to centre after a while).
      if (!this.lostSince) this.lostSince = now;
      p.lost = !!this.held;
      p.blinkL = p.blinkR = false;
      const ret = tr.returnAfter;
      if (this.held && (ret <= 0 || now - this.lostSince < ret * 1000)) target = this.held;
      else { target = { headYaw: 0, headPitch: 0, headRoll: 0, lean: 0 }; returning = !!this.held; }
    }

    // Adaptive One-Euro smoothing: eliminates micro-jitter when still while staying
    // responsive during fast head turns, with a turn-speed safety cap.
    const sm = Math.min(0.95, Math.max(0, tr.smoothing));
    const minCutoff = 0.6 + (1 - sm) * 3.5;
    const maxStep = tr.maxSpeed * dt;
    for (const key of ['headYaw', 'headPitch', 'headRoll', 'lean']) {
      const f = this._euro[key];
      f.minCutoff = returning ? minCutoff * 0.25 : minCutoff;
      const filtered = f.filter(target[key], dt);
      const step = filtered - p[key];
      const lim = key === 'lean' ? maxStep * 0.5 : maxStep;
      p[key] += Math.max(-lim, Math.min(lim, step));
    }
    return p;
  }
}
