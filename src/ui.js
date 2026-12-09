// Broadcast Studio Control Deck (shadcn-inspired, zero-build ES module).
// Preserves the controller API expected by main.js:
//   - gui.controllersRecursive() -> [{ updateDisplay() }]
//   - app.camButton.name(label), app.micButton.name(label)
//   - app.deviceCtrl.options(opts), app.micDeviceCtrl.options(opts)
//   - app.obsStatus(), app.renderLights()

const ICONS = {
  cube: '<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z"/><path d="m3.3 7 8.7 5 8.7-5"/><path d="M12 22V12"/></svg>',
  chevron: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>',
  cam: '<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m16 13 5.223 3.482a.5.5 0 0 0 .777-.416V7.87a.5.5 0 0 0-.752-.432L16 10.5"/><rect x="2" y="6" width="14" height="12" rx="2"/></svg>',
  mic: '<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/></svg>',
};

function el(tag, attrs = {}, children = []) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'class') node.className = v;
    else if (k === 'text') node.textContent = v;
    else if (k === 'html') node.innerHTML = v;
    else if (k.startsWith('on') && typeof v === 'function') node.addEventListener(k.slice(2).toLowerCase(), v);
    else node.setAttribute(k, v);
  }
  for (const c of [].concat(children)) {
    if (c != null) node.append(typeof c === 'string' ? document.createTextNode(c) : c);
  }
  return node;
}

export function buildGui(app) {
  const s = app.settings;
  const controllers = [];
  const rebuild = () => { app.rebuildModel(); app.save(); };
  const relight = () => { app.applyLighting(); app.save(); };
  const rescene = () => { app.applyScene(); app.save(); };
  const save = () => app.save();

  document.getElementById('studio-dock')?.remove();
  const dock = el('aside', { id: 'studio-dock' });

  // ---- Header
  const collapseBtn = el('button', {
    class: 'studio-icon-btn',
    type: 'button',
    title: 'Collapse panel',
    html: ICONS.chevron,
    onClick: () => dock.classList.toggle('collapsed'),
  });

  dock.append(el('div', { class: 'studio-header' }, [
    el('div', { class: 'studio-brand' }, [
      el('div', { class: 'studio-brand-mark', html: ICONS.cube }),
      el('span', { class: 'studio-title', text: 'MCVT Studio' }),
    ]),
    el('div', { style: 'display:flex;align-items:center;gap:6px;' }, [
      el('span', { class: 'studio-kbd', text: 'H hide' }),
      collapseBtn,
    ]),
  ]));

  // ---- Quick Bar (Webcam + Mic)
  const camQuickBtn = el('button', { class: 'st-btn primary', type: 'button', onClick: () => app.toggleCamera() });
  const micQuickBtn = el('button', { class: 'st-btn', type: 'button', onClick: () => app.toggleMic() });
  const setBtnLabel = (btn, icon, text, isStop) => {
    btn.innerHTML = `${icon}<span></span>`;
    btn.querySelector('span').textContent = text.replace(/^[▶■]\s*/, '');
    btn.classList.toggle('danger', !!isStop);
    btn.classList.toggle('primary', !isStop && btn === camQuickBtn);
  };
  setBtnLabel(camQuickBtn, ICONS.cam, 'Start webcam', false);
  setBtnLabel(micQuickBtn, ICONS.mic, 'Start microphone', false);

  app.camButton = {
    name(label) { setBtnLabel(camQuickBtn, ICONS.cam, label, label.includes('Stop')); },
  };
  app.micButton = {
    name(label) { setBtnLabel(micQuickBtn, ICONS.mic, label, label.includes('Stop')); },
  };

  dock.append(el('div', { class: 'studio-quick' }, [camQuickBtn, micQuickBtn]));

  // ---- Tabs
  const tabsDef = [
    { id: 'track', label: 'Track' },
    { id: 'avatar', label: 'Avatar' },
    { id: 'audio', label: 'Audio' },
    { id: 'scene', label: 'Scene' },
    { id: 'output', label: 'Output' },
  ];
  const tabBar = el('div', { class: 'studio-tabs', role: 'tablist' });
  const body = el('div', { class: 'studio-body' });
  const panes = {};

  const activateTab = (id) => {
    for (const b of tabBar.children) b.classList.toggle('active', b.dataset.tab === id);
    for (const [k, p] of Object.entries(panes)) p.classList.toggle('active', k === id);
  };

  for (const t of tabsDef) {
    const btn = el('button', {
      class: 'st-tab',
      type: 'button',
      'data-tab': t.id,
      text: t.label,
      onClick: () => activateTab(t.id),
    });
    tabBar.append(btn);
    const pane = el('div', { class: 'st-pane' });
    panes[t.id] = pane;
    body.append(pane);
  }
  dock.append(tabBar, body);
  activateTab('track');

  // ---- Component Builders
  const section = (pane, title) => {
    const sec = el('section', { class: 'st-section' }, [
      el('div', { class: 'st-section-title', text: title }),
    ]);
    pane.append(sec);
    return sec;
  };

  const addButton = (sec, label, onClick, variant = '') => {
    const b = el('button', { class: `st-btn full ${variant}`.trim(), type: 'button', text: label, onClick });
    sec.append(b);
    return b;
  };

  const addSwitch = (sec, obj, key, label, onChange) => {
    const sw = el('button', {
      class: 'st-switch',
      type: 'button',
      role: 'switch',
      'aria-checked': String(!!obj[key]),
      onClick: () => {
        obj[key] = !obj[key];
        sw.setAttribute('aria-checked', String(!!obj[key]));
        onChange?.(obj[key]);
      },
    });
    sec.append(el('div', { class: 'st-row' }, [el('span', { class: 'st-label', text: label }), sw]));
    controllers.push({ updateDisplay: () => sw.setAttribute('aria-checked', String(!!obj[key])) });
  };

  const addSlider = (sec, obj, key, label, min, max, step, onChange, onFinish) => {
    const fmt = (v) => (step >= 1 ? String(Math.round(v)) : Number(v).toFixed(step < 0.05 ? 2 : 1));
    const valEl = el('span', { class: 'st-val', text: fmt(obj[key]) });
    const input = el('input', {
      class: 'st-range',
      type: 'range',
      min, max, step,
      value: obj[key],
      onInput: () => {
        obj[key] = Number(input.value);
        valEl.textContent = fmt(obj[key]);
        onChange?.(obj[key]);
      },
      onChange: () => {
        obj[key] = Number(input.value);
        valEl.textContent = fmt(obj[key]);
        onFinish?.(obj[key]);
      },
    });
    sec.append(el('div', { class: 'st-slider-wrap' }, [
      el('div', { class: 'st-slider-head' }, [el('span', { class: 'st-label', text: label }), valEl]),
      input,
    ]));
    controllers.push({
      updateDisplay: () => { input.value = obj[key]; valEl.textContent = fmt(obj[key]); },
    });
  };

  const addSelect = (sec, obj, key, label, optsMap, onChange) => {
    const sel = el('select', { class: 'st-select' });
    const populate = (map) => {
      sel.innerHTML = '';
      const entries = Array.isArray(map) ? map.map((v) => [v, v]) : Object.entries(map);
      for (const [name, value] of entries) {
        sel.append(el('option', { value: String(value), text: name }));
      }
      sel.value = String(obj[key] ?? '');
    };
    populate(optsMap);
    sel.addEventListener('change', () => {
      const sample = Object.values(optsMap)[0];
      obj[key] = typeof sample === 'number' ? Number(sel.value) : sel.value;
      onChange?.(obj[key]);
    });
    sec.append(el('div', { class: 'st-row' }, [el('span', { class: 'st-label', text: label }), sel]));
    const ctrl = {
      updateDisplay: () => { sel.value = String(obj[key] ?? ''); },
      options: (nextMap) => { populate(nextMap); return ctrl; },
    };
    controllers.push(ctrl);
    return ctrl;
  };

  const addText = (sec, obj, key, label, onFinish) => {
    const inp = el('input', { class: 'st-input', type: 'text', value: obj[key] ?? '' });
    inp.addEventListener('change', () => { obj[key] = inp.value; onFinish?.(inp.value); });
    sec.append(el('div', { class: 'st-row' }, [el('span', { class: 'st-label', text: label }), inp]));
    controllers.push({ updateDisplay: () => { inp.value = obj[key] ?? ''; } });
  };

  const addColor = (sec, obj, key, label, onChange) => {
    const inp = el('input', { class: 'st-color', type: 'color', value: obj[key] ?? '#ffffff' });
    inp.addEventListener('input', () => { obj[key] = inp.value; onChange?.(inp.value); });
    sec.append(el('div', { class: 'st-row' }, [el('span', { class: 'st-label', text: label }), inp]));
    controllers.push({ updateDisplay: () => { inp.value = obj[key] ?? '#ffffff'; } });
  };

  // ================= TAB 1: TRACK =================
  const tSecCam = section(panes.track, 'Camera & Calibration');
  app.deviceCtrl = addSelect(tSecCam, s.tracking, 'deviceId', 'Camera', { 'Default camera': '' }, () => {
    save();
    if (app.tracker.running) app.startCamera();
    else if (/^\d+$/.test(String(s.tracking.deviceId))) app.link?.send({ type: 'tracker_config', camera: Number(s.tracking.deviceId) });
  });
  addButton(tSecCam, 'Calibrate Neutral Pose', () => app.calibrate(), 'primary');
  addSwitch(tSecCam, s.tracking, 'showPreview', 'Show webcam preview', () => { app.applyScene(); save(); });
  addSelect(tSecCam, s.tracking, 'overlay', 'Tracking overlay', { 'Face outline': 'contours', 'Full mesh': 'mesh', 'Points': 'points', 'Off': 'off' }, save);
  addSelect(tSecCam, s.tracking, 'previewSize', 'Preview size', { Small: 'small', Medium: 'medium', Large: 'large' }, () => { app.applyScene(); save(); });
  addSwitch(tSecCam, s.tracking, 'previewOnStream', 'Keep preview when hidden', () => { app.applyScene(); save(); });
  addSwitch(tSecCam, s.tracking, 'mirror', 'Mirror camera', save);

  const tSecHead = section(panes.track, 'Head & Eyes');
  addSlider(tSecHead, s.tracking, 'smoothing', 'Smoothing', 0, 0.95, 0.01, save);
  addSlider(tSecHead, s.tracking, 'headSensitivity', 'Head sensitivity', 0.2, 2.5, 0.05, save);
  addSlider(tSecHead, s.tracking, 'maxSpeed', 'Max head turn speed', 1, 20, 0.5, save);
  addSlider(tSecHead, s.tracking, 'returnAfter', 'Re-centre after lost (s)', 0, 30, 0.5, save);
  addSlider(tSecHead, s.tracking, 'bodyFollow', 'Body follows head', 0, 0.8, 0.01, save);
  addSlider(tSecHead, s.tracking, 'lean', 'Lean amount', 0, 3, 0.05, save);
  addSlider(tSecHead, s.tracking, 'blinkThreshold', 'Blink threshold', 0.1, 0.9, 0.01, save);
  addSwitch(tSecHead, s.tracking, 'pitchInvert', 'Invert nod', save);
  addSwitch(tSecHead, s.tracking, 'winks', 'Separate eyes (winks)', save);
  addSwitch(tSecHead, s.tracking, 'autoBlink', 'Auto-blink when idle', save);
  addSlider(tSecHead, s.tracking, 'autoBlinkSec', 'Auto-blink interval (s)', 1.5, 10, 0.5, save);

  const tSecArms = section(panes.track, 'Arm & Hand Tracking');
  const reArms = () => { save(); app.applyArms(); };
  addSwitch(tSecArms, s.arms, 'enabled', 'Track arms', reArms);
  addSelect(tSecArms, s.arms, 'quality', 'Body tracker', { 'Lite (fast)': 'lite', 'Full (more accurate)': 'full' }, reArms);
  addSelect(tSecArms, s.arms, 'aim', 'Rigid arm aim', { 'Shoulder -> wrist': 'wrist', 'Shoulder -> elbow': 'elbow' }, save);
  addSwitch(tSecArms, s.arms, 'handTwist', 'Hand twists arm', save);
  addSlider(tSecArms, s.arms, 'twistAmount', 'Twist amount', 0, 1.5, 0.05, save);
  addSlider(tSecArms, s.arms, 'twistOffset', 'Twist offset (deg)', -180, 180, 5, save);
  addSlider(tSecArms, s.arms, 'depth', 'Forward/back reach', 0, 1.5, 0.05, save);
  addSlider(tSecArms, s.arms, 'smoothing', 'Arm smoothing', 0, 0.95, 0.01, save);
  addSlider(tSecArms, s.arms, 'minVisibility', 'Visibility needed', 0.2, 0.95, 0.01, save);

  // ================= TAB 2: AVATAR =================
  const aSecSkin = section(panes.avatar, 'Skin');
  addButton(aSecSkin, 'Upload Skin PNG', () => app.pickSkinFile());
  addText(aSecSkin, s.skin, 'username', 'Minecraft username', save);
  addButton(aSecSkin, 'Load Skin from Username', () => app.loadUsername());
  addSelect(aSecSkin, s.skin, 'arms', 'Arm width', { 'Auto-detect': 'auto', 'Classic (4px)': 'classic', 'Slim (3px)': 'slim' }, rebuild);
  addButton(aSecSkin, 'Use Built-in Skin', () => app.resetSkin());

  const aSecModel = section(panes.avatar, 'Model & Expressions');
  addButton(aSecModel, 'Open Face Pixel Editor', () => app.editor.toggle(true), 'primary');
  addSelect(aSecModel, s.face, 'expression', 'Expression (keys 0-4)', {
    None: 'none', Happy: 'happy', Angry: 'angry', Surprised: 'surprised', Sunglasses: 'sunglasses',
  }, save);
  addSelect(aSecModel, s.model, 'heldItem', 'Held prop (right hand)', {
    None: 'none',
    'Coffee Mug': 'coffee',
    Smartphone: 'phone',
    'Diamond Sword': 'sword',
    'Diamond Pickaxe': 'pickaxe',
    'Studio Mic': 'mic',
    Torch: 'torch',
    'Custom 3D Model': 'custom',
  }, () => { app.avatar.rebuildHeldItem(s.model.heldItem, s.model.customProp); save(); });
  const propInput = el('input', { type: 'file', accept: '.glb,.gltf,.obj,.json', style: 'display:none;' });
  propInput.addEventListener('change', () => {
    const f = propInput.files[0];
    if (f) app.loadCustomPropFile(f);
    propInput.value = '';
  });
  aSecModel.append(propInput);
  addButton(aSecModel, 'Upload Custom Prop (.glb / .obj / .json)', () => propInput.click());
  addSwitch(aSecModel, s.model, 'cape', 'Dynamic back cape', () => { app.avatar.rebuildCape(s.model.cape); save(); });
  aSecModel.append(el('div', { style: 'display:grid;grid-template-columns:1fr 1fr;gap:6px;' }, [
    el('button', { class: 'st-btn', type: 'button', text: 'Burst Hearts (5)', onClick: () => app.triggerParticle('hearts') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Burst Notes (6)', onClick: () => app.triggerParticle('notes') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Redstone Sparks', onClick: () => app.triggerParticle('redstone') }),
    el('button', { class: 'st-btn danger', type: 'button', text: 'Damage Hit (7)', onClick: () => app.triggerParticle('damage') }),
  ]));
  addSlider(aSecModel, s.model, 'voxelSize', 'Voxel size', 0.3, 1, 0.01, () => app.rebuildModel(), rebuild);
  addSwitch(aSecModel, s.model, 'showOuter', 'Outer layer (hat/jacket)', rebuild);
  addSelect(aSecModel, s.model, 'outerStyle', 'Outer layer style', { '3D voxels': 'voxel', 'Flat (vanilla)': 'flat' }, rebuild);
  addSlider(aSecModel, s.model, 'outerThickness', 'Outer layer depth', 0.25, 2, 0.05, () => app.rebuildModel(), rebuild);
  addSelect(aSecModel, s.model, 'shading', 'Shading', { Lit: 'lit', 'Unlit (flat)': 'unlit' }, rebuild);
  addSlider(aSecModel, s.model, 'roughness', 'Surface roughness', 0, 1, 0.01, rebuild);
  addSwitch(aSecModel, s.model, 'showLegs', 'Show legs', rebuild);
  addSwitch(aSecModel, s.model, 'elbows', 'Bendable elbows', rebuild);
  addSlider(aSecModel, s.model, 'elbowRow', 'Elbow joint row', 1, 10, 1, rebuild);
  addSlider(aSecModel, s.model, 'scale', 'Model scale', 0.3, 3, 0.01, rebuild);

  const aSecAnim = section(panes.avatar, 'Idle Animation');
  addSlider(aSecAnim, s.animation, 'breathing', 'Breathing', 0, 3, 0.05, save);
  addSlider(aSecAnim, s.animation, 'idleSway', 'Arm sway', 0, 3, 0.05, save);
  addSlider(aSecAnim, s.animation, 'talkBob', 'Talking head bob', 0, 3, 0.05, save);
  addSlider(aSecAnim, s.animation, 'elbowBend', 'Resting elbow bend (deg)', 0, 120, 1, save);

  const aSecEmotes = section(panes.avatar, 'Poses, Emotes & Stream Deck');
  aSecEmotes.append(el('div', { style: 'display:grid;grid-template-columns:1fr 1fr;gap:6px;' }, [
    el('button', { class: 'st-btn primary', type: 'button', text: 'Sip Coffee (8)', onClick: () => app.playEmote('coffee_sip') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Wave (9)', onClick: () => app.playEmote('wave') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Check Phone', onClick: () => app.playEmote('phone_check') }),
    el('button', {
      class: 'st-btn',
      type: 'button',
      text: 'Copy Coffee SD URL',
      onClick: () => {
        const url = `${location.origin}/api/trigger?action=emote&value=coffee_sip`;
        navigator.clipboard?.writeText(url);
        app.toast('Copied Stream Deck URL');
      },
    }),
  ]));

  const poseListEl = el('div', { style: 'display:flex;flex-direction:column;gap:6px;margin-top:4px;' });
  const renderPoseList = () => {
    poseListEl.innerHTML = '';
    const poses = s.emotes?.poses || [];
    if (!poses.length) {
      poseListEl.append(el('div', { style: 'font-size:11px;opacity:0.65;', text: 'No recorded poses yet. Click Record Pose below!' }));
      return;
    }
    for (const p of poses) {
      const row = el('div', { style: 'display:flex;gap:4px;align-items:center;' }, [
        el('button', { class: 'st-btn', style: 'flex:1;text-align:left;', type: 'button', text: `${p.name}${p.hotkey ? ` [${p.hotkey.toUpperCase()}]` : ''}`, onClick: () => app.playPose(p.id) }),
        el('button', {
          class: 'st-btn',
          type: 'button',
          title: 'Copy Stream Deck URL',
          text: 'SD',
          onClick: () => {
            navigator.clipboard?.writeText(`${location.origin}/api/trigger?action=pose&value=${encodeURIComponent(p.name)}`);
            app.toast(`Copied Stream Deck URL for ${p.name}`);
          },
        }),
        el('button', {
          class: 'st-btn danger',
          type: 'button',
          title: 'Delete pose',
          text: '×',
          onClick: () => {
            s.emotes.poses = s.emotes.poses.filter((x) => x.id !== p.id);
            save();
            renderPoseList();
          },
        }),
      ]);
      poseListEl.append(row);
    }
  };

  const recBtn = el('button', { class: 'st-btn primary', type: 'button', text: 'Record Pose Clip (max 10s)' });
  recBtn.addEventListener('click', () => {
    if (!app.emotes.recording) {
      app.emotes.startRecording();
      recBtn.textContent = 'Stop & Save Pose...';
      recBtn.classList.add('danger');
      app.toast('Recording live pose... move head/arms, then click Stop');
    } else {
      const clip = app.emotes.stopRecording();
      recBtn.textContent = 'Record Pose Clip (max 10s)';
      recBtn.classList.remove('danger');
      if (!clip.frames.length) return app.toast('No pose frames captured', 'warn');
      const name = prompt('Name this pose (e.g. "Drink Coffee", "Salute"):', `Pose ${(s.emotes.poses?.length || 0) + 1}`);
      if (!name) return;
      const hotkey = (prompt('Optional keyboard hotkey (e.g. f, g, F1, or leave blank):', '') || '').trim();
      s.emotes ||= { poses: [], custom: [] };
      s.emotes.poses.push({ id: `pose_${Date.now()}`, name: name.trim(), hotkey, duration: clip.duration, frames: clip.frames });
      save();
      renderPoseList();
      app.toast(`Saved pose "${name.trim()}" (${clip.duration}s)`);
    }
  });
  aSecEmotes.append(recBtn, poseListEl);
  renderPoseList();

  const aSecTag = section(panes.avatar, 'Nametag');
  addSwitch(aSecTag, s.nametag, 'enabled', 'Show nametag', save);
  addText(aSecTag, s.nametag, 'text', 'Override text', save);
  addSelect(aSecTag, s.nametag, 'mode', 'Attach mode', {
    'Static (billboard)': 'static',
    'Rotate (yaw only)': 'rotate',
    'Flat 3D (attached)': 'flat3d',
  }, save);
  addSelect(aSecTag, s.nametag, 'font', 'Font', { Minecraft: 'minecraft', Clean: 'clean' }, save);
  addSlider(aSecTag, s.nametag, 'scale', 'Size', 0.3, 3, 0.05, save);
  addSlider(aSecTag, s.nametag, 'offsetY', 'Height above head', 0, 24, 0.5, save);
  addSlider(aSecTag, s.nametag, 'fontSize', 'Text sharpness', 16, 128, 1, save);
  addColor(aSecTag, s.nametag, 'color', 'Text colour', save);
  addColor(aSecTag, s.nametag, 'bgColor', 'Background colour', save);
  addSlider(aSecTag, s.nametag, 'bgAlpha', 'Background opacity', 0, 1, 0.01, save);
  addSwitch(aSecTag, s.nametag, 'shadow', 'Text drop shadow', save);

  // ================= TAB 3: AUDIO =================
  const mSec = section(panes.audio, 'Mouth Gate');
  addSelect(mSec, s.audio, 'source', 'Mouth source', {
    'Mic or face (either opens it)': 'either',
    'Mic and face must agree': 'both',
    'Microphone only': 'mic',
    'Face tracking only': 'face',
  }, save);
  app.micDeviceCtrl = addSelect(mSec, s.audio, 'deviceId', 'Microphone', { 'Default microphone': '' }, () => { save(); if (app.mic.running) app.startMic(); });
  addSlider(mSec, s.audio, 'gain', 'Mic boost (dB)', -20, 30, 0.5, save);
  addSlider(mSec, s.audio, 'quietDb', 'Talking threshold (dB)', -90, -5, 0.5, save);
  addSlider(mSec, s.audio, 'loudDb', 'Loud threshold (dB)', -80, 0, 0.5, save);
  addSlider(mSec, s.audio, 'faceQuiet', 'Face talking threshold', 0.02, 0.9, 0.01, save);
  addSlider(mSec, s.audio, 'faceLoud', 'Face wide-open threshold', 0.05, 1, 0.01, save);
  addSlider(mSec, s.audio, 'holdMs', 'Keep mouth open (ms)', 0, 500, 10, save);
  addSwitch(mSec, s.audio, 'noiseSuppression', 'Noise suppression', () => { save(); if (app.mic.running) app.startMic(); });

  // ================= TAB 4: SCENE =================
  const scSec = section(panes.scene, 'Background & Camera');
  addSelect(scSec, s.scene, 'background', 'Background', { 'Solid colour': 'color', 'Image / video': 'image', 'Green screen': 'green', Transparent: 'transparent' }, (v) => {
    rescene();
    if (v === 'image' && !app.bg.hasSource(s.scene)) app.pickBackgroundFile();
  });
  addColor(scSec, s.scene, 'bgColor', 'Background colour', rescene);
  addButton(scSec, 'Upload Background Image / Video', () => app.pickBackgroundFile());
  addText(scSec, s.scene, 'bgUrl', 'Image URL', save);
  addButton(scSec, 'Apply Image URL', () => app.useBackgroundUrl());
  addSelect(scSec, s.scene, 'bgFit', 'Image fit', { Fill: 'cover', Fit: 'contain', Stretch: 'stretch', Centre: 'center', Tile: 'tile' }, rescene);
  addSlider(scSec, s.scene, 'bgBlur', 'Image blur', 0, 30, 0.5, rescene);
  addSlider(scSec, s.scene, 'bgDim', 'Image darken', 0, 0.9, 0.01, rescene);
  addButton(scSec, 'Remove Background Image', () => app.removeBackground());
  addSwitch(scSec, s.scene, 'floor', 'Floor shadow', rescene);
  addSlider(scSec, s.scene, 'fov', 'Field of view', 10, 70, 1, rescene);
  addSlider(scSec, s.scene, 'offsetX', 'Frame offset X (px)', -400, 400, 5, rescene);
  addSlider(scSec, s.scene, 'offsetY', 'Frame offset Y (px)', -300, 300, 5, rescene);
  addSwitch(scSec, s.scene, 'damping', 'Smooth orbit damping', rescene);
  addSwitch(scSec, s.scene, 'autoRotate', 'Turntable auto-rotate', rescene);
  addSlider(scSec, s.scene, 'autoRotateSpeed', 'Turntable speed', 0.2, 6, 0.2, rescene);
  addSwitch(scSec, s.scene, 'lockCamera', 'Lock camera', rescene);
  scSec.append(el('div', { class: 'st-btn-grid' }, [
    el('button', { class: 'st-btn', type: 'button', text: 'Head', onClick: () => app.setView('head') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Upper', onClick: () => app.setView('upper') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Full', onClick: () => app.setView('full') }),
    el('button', { class: 'st-btn', type: 'button', text: '3/4 Left', onClick: () => app.setView('threeQuarterL') }),
    el('button', { class: 'st-btn', type: 'button', text: '3/4 Right', onClick: () => app.setView('threeQuarterR') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Profile', onClick: () => app.setView('sideL') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Low Hero', onClick: () => app.setView('lowHero') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Shoulder', onClick: () => app.setView('overShoulder') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Reset (R)', onClick: () => { s.scene.offsetX = 0; s.scene.offsetY = 0; app.setView('upper'); rescene(); app.refreshGui(); } }),
  ]));

  const lSec = section(panes.scene, 'Lighting');
  lSec.append(el('div', { class: 'st-btn-grid' }, [
    el('button', { class: 'st-btn', type: 'button', text: 'Studio', onClick: () => app.applyLightingPreset('studio') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Nether', onClick: () => app.applyLightingPreset('nether') }),
    el('button', { class: 'st-btn', type: 'button', text: 'End Void', onClick: () => app.applyLightingPreset('end') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Daylight', onClick: () => app.applyLightingPreset('daylight') }),
    el('button', { class: 'st-btn', type: 'button', text: 'Torch', onClick: () => app.applyLightingPreset('torchlight') }),
  ]));
  addSlider(lSec, s.lighting, 'exposure', 'Exposure', 0.2, 2.5, 0.01, relight);
  addColor(lSec, s.lighting, 'ambientColor', 'Ambient colour', relight);
  addSlider(lSec, s.lighting, 'ambientIntensity', 'Ambient intensity', 0, 3, 0.01, relight);
  addColor(lSec, s.lighting, 'skyColor', 'Sky colour', relight);
  addColor(lSec, s.lighting, 'groundColor', 'Ground bounce colour', relight);
  addSlider(lSec, s.lighting, 'hemiIntensity', 'Sky/ground intensity', 0, 3, 0.01, relight);
  addSwitch(lSec, s.lighting, 'shadows', 'Shadows', relight);
  addSwitch(lSec, s.lighting, 'showHelpers', 'Show light positions', relight);
  const lightsWrap = el('div', { style: 'display:flex;flex-direction:column;gap:8px;' });
  const addLight = (type) => {
    s.lighting.lights.push({
      name: `${type === 'point' ? 'Point' : 'Directional'} light ${s.lighting.lights.length + 1}`,
      type,
      color: '#ffffff',
      intensity: type === 'point' ? 1.5 : 1,
      x: 20, y: 30, z: 30,
      castShadow: false,
      range: 0,
    });
    relight();
    app.renderLights();
  };
  lSec.append(el('div', { style: 'display:grid;grid-template-columns:1fr 1fr;gap:6px;' }, [
    el('button', { class: 'st-btn', type: 'button', text: '+ Directional', onClick: () => addLight('directional') }),
    el('button', { class: 'st-btn', type: 'button', text: '+ Point', onClick: () => addLight('point') }),
  ]), lightsWrap);

  app.renderLights = () => {
    lightsWrap.innerHTML = '';
    s.lighting.lights.forEach((l, i) => {
      if (l.enabled === undefined) l.enabled = true;
      const box = el('div', { style: 'padding:8px 10px;border-radius:8px;border:1px solid var(--border-subtle);background:rgba(0,0,0,0.2);display:flex;flex-direction:column;gap:6px;' });
      box.append(el('div', { class: 'st-row' }, [
        el('span', { class: 'st-label', style: 'color:var(--text-primary);font-weight:500;', text: l.name }),
        el('button', { class: 'st-btn danger', style: 'height:24px;padding:0 8px;', type: 'button', text: 'Remove', onClick: () => { s.lighting.lights.splice(i, 1); relight(); app.renderLights(); } }),
      ]));
      addSwitch(box, l, 'enabled', 'Enabled', relight);
      addColor(box, l, 'color', 'Colour', relight);
      addSlider(box, l, 'intensity', 'Intensity', 0, 6, 0.01, relight);
      addSlider(box, l, 'x', 'Position X', -100, 100, 0.5, relight);
      addSlider(box, l, 'y', 'Position Y', -20, 120, 0.5, relight);
      addSlider(box, l, 'z', 'Position Z', -100, 100, 0.5, relight);
      addSwitch(box, l, 'castShadow', 'Cast shadow', relight);
      if (l.type === 'point') addSlider(box, l, 'range', 'Range (0 = inf)', 0, 200, 1, relight);
      lightsWrap.append(box);
    });
  };
  app.renderLights();

  // ================= TAB 5: OUTPUT (OBS, PERF, SETTINGS) =================
  const oSec = section(panes.output, 'OBS Browser Source');
  const obsBadge = el('span', { class: 'st-badge', text: 'not connected' });
  oSec.append(el('div', { class: 'st-row' }, [el('span', { class: 'st-label', text: 'Overlay link' }), obsBadge]));
  app.obsStatus = () => {
    const connected = !!app.link?.connected;
    const count = app.overlays || 0;
    obsBadge.textContent = !connected ? 'server offline' : count ? `${count} connected` : 'none connected';
    obsBadge.classList.toggle('ok', connected && count > 0);
  };
  oSec.append(el('div', { class: 'st-row' }, [
    el('span', { class: 'st-label', text: 'Source URL' }),
    el('input', { class: 'st-input mono', type: 'text', value: app.overlayUrl, disabled: 'true' }),
  ]));
  addButton(oSec, 'Copy Overlay URL', () => app.copyOverlayUrl(), 'primary');
  oSec.append(el('div', { style: 'display:grid;grid-template-columns:1fr 1fr;gap:6px;' }, [
    el('button', { class: 'st-btn', type: 'button', text: 'Copy Head-Cam', onClick: () => navigator.clipboard?.writeText(`${app.overlayUrl}?view=head`).then(() => app.toast('Copied Head-Cam OBS URL')) }),
    el('button', { class: 'st-btn', type: 'button', text: 'Copy Full-Body', onClick: () => navigator.clipboard?.writeText(`${app.overlayUrl}?view=full`).then(() => app.toast('Copied Full-Body OBS URL')) }),
    el('button', { class: 'st-btn', type: 'button', text: 'Copy 3/4 Left', onClick: () => navigator.clipboard?.writeText(`${app.overlayUrl}?view=threeQuarterL`).then(() => app.toast('Copied 3/4 Left OBS URL')) }),
    el('button', { class: 'st-btn', type: 'button', text: 'Copy 3/4 Right', onClick: () => navigator.clipboard?.writeText(`${app.overlayUrl}?view=threeQuarterR`).then(() => app.toast('Copied 3/4 Right OBS URL')) }),
  ]));
  addSwitch(oSec, s.obs, 'transparent', 'Transparent background in OBS', save);

  const pSec = section(panes.output, 'Performance');
  const restartCam = () => { save(); if (app.tracker.running) app.startCamera(); };
  const perf = () => { app.applyPerf(); save(); };
  addSwitch(pSec, s.perf, 'showFps', 'Show FPS counter', perf);
  addButton(pSec, 'Apply Fast Preset', () => app.fastPreset());
  addSelect(pSec, s.perf, 'cameraFps', 'Webcam FPS', { '30 fps': 30, '60 fps': 60 }, restartCam);
  addSelect(pSec, s.perf, 'cameraRes', 'Webcam resolution', { '640x480 (faster)': '480p', '1280x720': '720p' }, restartCam);
  addSelect(pSec, s.perf, 'bodyEvery', 'Arm tracking rate', { 'Every frame': 1, 'Every 2nd frame': 2, 'Every 3rd frame': 3 }, perf);
  addSlider(pSec, s.perf, 'renderScale', 'Render scale', 0.25, 1, 0.05, perf);
  addSelect(pSec, s.perf, 'maxFps', 'Max render FPS', { 'Match display': 0, '60 fps': 60, '30 fps': 30 }, perf);
  addSelect(pSec, s.perf, 'shadowSize', 'Shadow quality', { 'Low (512)': 512, 'Medium (1024)': 1024, 'High (2048)': 2048, 'Ultra (4096)': 4096 }, relight);

  const cfgSec = section(panes.output, 'Configuration');
  const saveSlot = (n) => {
    localStorage.setItem(`mcvt.profile.${n}`, JSON.stringify(app.settings));
    app.toast(`Saved Profile ${n}`);
  };
  const loadSlot = (n) => {
    const raw = localStorage.getItem(`mcvt.profile.${n}`);
    if (!raw) return app.toast(`Profile ${n} is empty`, true);
    try {
      Object.assign(app.settings, JSON.parse(raw));
      app.saveAndReload();
    } catch { app.toast(`Profile ${n} is invalid`, true); }
  };
  cfgSec.append(el('div', { class: 'st-btn-grid' }, [
    el('button', { class: 'st-btn', type: 'button', text: 'Save P1', onClick: () => saveSlot(1) }),
    el('button', { class: 'st-btn', type: 'button', text: 'Save P2', onClick: () => saveSlot(2) }),
    el('button', { class: 'st-btn', type: 'button', text: 'Save P3', onClick: () => saveSlot(3) }),
    el('button', { class: 'st-btn', type: 'button', text: 'Load P1', onClick: () => loadSlot(1) }),
    el('button', { class: 'st-btn', type: 'button', text: 'Load P2', onClick: () => loadSlot(2) }),
    el('button', { class: 'st-btn', type: 'button', text: 'Load P3', onClick: () => loadSlot(3) }),
  ]));
  addButton(cfgSec, 'Export Settings JSON', () => app.exportSettings());
  addButton(cfgSec, 'Import Settings JSON', () => app.importSettings());
  addButton(cfgSec, 'Reset All Settings', () => app.resetAll(), 'danger');

  document.body.append(dock);

  return {
    controllersRecursive: () => controllers,
  };
}
