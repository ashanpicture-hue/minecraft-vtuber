import * as THREE from 'three';
import { Stage, CAMERA_PRESETS } from './scene.js';
import { Avatar } from './model.js';
import { FaceTracker, PoseFilter } from './tracking.js';
import { defaultSkin, skinFromFile, skinFromUsername, storeSkin, storedSkin, clearStoredSkin } from './skin.js';
import { loadSettings, saveSettings, mergeImported, DEFAULTS } from './settings.js';
import { buildGui } from './ui.js';
import { Mic, MouthGate, FaceMouthGate } from './audio.js';
import { FaceEditor } from './editor.js';
import { autoPatches } from './faces.js';
import { drawOverlay, drawBody } from './overlay.js';
import { ArmFilter } from './arms.js';
import { Background, loadBackgroundFile, saveBackgroundFile } from './background.js';
import { fetchState, fetchBackground, uploadBackground, deleteBackground, Link, packPose } from './sync.js';
import { prepareSkin, loadImage } from './skin.js';
import { VoxelParticles } from './particles.js';
import { EmoteManager, BUILTIN_EMOTES } from './emotes.js';

const $ = (id) => document.getElementById(id);
// /overlay = the OBS Browser Source: no UI, no webcam, just the model driven by the control page.
const OVERLAY = location.pathname.startsWith('/overlay') || new URLSearchParams(location.search).has('overlay');

class App {
  async init() {
    this.overlay = OVERLAY;
    if (OVERLAY) document.body.classList.add('overlay-mode');
    // The server holds the shared state so the OBS overlay sees the same setup.
    // After an import/reset the local copy is newer, so it wins once.
    const preferLocal = sessionStorage.getItem('mcvt.preferLocal') === '1';
    sessionStorage.removeItem('mcvt.preferLocal');
    const server = preferLocal ? null : await fetchState();
    this.settings = server?.settings ? mergeImported(server.settings) : (OVERLAY ? DEFAULTS() : loadSettings());
    if (server?.settings && !OVERLAY) saveSettings(this.settings);

    this.stage = new Stage($('stage'));
    this.avatar = new Avatar();
    this.stage.scene.add(this.avatar.root);
    this.stage.scene.add(this.avatar.nametag.group);
    this.particles = new VoxelParticles(this.stage.scene);
    this.emotes = new EmoteManager();
    this.tracker = new FaceTracker($('video'));
    this.tracker.onEnded = () => this.reconnectCamera();
    this.filter = new PoseFilter();
    this.armFilter = new ArmFilter();
    this.mic = new Mic();
    this.gate = new MouthGate();
    this.faceGate = new FaceMouthGate();
    this.overlays = 0;

    // Background: server copy first; otherwise the browser's own copy (and share it).
    this.bg = new Background($('bg'));
    const serverBg = preferLocal ? null : await fetchBackground();
    if (serverBg) await this.bg.setFile(serverBg, !OVERLAY).catch(() => {});
    else if (!OVERLAY) {
      const local = await loadBackgroundFile();
      if (local) { await this.bg.setFile(local, false).catch(() => {}); uploadBackground(local).catch(() => {}); }
    }
    // Skin: same idea.
    if (server?.skin) {
      try { this.skin = prepareSkin(await loadImage(server.skin)); if (!OVERLAY) storeSkin(server.skin); } catch { this.skin = null; }
    }
    this.skin ||= (OVERLAY ? null : await storedSkin()) || defaultSkin();
    if (!this.settings.face.patches) this.regenerateFaces(true);
    if (!OVERLAY) this.editor = new FaceEditor(this);
    this.rebuildModel();
    this.applyLighting();
    this.applyScene();
    const viewParam = new URLSearchParams(location.search).get('view');
    const initialCam = (OVERLAY && viewParam && CAMERA_PRESETS[viewParam]) || this.settings.scene.camera || CAMERA_PRESETS.upper;
    this.stage.setCamera(initialCam);

    this.link = new Link(OVERLAY ? 'overlay' : 'control', (m) => this.onLink(m));
    this.last = this.lastRender = this.lastPoseSent = performance.now();
    this.renderCount = 0; this.renderFps = 0; this.fpsT = this.last;
    this.applyPerf();
    this.stage.renderer.setAnimationLoop(() => this.frame());
    if (OVERLAY) return;   // the overlay only draws what the control page sends

    this.stage.controls.addEventListener('end', () => { this.settings.scene.camera = this.stage.getCamera(); this.save(); });
    this.stage.controls.addEventListener('change', () => {
      const now = performance.now();
      if (this.overlays && now - (this._camSent || 0) > 40) { this._camSent = now; this.link.send({ type: 'camera', camera: this.stage.getCamera() }); }
    });
    this.gui = buildGui(this);
    this.setupInput();
    this.setupBackgroundTicks();
    this.status('Ready. Open “Face tracking” and press Start webcam.', 'warn');
    if (preferLocal) this.pushState();

    // Load the tracking model in the background so the page appears immediately.
    this.trackerReady = this.tracker.init().then(() => this.applyArms()).catch((e) => { console.error(e); this.status(`Face tracking failed to load: ${e.message}`, 'err'); throw e; });
    // Turn the webcam/mic back on if they were on last time.
    if (this.settings.tracking.autoStart || new URLSearchParams(location.search).has('autostart')) {
      // Give a running Rust tracker a moment to announce itself before grabbing the webcam.
      setTimeout(() => { if (!this.nativePose) this.startCamera(); }, 1500);
    }
    if (this.settings.audio.autoStart) this.startMic();
  }

  // ---------------------------------------------------------------- OBS link
  onLink(m) {
    if (!this.overlay) {
      if (m.type === 'open') this.pushState(true);              // (re)connected: make sure the server is current
      if (m.type === 'overlays') { this.overlays = m.count; this.obsStatus?.(); }
      if (m.type === 'closed') { this.overlays = 0; this.obsStatus?.(); }
      if (m.type === 'pose') {
        this.nativePose = m; this.nativePoseAt = performance.now();
        // The browser and the Rust tracker can't share one webcam. When native poses
        // arrive, release the browser camera so the two don't fight over it.
        if (this.tracker.running) {
          this.stopCamera();
          this.toast('Native Rust tracker connected: browser webcam stopped so it can use the camera');
        }
      }
      if (m.type === 'cameras' && !this.tracker.running && Array.isArray(m.devices)) {
        const opts = {};
        m.devices.forEach((d) => { opts[`Rust: ${d.name}`] = String(d.index); });
        if (Object.keys(opts).length) this.deviceCtrl.options(opts);
      }
      if (m.type === 'trigger') this.handleTrigger(m);
      return;
    }
    switch (m.type) {
      case 'open':
        // Catch up on anything that changed while disconnected.
        this.queue(async () => { const st = await fetchState(); if (st) await this.applyRemoteState(st); await this.refreshRemoteBackground(); });
        break;
      case 'state': this.queue(() => this.applyRemoteState(m.state)); break;
      case 'background': this.queue(() => this.refreshRemoteBackground()); break;
      case 'camera': if (!new URLSearchParams(location.search).get('view')) this.stage.setCamera(m.camera); break;
      case 'pose': this.remotePose = m; break;
      case 'trigger': this.handleTrigger(m); break;
    }
  }
  queue(fn) { this._q = (this._q || Promise.resolve()).then(fn).catch((e) => console.warn(e)); }

  async applyRemoteState(state) {
    if (!state?.settings) return;
    const next = mergeImported(state.settings);
    let skinChanged = false;
    if (state.skin && state.skin !== this.skin?.dataURL) {
      this.skin = prepareSkin(await loadImage(state.skin));
      skinChanged = true;
    }
    const key = (s) => JSON.stringify([s.model, s.face, s.skin.arms]);
    const rebuild = skinChanged || key(next) !== key(this.settings);
    const camChanged = JSON.stringify(next.scene.camera) !== JSON.stringify(this.settings.scene.camera);
    this.settings = next;
    if (rebuild) this.rebuildModel(); else this.avatar.settings = next;
    this.applyLighting(); this.applyScene(); this.applyPerf();
    if (camChanged && next.scene.camera) this.stage.setCamera(next.scene.camera);
  }

  async refreshRemoteBackground() {
    const blob = await fetchBackground();
    if (blob) await this.bg.setFile(blob, false); else await this.bg.clearFile();
    this.applyScene();
  }

  /** Send settings + skin to the server (saved there and passed to OBS overlays). */
  pushState(now = false) {
    if (this.overlay || !this.link) return;
    clearTimeout(this._pushT);
    const go = () => this.link.send({ type: 'state', state: { settings: this.settings, skin: this.skin.dataURL } });
    if (now) go(); else this._pushT = setTimeout(go, 250);
  }

  /** The OBS overlay URL, and copying it. */
  get overlayUrl() { return `${location.origin}/overlay`; }
  async copyOverlayUrl() {
    try { await navigator.clipboard.writeText(this.overlayUrl); this.toast(`Copied ${this.overlayUrl}. In OBS add a Browser source and paste it`); }
    catch { prompt('Copy this URL into an OBS Browser source:', this.overlayUrl); }
  }

  /**
   * Browsers stop animation frames when the window is minimised or covered (e.g. by OBS).
   * A worker timer keeps tracking and sending poses to OBS while the page is hidden.
   */
  setupBackgroundTicks() {
    const src = 'let t=null;onmessage=(e)=>{clearInterval(t);if(e.data>0)t=setInterval(()=>postMessage(0),e.data);};';
    this.ticker = new Worker(URL.createObjectURL(new Blob([src], { type: 'text/javascript' })));
    this.ticker.onmessage = () => { if (document.hidden) this.frame(); };
    const update = () => this.ticker.postMessage(document.hidden ? 1000 / 30 : 0);
    document.addEventListener('visibilitychange', update);
    update();
  }

  frame() {
    const now = performance.now();
    if (this.overlay) return this.overlayFrame(now);
    const hidden = document.hidden;
    // Tracking runs every display frame, so no webcam frames are missed even when rendering is capped.
    if (this.tracker.running && this.tracker.poll()) this.freshTrack = true;
    const cap = this.settings.perf.maxFps;
    if (cap) {
      const interval = 1000 / cap, elapsed = now - this.lastRender;
      if (elapsed < interval - 0.5) return;
      this.lastRender = now - (elapsed % interval);   // keeps an even cadence on 120/144 Hz screens
    }
    const dt = Math.min(0.1, (now - this.last) / 1000);
    this.last = now;
    const fresh = this.freshTrack;
    this.freshTrack = false;
    let pose = this.filter.update(this.tracker.running ? this.tracker.raw : null, this.settings, dt, now, this.tracker.seq);
    pose.arms = this.armFilter.update(this.tracker.running ? this.tracker.poseImage : null, this.tracker.poseWorld, this.settings, dt);
    if (!this.tracker.running && this.nativePose && now - (this.nativePoseAt || 0) < 2500) {
      for (const k of ['headYaw', 'headPitch', 'headRoll', 'lean', 'blinkL', 'blinkR', 'lost']) pose[k] = this.nativePose[k] ?? pose[k];
      if (this.nativePose.arms) {
        for (const side of ['left', 'right']) {
          const src = this.nativePose.arms[side], dst = pose.arms[side];
          if (!src) continue;
          dst.q.fromArray(src.q); dst.qe.fromArray(src.qe); dst.w = src.w; dst.seen = src.seen;
        }
      }
      this.status('Native Rust tracker active', 'ok', true);
    }
    if (this.tracker.running) {
      const seen = !!this.tracker.raw;
      const armsTxt = this.settings.arms.enabled
        ? ` · arms: ${[pose.arms.left.seen && 'L', pose.arms.right.seen && 'R'].filter(Boolean).join(' ') || 'out of view'}` : '';
      const msg = seen ? `Tracking · ${this.tracker.fps.toFixed(0)} fps${armsTxt}`
        : pose.lost ? 'Face lost: holding the last pose until it comes back' : 'No face found. Check lighting and look at the camera.';
      this.status(msg, seen ? 'ok' : 'warn', true);
      if (fresh && !hidden) this.drawPreview(pose);
    }
    this.updateMouth(pose, now, dt);
    pose.expr = this.settings.face.expression || 'none';
    if (this.settings.tracking.autoBlink && (!this.tracker.running || pose.lost)) {
      const period = Math.max(1.5, this.settings.tracking.autoBlinkSec || 4) * 1000;
      const phase = now % period;
      if (phase < 140) { pose.blinkL = true; pose.blinkR = true; }
    }
    const forced = this.editor.previewState();
    if (forced) pose = { ...pose, blinkR: forced.eyeR, blinkL: forced.eyeL, mouthLevel: forced.mouth, talk: 0 };
    if (this.emotes.recording) this.emotes.recordFrame(pose, now);
    pose = this.emotes.update(now, pose, this);
    // Stream the pose to OBS overlays (at most ~60 times a second).
    if (this.overlays && now - this.lastPoseSent > 15) { this.lastPoseSent = now; this.link.send(packPose(pose)); }
    if (hidden) return;   // nobody can see this window: skip drawing, keep tracking
    this.avatar.update(pose, this.settings);
    this.avatar.updateNametag(this.stage.camera, this.settings);
    this.particles.update(dt);
    this.stage.render();
    this.countFps(now);
  }

  /** OBS overlay: animate the model from the latest pose the control page sent. */
  overlayFrame(now) {
    const dt = Math.min(0.1, (now - this.last) / 1000);
    this.last = now;
    const r = this.remotePose;
    const p = (this._rp ||= {
      headYaw: 0, headPitch: 0, headRoll: 0, lean: 0, blinkL: false, blinkR: false, mouthLevel: 0, talk: 0, t: 0,
      arms: { left: { q: new THREE.Quaternion(), qe: new THREE.Quaternion(), w: 0, seen: false }, right: { q: new THREE.Quaternion(), qe: new THREE.Quaternion(), w: 0, seen: false } },
    });
    p.t += dt;
    if (r) {
      for (const k of ['headYaw', 'headPitch', 'headRoll', 'lean', 'blinkL', 'blinkR', 'mouthLevel', 'talk', 'expr']) p[k] = r[k];
      for (const side of ['left', 'right']) {
        const src = r.arms?.[side], dst = p.arms[side];
        if (!src) { dst.w = 0; continue; }
        dst.q.fromArray(src.q); dst.qe.fromArray(src.qe); dst.w = src.w; dst.seen = src.seen;
      }
    }
    this.avatar.update(p, this.settings);
    this.avatar.updateNametag(this.stage.camera, this.settings);
    this.particles.update(dt);
    this.stage.render();
  }

  countFps(now) {
    this.renderCount++;
    if (now - this.fpsT < 500) return;
    this.renderFps = (this.renderCount * 1000) / (now - this.fpsT);
    this.renderCount = 0; this.fpsT = now;
    const el = $('fps');
    if (!this.settings.perf.showFps) { el.style.display = 'none'; return; }
    el.style.display = 'block';
    const t = this.tracker, cam = t.cameraInfo;
    const parts = [`Render <b>${this.renderFps.toFixed(0)}</b> fps`];
    if (t.running) {
      parts.push(`Tracking <b>${t.fps.toFixed(0)}</b> fps`);
      if (cam) parts.push(`Webcam ${cam.width}×${cam.height} @ ${Math.round(cam.fps)}`);
      parts.push(`Face ${t.faceMs.toFixed(1)} ms` + (t.pose ? ` · Body ${t.poseMs.toFixed(1)} ms` : ''));
    }
    el.innerHTML = parts.join('<span class="sep">|</span>');
  }

  /** Apply the Performance settings that don't need a restart. */
  applyPerf() {
    const p = this.settings.perf;
    this.stage.setRenderScale(p.renderScale);
    this.tracker.bodyEvery = Math.max(1, p.bodyEvery | 0);
    if (!p.showFps) $('fps').style.display = 'none';
  }

  /** One click: the cheap options for slower PCs. */
  fastPreset() {
    const s = this.settings;
    Object.assign(s.perf, { bodyEvery: 2, renderScale: 0.75, shadowSize: 1024, showFps: true });
    s.arms.quality = 'lite';
    s.lighting.shadows = false;
    s.tracking.overlay = s.tracking.overlay === 'mesh' ? 'contours' : s.tracking.overlay;
    this.applyPerf(); this.applyLighting(); this.applyArms(); this.save();
    for (const c of this.gui.controllersRecursive()) c.updateDisplay();
    this.toast('Fast preset applied: Lite body tracker, body every 2nd frame, 75% resolution, no shadows');
  }

  // ---------------------------------------------------------------- model / scene
  rebuildModel() {
    this.avatar.build(this.skin, this.settings);
    this.editor?.refresh();
  }
  /** Re-guess the expression faces from the skin (unless the user has painted their own). */
  regenerateFaces(force = false) {
    const f = this.settings.face;
    if (!force && !f.autoGenerated) return false;
    f.patches = autoPatches(this.skin, this.settings.model.showOuter);
    f.autoGenerated = true;
    this.avatar.invalidateFaces();   // head is rebuilt on the next frame
    this.save();
    return true;
  }
  applyLighting() { this.stage.applyLighting(this.settings); }
  applyScene() {
    // In OBS the background is usually transparent so the model sits on top of your scene.
    const s = this.settings;
    const eff = this.overlay && s.obs.transparent ? { ...s, scene: { ...s.scene, background: 'transparent' } } : s;
    this.stage.applyScene(eff);
    this.bg?.apply(eff.scene);
    if (this.overlay) { this.stage.controls.enabled = false; return; }
    const tr = this.settings.tracking, pv = $('preview');
    pv.style.display = this.tracker?.running && tr.showPreview ? 'block' : 'none';
    pv.classList.toggle('mirror', tr.mirror);
    pv.classList.toggle('keep', tr.previewOnStream);
    pv.style.width = { small: '220px', medium: '320px', large: '440px' }[tr.previewSize] || '320px';
    if (this.tracker && !tr.showPreview) $('overlay').getContext('2d').clearRect(0, 0, 1e4, 1e4);
  }
  setView(name) {
    this.stage.setCamera(CAMERA_PRESETS[name]);
    this.settings.scene.camera = this.stage.getCamera();
    this.save();
  }
  save() {
    if (this.overlay) return;
    saveSettings(this.settings);
    this.pushState();
    $('preview').classList.toggle('mirror', this.settings.tracking.mirror);
  }

  // ---------------------------------------------------------------- skins
  setSkin(skin, label) {
    this.skin = skin;
    storeSkin(skin.dataURL);
    const regenerated = this.regenerateFaces();
    this.rebuildModel();
    this.save();
    this.toast(`${label} loaded${skin.slim ? ' (slim arms detected)' : ''}${regenerated ? '' : '. Your painted faces were kept (Auto-generate in the face editor redoes them)'}`);
  }
  pickSkinFile() { $('file-skin').click(); }

  // ---------------------------------------------------------------- background image
  pickBackgroundFile() { $('file-bg').click(); }
  async setBackgroundFile(file) {
    try {
      await this.bg.setFile(file);
      uploadBackground(file).catch((e) => this.toast(`OBS won't get this background: ${e.message}`, true));
      this.settings.scene.background = 'image';
      this.applyScene(); this.save(); this.refreshGui();
      this.toast(`Background set to ${file.name || 'image'}`);
    } catch (e) { this.toast(`Could not use that background: ${e.message}`, true); }
  }
  useBackgroundUrl() {
    const url = this.settings.scene.bgUrl.trim();
    if (!/^https?:\/\//i.test(url) && !url.startsWith('data:image')) return this.toast('Paste a link starting with http:// or https://', true);
    // A URL only takes effect when there's no uploaded file, so drop the file.
    deleteBackground();
    this.bg.clearFile().then(() => {
      this.settings.scene.background = 'image';
      this.applyScene(); this.save(); this.refreshGui();
      this.toast('Background set from link');
    });
  }
  async removeBackground() {
    await this.bg.clearFile();
    await deleteBackground();
    this.settings.scene.bgUrl = '';
    this.settings.scene.background = 'color';
    this.applyScene(); this.save(); this.refreshGui();
    this.toast('Background image removed');
  }
  refreshGui() { for (const c of this.gui?.controllersRecursive() ?? []) c.updateDisplay(); }

  /** Dropped/picked image: a skin if it has skin dimensions, otherwise a background. */
  async loadImageFile(file) {
    if (file.name.endsWith('.json')) return this.applyImported(file);
    if (file.type.startsWith('video/')) return this.setBackgroundFile(file);
    try { this.setSkin(await skinFromFile(file), file.name); }
    catch (e) {
      if (/Not a Minecraft skin/.test(e.message)) return this.setBackgroundFile(file);
      this.toast(e.message, true);
    }
  }
  async loadSkinFile(file) {
    try { this.setSkin(await skinFromFile(file), file.name); } catch (e) { this.toast(e.message, true); }
  }
  async loadUsername() {
    const name = this.settings.skin.username;
    if (!name) return this.toast('Type a username first', true);
    try { this.setSkin(await skinFromUsername(name), `${name}'s skin`); this.save(); } catch (e) { this.toast(e.message, true); }
  }
  resetSkin() { clearStoredSkin(); this.skin = defaultSkin(); this.regenerateFaces(); this.rebuildModel(); this.save(); this.toast('Using built-in skin'); }

  // ---------------------------------------------------------------- webcam
  async toggleCamera() { if (this.tracker.running) this.stopCamera(); else this.startCamera(); }
  async startCamera() {
    try {
      this.status('Starting webcam…', 'warn');
      await this.trackerReady;
      const p = this.settings.perf;
      await this.tracker.start(this.settings.tracking.deviceId, { fps: p.cameraFps, res: p.cameraRes });
      const cam = this.tracker.cameraInfo;
      if (cam && p.cameraFps > 30 && cam.fps && cam.fps < p.cameraFps - 1) {
        this.toast(`Your webcam is running at ${Math.round(cam.fps)} fps. It doesn't offer ${p.cameraFps} fps at this resolution`);
      }
      this.camButton.name('■ Stop webcam');
      this.settings.tracking.autoStart = true; this.save();
      this.applyScene();
      const cams = await FaceTracker.cameras();
      const opts = { 'Default camera': '' };
      cams.forEach((c, i) => { opts[c.label || `Camera ${i + 1}`] = c.deviceId; });
      this.deviceCtrl.options(opts);
      return true;
    } catch (e) {
      console.error(e);
      const msg = e.name === 'NotAllowedError' ? 'Webcam permission was denied. Allow camera access in the address bar.' : `Webcam error: ${e.message}`;
      this.status(msg, 'err');
      return false;
    }
  }
  /** The camera was switched off from outside (Windows, another app): keep trying to get it back. */
  async reconnectCamera() {
    if (this.reconnecting) return;
    this.reconnecting = true;
    this.tracker.stop();
    this.toast('The webcam was switched off by Windows or another app. Reconnecting…', true);
    while (this.settings.tracking.autoStart && !this.tracker.running) {
      await new Promise((r) => setTimeout(r, 2000));
      if (!this.settings.tracking.autoStart || this.tracker.running) break;   // stopped or restarted by hand
      if (await this.startCamera()) { this.toast('Webcam reconnected'); break; }
    }
    this.reconnecting = false;
  }
  stopCamera() {
    this.tracker.stop();
    this.filter.reset();
    this.armFilter.reset();
    this.settings.tracking.autoStart = false; this.save();
    this.camButton.name('▶ Start webcam');
    this.applyScene();
    this.status('Webcam stopped', 'warn');
  }
  // ---------------------------------------------------------------- microphone
  toggleMic() { if (this.mic.running) this.stopMic(); else this.startMic(); }
  async startMic() {
    try {
      const a = this.settings.audio;
      await this.mic.start(a.deviceId, a.noiseSuppression);
      a.autoStart = true; this.save();
      this.micButton.name('■ Stop microphone');
      this.applyScene();
      const mics = await Mic.devices();
      const opts = { 'Default microphone': '' };
      mics.forEach((m, i) => { opts[m.label || `Microphone ${i + 1}`] = m.deviceId; });
      this.micDeviceCtrl.options(opts);
      if (this.mic.suspended) this.toast('Click anywhere on the page to switch the mic on');
    } catch (e) {
      console.error(e);
      this.toast(e.name === 'NotAllowedError' ? 'Microphone permission was denied. Allow it in the address bar.' : `Microphone error: ${e.message}`, true);
    }
  }
  stopMic() {
    this.mic.stop();
    this.settings.audio.autoStart = false; this.save();
    this.micButton.name('▶ Start microphone');
    this.applyScene();
  }
  /** Mouth level from the mic, the face tracker, or a combination of the two. */
  updateMouth(pose, now, dt) {
    const a = this.settings.audio;
    const micOn = this.mic.running && !this.mic.suspended;
    const faceOn = this.tracker.running && !!this.tracker.raw;   // a face is actually visible
    const mic = micOn ? this.gate.update(this.mic.levelDb(), a, now, dt) : 0;
    const face = faceOn ? this.faceGate.update(this.tracker.raw.jaw, a, now, dt) : 0;
    const micT = micOn ? this.gate.talk : 0, faceT = faceOn ? this.faceGate.talk : 0;
    let level = 0, talk = 0;
    if (a.source === 'mic') { level = mic; talk = micT; }
    else if (a.source === 'face') { level = face; talk = faceT; }
    else if (a.source === 'either') { level = Math.max(mic, face); talk = Math.max(micT, faceT); }
    else if (micOn && faceOn) { level = Math.min(mic, face); talk = Math.min(micT, faceT); }   // both must agree
    else { level = micOn ? mic : face; talk = micOn ? micT : faceT; }   // only one available: use it
    pose.mouthLevel = level;
    pose.talk = talk;
    this.drawMouthMeter(level, this.mic.running, this.tracker.running);
  }
  drawMouthMeter(level, micRunning, faceRunning) {
    const a = this.settings.audio, el = $('mic');
    const showMic = micRunning && a.source !== 'face', showFace = faceRunning && a.source !== 'mic';
    el.style.display = showMic || showFace ? 'block' : 'none';
    if (!showMic && !showFace) return;
    const clamp = (v) => `${Math.max(0, Math.min(100, v))}%`;
    const set = (name, show, value, quiet, loud) => {
      const row = el.querySelector(`[data-m="${name}"]`);
      row.style.display = show ? 'flex' : 'none';
      if (!show) return;
      row.querySelector('.fill').style.width = clamp(value);
      row.querySelector('.tick.quiet').style.left = clamp(quiet);
      row.querySelector('.tick.loud').style.left = clamp(loud);
    };
    const db = (v) => ((v + 80) / 80) * 100;
    set('mic', showMic, db(this.gate.db), db(a.quietDb), db(a.loudDb));
    set('face', showFace, this.faceGate.jaw * 100, a.faceQuiet * 100, a.faceLoud * 100);
    const label = this.mic.suspended && showMic ? 'click page to enable mic' : ['closed', 'talking', 'loud'][level];
    if (label !== this._micLabel) { $('mic-state').textContent = label; this._micLabel = label; }
  }

  /** Load / unload the body tracker to match the arm settings. */
  async applyArms() {
    const a = this.settings.arms;
    try {
      if (a.enabled) this.status(`Loading arm tracking (${a.quality})…`, 'warn');
      await this.tracker.setPose(a.enabled ? a.quality : null);
      if (!a.enabled) this.armFilter.reset();
      if (a.enabled && !this.tracker.running) this.status('Ready. Open “Face tracking” and press Start webcam.', 'warn');
    } catch (e) {
      console.error(e);
      this.toast(`Arm tracking failed to load: ${e.message}`, true);
    }
  }

  drawPreview(pose) {
    const tr = this.settings.tracking;
    if (!tr.showPreview) return;
    const t = this.tracker;
    const lost = !t.landmarks;
    drawOverlay($('overlay'), t.video, lost ? t.lastLandmarks : t.landmarks, { style: tr.overlay, lost });
    if (this.settings.arms.enabled && tr.overlay !== 'off') {
      drawBody($('overlay'), t.poseImage, { minVisibility: this.settings.arms.minVisibility, arms: pose.arms, mirror: tr.mirror });
    }
    const deg = (r) => `${Math.round((r * 180) / Math.PI)}°`;
    const tag = $('preview-tag');
    const text = !lost
      ? `● tracking  ·  turn ${deg(pose.headYaw)}  nod ${deg(pose.headPitch)}  tilt ${deg(pose.headRoll)}${pose.blinkL || pose.blinkR ? '  ·  blink' : ''}`
      : pose.lost ? '◌ face lost: holding pose' : '◌ no face';
    if (tag.textContent !== text) tag.textContent = text;
    tag.classList.toggle('lost', lost);
  }

  calibrate() {
    if (!this.tracker.running && this.nativePose) {
      this.link?.send({ type: 'calibrate' });
      return this.toast('Calibrated native Rust tracker');
    }
    const r = this.tracker.raw;
    if (!r) return this.toast('Start the webcam and face the camera first', true);
    this.settings.tracking.neutral = { yaw: r.yaw, pitch: r.pitch, roll: r.roll, x: r.x, y: r.y };
    this.save();
    this.toast('Calibrated: this is now your neutral pose');
  }

  // ---------------------------------------------------------------- settings files
  async exportSettings() {
    const out = { settings: this.settings, skin: this.skin.dataURL };
    // Include an uploaded background if it's a reasonable size.
    if (this.bg.blob && this.bg.blob.size <= 20e6) {
      out.background = await new Promise((r) => { const fr = new FileReader(); fr.onload = () => r(fr.result); fr.readAsDataURL(this.bg.blob); });
    }
    const blob = new Blob([JSON.stringify(out, null, 2)], { type: 'application/json' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = 'minecraft-vtuber-settings.json';
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }
  importSettings() { $('file-settings').click(); }
  async applyImported(file) {
    try {
      const json = JSON.parse(await file.text());
      const imported = mergeImported(json.settings ?? json);
      Object.assign(this.settings, imported);
      if (json.skin) {
        const { loadImage, prepareSkin } = await import('./skin.js');
        this.skin = prepareSkin(await loadImage(json.skin));
        storeSkin(this.skin.dataURL);
      }
      if (json.background) {
        const blob = await (await fetch(json.background)).blob();
        await saveBackgroundFile(blob);
        await uploadBackground(blob).catch(() => {});
      }
      this.saveAndReload();
    } catch (e) { this.toast(`Could not import: ${e.message}`, true); }
  }
  resetAll() {
    if (!confirm('Reset all settings to defaults? (Your skin is kept.)')) return;
    this.settings = DEFAULTS();
    this.saveAndReload();
  }
  saveAndReload() {
    localStorage.setItem('mcvt.settings.v1', JSON.stringify(this.settings));
    sessionStorage.setItem('mcvt.preferLocal', '1');   // this copy is newer than the server's
    location.reload();
  }

  // ---------------------------------------------------------------- input & HUD
  setupInput() {
    $('file-skin').addEventListener('change', (e) => { const f = e.target.files[0]; if (f) this.loadSkinFile(f); e.target.value = ''; });
    $('file-settings').addEventListener('change', (e) => { const f = e.target.files[0]; if (f) this.applyImported(f); e.target.value = ''; });
    $('file-bg').addEventListener('change', (e) => { const f = e.target.files[0]; if (f) this.setBackgroundFile(f); e.target.value = ''; });
    let depth = 0;
    window.addEventListener('dragenter', (e) => { e.preventDefault(); depth++; $('drop').classList.add('show'); });
    window.addEventListener('dragleave', () => { if (--depth <= 0) { depth = 0; $('drop').classList.remove('show'); } });
    window.addEventListener('dragover', (e) => e.preventDefault());
    window.addEventListener('drop', (e) => {
      e.preventDefault(); depth = 0; $('drop').classList.remove('show');
      const f = e.dataTransfer.files[0];
      if (f) this.loadImageFile(f);
    });
    window.addEventListener('keydown', (e) => {
      if (e.target.tagName === 'INPUT' || e.target.tagName === 'SELECT') return;
      if (e.key === 'h' || e.key === 'H') document.body.classList.toggle('hide-ui');
      if (e.key === 'c' || e.key === 'C') this.calibrate();
      if (e.key === 'r' || e.key === 'R') this.setView('upper');
      const exprKeys = { '0': 'none', '1': 'happy', '2': 'angry', '3': 'surprised', '4': 'sunglasses' };
      if (exprKeys[e.key]) this.setExpression(exprKeys[e.key]);
      if (e.key === '5') this.triggerParticle('hearts');
      if (e.key === '6') this.triggerParticle('notes');
      if (e.key === '7') this.triggerParticle('damage');
      if (e.key === '8') this.playEmote('coffee_sip');
      if (e.key === '9') this.playEmote('wave');
      const k = e.key.toLowerCase();
      const customEmote = this.settings.emotes?.custom?.find((x) => x.hotkey && x.hotkey.toLowerCase() === k);
      if (customEmote) this.playEmote(customEmote.id);
      else {
        const savedPose = this.settings.emotes?.poses?.find((x) => x.hotkey && x.hotkey.toLowerCase() === k);
        if (savedPose) this.playPose(savedPose.id);
      }
    });
  }

  playEmote(id) {
    if (BUILTIN_EMOTES[id]) {
      this.emotes.playBuiltin(id, this);
      this.toast(`Emote: ${BUILTIN_EMOTES[id].name}`);
      return true;
    }
    const custom = this.settings.emotes?.custom?.find((x) => x.id === id || x.name === id);
    if (custom) {
      this.emotes.playCustomEmote(custom, this.settings.emotes?.poses, this);
      this.toast(`Emote: ${custom.name}`);
      return true;
    }
    return false;
  }

  playPose(idOrName) {
    const p = this.settings.emotes?.poses?.find((x) => x.id === idOrName || x.name === idOrName);
    if (!p) return false;
    this.emotes.playPose(p, this);
    this.toast(`Pose: ${p.name}`);
    return true;
  }

  async loadCustomPropFile(file) {
    const ext = file.name.split('.').pop().toLowerCase();
    if (!['json', 'obj', 'glb', 'gltf'].includes(ext)) {
      this.toast('Supported prop formats: .glb, .gltf, .obj, .json', 'error');
      return;
    }
    const data = (ext === 'glb' || ext === 'gltf')
      ? await new Promise((res, rej) => { const r = new FileReader(); r.onload = () => res(r.result); r.onerror = rej; r.readAsDataURL(file); })
      : await file.text();
    this.settings.model.customProp = { name: file.name, format: ext, data };
    this.settings.model.heldItem = 'custom';
    this.avatar.rebuildHeldItem('custom', this.settings.model.customProp);
    this.save();
    this.refreshGui();
    this.toast(`Loaded 3D prop: ${file.name}`);
  }

  triggerParticle(kind = 'hearts') {
    const pos = new THREE.Vector3(0, 22 * this.settings.model.scale, 2);
    this.particles.burst(kind, pos);
    if (kind === 'damage') this.avatar.triggerDamage();
    if (!this.overlay) this.link?.send({ type: 'trigger', action: 'particle', value: kind });
  }

  setExpression(expr) {
    this.settings.face.expression = expr;
    this.save();
    this.refreshGui();
  }

  handleTrigger(m) {
    if (m.action === 'particle') {
      const pos = new THREE.Vector3(0, 22 * this.settings.model.scale, 2);
      this.particles.burst(m.value || 'hearts', pos);
      if (m.value === 'damage') this.avatar.triggerDamage();
    } else if (m.action === 'expression' && !this.overlay) {
      this.setExpression(m.value || 'none');
    } else if (m.action === 'item' && !this.overlay) {
      this.settings.model.heldItem = m.value || 'none';
      this.avatar.rebuildHeldItem(this.settings.model.heldItem, this.settings.model.customProp);
      this.save(); this.refreshGui();
    } else if (m.action === 'emote' && !this.overlay) {
      this.playEmote(m.value);
    } else if (m.action === 'pose' && !this.overlay) {
      this.playPose(m.value);
    } else if (m.action === 'preset' && !this.overlay) {
      this.applyLightingPreset(m.value);
    }
  }

  applyLightingPreset(name) {
    const presets = {
      studio: { exposure: 1.0, ambientColor: '#ffffff', ambientIntensity: 0.5, skyColor: '#b7d4ff', groundColor: '#483b2e', hemiIntensity: 0.4, bg: '#181a20' },
      nether: { exposure: 1.1, ambientColor: '#ff7a45', ambientIntensity: 0.45, skyColor: '#ff5522', groundColor: '#3a0e0a', hemiIntensity: 0.6, bg: '#160908' },
      end: { exposure: 1.05, ambientColor: '#b388ff', ambientIntensity: 0.4, skyColor: '#9c6bff', groundColor: '#1a1026', hemiIntensity: 0.55, bg: '#0c0814' },
      daylight: { exposure: 1.15, ambientColor: '#fff8e8', ambientIntensity: 0.65, skyColor: '#8fd3ff', groundColor: '#5c7a44', hemiIntensity: 0.65, bg: '#1b2733' },
      torchlight: { exposure: 0.95, ambientColor: '#ffb76b', ambientIntensity: 0.3, skyColor: '#ff9442', groundColor: '#261810', hemiIntensity: 0.45, bg: '#110d0a' },
    };
    const p = presets[name];
    if (!p) return;
    Object.assign(this.settings.lighting, {
      exposure: p.exposure, ambientColor: p.ambientColor, ambientIntensity: p.ambientIntensity,
      skyColor: p.skyColor, groundColor: p.groundColor, hemiIntensity: p.hemiIntensity,
    });
    this.settings.scene.bgColor = p.bg;
    this.applyLighting(); this.applyScene(); this.save(); this.refreshGui();
    this.toast(`Applied ${name} lighting preset`);
  }
  status(text, level = 'ok', quiet = false) {
    if (quiet && this._statusText === text) return;
    this._statusText = text;
    $('status-text').textContent = text;
    $('status').className = `hud ${level}`;
  }
  toast(text, error = false) {
    const t = $('toast');
    t.textContent = text;
    t.style.color = error ? '#ff8c96' : '';
    t.classList.add('show');
    clearTimeout(this._toastT);
    this._toastT = setTimeout(() => t.classList.remove('show'), 2600);
  }
}

const app = new App();
window.app = app;
app.init().catch((e) => { console.error(e); document.getElementById('status-text').textContent = `Error: ${e.message}`; });
