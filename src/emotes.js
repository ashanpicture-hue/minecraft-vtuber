import * as THREE from 'three';

const _qa = new THREE.Quaternion();
const _qb = new THREE.Quaternion();
const _qc = new THREE.Quaternion();
const _euler = new THREE.Euler(0, 0, 0, 'YXZ');

function armFromEuler(rx, ry, rz, ex = 0, ey = 0, ez = 0, seen = true) {
  const q = new THREE.Quaternion().setFromEuler(_euler.set(rx, ry, rz, 'YXZ')).toArray();
  const qe = new THREE.Quaternion().setFromEuler(_euler.set(ex, ey, ez, 'YXZ')).toArray();
  return { q, qe, w: 0, seen };
}

function defaultArm() {
  return { q: [0, 0, 0, 1], qe: [0, 0, 0, 1], w: 0, seen: false };
}

export const BUILTIN_EMOTES = {
  coffee_sip: {
    id: 'coffee_sip',
    name: 'Sip Coffee',
    hotkey: '8',
    duration: 2.8,
    item: 'coffee',
    expr: 'happy',
    particle: null,
    sample(t) {
      // Smooth raise -> sip hold -> lower
      const lift = t < 0.7 ? t / 0.7 : t > 2.1 ? (2.8 - t) / 0.7 : 1;
      const s = lift * lift * (3 - 2 * lift);
      const sip = t > 0.8 && t < 2.0 ? Math.sin((t - 0.8) / 1.2 * Math.PI) : 0;
      return {
        headYaw: -0.08 * s,
        headPitch: -0.18 * sip + 0.05 * s,
        headRoll: 0.06 * s,
        lean: 0.03 * s,
        blinkL: sip > 0.35 ? 1 : 0,
        blinkR: sip > 0.35 ? 1 : 0,
        arms: {
          right: armFromEuler(-1.25 * s - 0.25 * sip, 0.38 * s, 0.15 * s, -0.85 * s, 0, 0, true),
          left: defaultArm(),
        },
      };
    },
  },
  wave: {
    id: 'wave',
    name: 'Wave',
    hotkey: '9',
    duration: 2.4,
    item: null,
    expr: 'happy',
    particle: 'hearts',
    sample(t) {
      const env = t < 0.35 ? t / 0.35 : t > 2.05 ? (2.4 - t) / 0.35 : 1;
      const s = env * env * (3 - 2 * env);
      const wag = Math.sin(t * 14) * 0.32 * s;
      return {
        headYaw: 0.08 * s,
        headPitch: 0.05 * s,
        headRoll: -0.1 * s,
        lean: 0.04 * s,
        blinkL: 0,
        blinkR: 0,
        arms: {
          right: armFromEuler(-2.3 * s, 0.15 * s, -0.45 * s + wag, -0.55 * s, 0, wag * 0.6, true),
          left: defaultArm(),
        },
      };
    },
  },
  phone_check: {
    id: 'phone_check',
    name: 'Check Phone',
    hotkey: '',
    duration: 2.8,
    item: 'phone',
    expr: 'none',
    particle: null,
    sample(t) {
      const env = t < 0.5 ? t / 0.5 : t > 2.3 ? (2.8 - t) / 0.5 : 1;
      const s = env * env * (3 - 2 * env);
      return {
        headYaw: -0.12 * s,
        headPitch: -0.32 * s,
        headRoll: 0.04 * s,
        lean: 0.05 * s,
        blinkL: 0,
        blinkR: 0,
        arms: {
          right: armFromEuler(-0.95 * s, 0.32 * s, 0.1 * s, -0.75 * s, 0, 0, true),
          left: defaultArm(),
        },
      };
    },
  },
};

function packArm(a) {
  if (!a) return defaultArm();
  return {
    q: Array.isArray(a.q) ? a.q.slice() : a.q.toArray(),
    qe: Array.isArray(a.qe) ? a.qe.slice() : a.qe.toArray(),
    w: +(a.w || 0).toFixed(3),
    seen: !!a.seen,
  };
}

export function packPoseFrame(t, pose) {
  return {
    t: +t.toFixed(3),
    headYaw: +(pose.headYaw || 0).toFixed(4),
    headPitch: +(pose.headPitch || 0).toFixed(4),
    headRoll: +(pose.headRoll || 0).toFixed(4),
    lean: +(pose.lean || 0).toFixed(4),
    blinkL: +(pose.blinkL || 0).toFixed(3),
    blinkR: +(pose.blinkR || 0).toFixed(3),
    arms: {
      left: packArm(pose.arms?.left),
      right: packArm(pose.arms?.right),
    },
  };
}

function lerpNum(a, b, t) {
  return a + (b - a) * t;
}

function lerpArm(a, b, t) {
  if (!a?.seen && !b?.seen) return defaultArm();
  const qa = _qa.fromArray(a?.q || [0, 0, 0, 1]);
  const qb = _qb.fromArray(b?.q || [0, 0, 0, 1]);
  const q = _qc.slerpQuaternions(qa, qb, t).toArray();
  const qea = _qa.fromArray(a?.qe || [0, 0, 0, 1]);
  const qeb = _qb.fromArray(b?.qe || [0, 0, 0, 1]);
  const qe = _qc.slerpQuaternions(qea, qeb, t).toArray();
  return { q, qe, w: lerpNum(a?.w || 0, b?.w || 0, t), seen: !!(a?.seen || b?.seen) };
}

function sampleClip(frames, t) {
  if (!frames?.length) return null;
  if (frames.length === 1 || t <= frames[0].t) return frames[0];
  const last = frames[frames.length - 1];
  if (t >= last.t) return last;
  for (let i = 0; i < frames.length - 1; i++) {
    const a = frames[i], b = frames[i + 1];
    if (t >= a.t && t <= b.t) {
      const span = Math.max(0.001, b.t - a.t);
      const alpha = (t - a.t) / span;
      return {
        headYaw: lerpNum(a.headYaw, b.headYaw, alpha),
        headPitch: lerpNum(a.headPitch, b.headPitch, alpha),
        headRoll: lerpNum(a.headRoll, b.headRoll, alpha),
        lean: lerpNum(a.lean, b.lean, alpha),
        blinkL: lerpNum(a.blinkL, b.blinkL, alpha),
        blinkR: lerpNum(a.blinkR, b.blinkR, alpha),
        arms: {
          left: lerpArm(a.arms?.left, b.arms?.left, alpha),
          right: lerpArm(a.arms?.right, b.arms?.right, alpha),
        },
      };
    }
  }
  return last;
}

function blendArm(liveArm, emoteArm, w) {
  if (!emoteArm?.seen) return liveArm;
  const la = liveArm?.seen ? liveArm : defaultArm();
  const qa = _qa.copy(la.q instanceof THREE.Quaternion ? la.q : _qa.fromArray(la.q || [0, 0, 0, 1]));
  const qb = _qb.fromArray(emoteArm.q);
  const q = new THREE.Quaternion().slerpQuaternions(qa, qb, w);
  const qea = liveArm?.seen ? (la.qe instanceof THREE.Quaternion ? la.qe : new THREE.Quaternion().fromArray(la.qe || [0, 0, 0, 1])) : new THREE.Quaternion();
  const qeb = _qb.fromArray(emoteArm.qe);
  const qe = new THREE.Quaternion().slerpQuaternions(qea, qeb, w);
  return { q, qe, w: lerpNum(la.w || 0, emoteArm.w || 0, w), seen: true };
}

export class EmoteManager {
  constructor() {
    this.recording = false;
    this.recordStart = 0;
    this.lastRecordAt = 0;
    this.recordedFrames = [];
    this.active = null; // { name, startAt, duration, sample, expr, item, prevItem, prevExpr, particleFired, particle }
  }

  startRecording() {
    this.recording = true;
    this.recordStart = performance.now();
    this.lastRecordAt = 0;
    this.recordedFrames = [];
  }

  recordFrame(pose, now) {
    if (!this.recording) return;
    const elapsed = (now - this.recordStart) / 1000;
    if (elapsed > 10) {
      this.stopRecording();
      return;
    }
    if (now - this.lastRecordAt < 33) return; // ~30fps
    this.lastRecordAt = now;
    this.recordedFrames.push(packPoseFrame(elapsed, pose));
  }

  stopRecording() {
    this.recording = false;
    const frames = this.recordedFrames;
    this.recordedFrames = [];
    const duration = frames.length > 1 ? Math.max(1.2, frames[frames.length - 1].t) : 2.0;
    return { duration: +duration.toFixed(2), frames };
  }

  playBuiltin(id, app) {
    const def = BUILTIN_EMOTES[id];
    if (!def) return false;
    this.startPlayback({
      name: def.name,
      duration: def.duration,
      sample: def.sample,
      expr: def.expr,
      item: def.item,
      particle: def.particle,
    }, app);
    return true;
  }

  playPose(poseEntry, app) {
    if (!poseEntry?.frames?.length) return false;
    const dur = Math.max(1.2, poseEntry.duration || 2.0);
    this.startPlayback({
      name: poseEntry.name,
      duration: dur,
      sample: (t) => sampleClip(poseEntry.frames, t),
      expr: null,
      item: null,
      particle: null,
    }, app);
    return true;
  }

  playCustomEmote(emoteEntry, poses, app) {
    if (!emoteEntry) return false;
    const poseEntry = poses?.find((p) => p.id === emoteEntry.poseId || p.name === emoteEntry.poseId);
    const dur = Math.max(1.2, emoteEntry.duration || poseEntry?.duration || 2.5);
    this.startPlayback({
      name: emoteEntry.name,
      duration: dur,
      sample: poseEntry ? (t) => sampleClip(poseEntry.frames, t) : () => null,
      expr: emoteEntry.expr && emoteEntry.expr !== 'keep' ? emoteEntry.expr : null,
      item: emoteEntry.item && emoteEntry.item !== 'keep' ? emoteEntry.item : null,
      particle: emoteEntry.particle && emoteEntry.particle !== 'none' ? emoteEntry.particle : null,
    }, app);
    return true;
  }

  startPlayback(cfg, app) {
    const prevItem = this.active ? this.active.prevItem : app.settings.model.heldItem;
    const prevExpr = this.active ? this.active.prevExpr : app.settings.face.expression;
    this.active = {
      ...cfg,
      startAt: performance.now(),
      prevItem,
      prevExpr,
      particleFired: false,
    };
    if (cfg.item && app.settings.model.heldItem !== cfg.item) {
      app.settings.model.heldItem = cfg.item;
      app.avatar.rebuildHeldItem(cfg.item, app.settings.model.customProp);
    }
    if (cfg.expr) {
      app.settings.face.expression = cfg.expr;
    }
    if (cfg.particle) {
      app.triggerParticle(cfg.particle);
      this.active.particleFired = true;
    }
  }

  update(now, livePose, app) {
    if (!this.active) return livePose;
    const t = (now - this.active.startAt) / 1000;
    if (t >= this.active.duration) {
      const { prevItem, prevExpr, item, expr } = this.active;
      this.active = null;
      if (item && app.settings.model.heldItem !== prevItem) {
        app.settings.model.heldItem = prevItem;
        app.avatar.rebuildHeldItem(prevItem, app.settings.model.customProp);
      }
      if (expr && app.settings.face.expression !== prevExpr) {
        app.settings.face.expression = prevExpr;
      }
      return livePose;
    }

    const sample = this.active.sample?.(t);
    if (!sample) return livePose;

    const fade = 0.25;
    let w = 1;
    if (t < fade) w = t / fade;
    else if (t > this.active.duration - fade) w = (this.active.duration - t) / fade;
    w = Math.max(0, Math.min(1, w * w * (3 - 2 * w)));

    return {
      ...livePose,
      headYaw: lerpNum(livePose.headYaw || 0, sample.headYaw || 0, w),
      headPitch: lerpNum(livePose.headPitch || 0, sample.headPitch || 0, w),
      headRoll: lerpNum(livePose.headRoll || 0, sample.headRoll || 0, w),
      lean: lerpNum(livePose.lean || 0, sample.lean || 0, w),
      blinkL: Math.max(livePose.blinkL || 0, (sample.blinkL || 0) * w),
      blinkR: Math.max(livePose.blinkR || 0, (sample.blinkR || 0) * w),
      expr: this.active.expr || livePose.expr,
      arms: {
        left: blendArm(livePose.arms?.left, sample.arms?.left, w),
        right: blendArm(livePose.arms?.right, sample.arms?.right, w),
      },
    };
  }
}
