// Expression faces. Each expression is an 8×8 "patch" over the front of the head:
// null = keep the skin's pixel, '#rrggbb' = paint this colour there.
// Patches are applied to whichever layer is visible at that pixel (outer layer wins),
// then the head is rebuilt from the patched skin, so they work in every render style.

export const FACE_STATES = [
  { id: 'neutral',    label: '😐 Normal',      help: 'Always applied. Change your default face here without editing the skin file.' },
  { id: 'blink',      label: '😑 Eyes closed', help: 'Shown when you blink. The left half of the grid is one eye and the right half is the other, so winks work.' },
  { id: 'mouthQuiet', label: '🙂 Talking',     help: 'Shown while the microphone hears you talking.' },
  { id: 'mouthLoud',  label: '😮 Loud',        help: 'Shown when you are loud. Leave it empty to reuse the Talking face.' },
];

export const emptyPatch = () => Array(64).fill(null);
export const isEmpty = (p) => !p || p.every((v) => !v);

const hexToRgb = (h) => [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)];
export const rgbToHex = (r, g, b) => '#' + [r, g, b].map((v) => Math.round(v).toString(16).padStart(2, '0')).join('');

function texel(data, x, y) {
  const k = (y * data.width + x) * 4;
  return [data.data[k], data.data[k + 1], data.data[k + 2], data.data[k + 3]];
}

/** Is the outer (hat) layer covering face pixel (c, r)? */
function outerCovers(data, s, c, r, showOuter) {
  return showOuter && texel(data, (40 + c) * s, (8 + r) * s)[3] >= 128;
}

/** Paint a patch into a copy of the skin. colFilter limits which columns are applied. */
function applyPatch(data, orig, s, patch, showOuter, colFilter) {
  if (!patch) return;
  for (let i = 0; i < 64; i++) {
    const col = patch[i];
    if (!col) continue;
    const c = i % 8, r = i >> 3;
    if (colFilter && !colFilter(c)) continue;
    const u = (outerCovers(orig, s, c, r, showOuter) ? 40 : 8) + c, v = 8 + r;
    const [R, G, B] = hexToRgb(col);
    for (let y = v * s; y < (v + 1) * s; y++) for (let x = u * s; x < (u + 1) * s; x++) {
      const k = (y * data.width + x) * 4;
      data.data[k] = R; data.data[k + 1] = G; data.data[k + 2] = B; data.data[k + 3] = 255;
    }
  }
}

const EXPR_OVERLAYS = {
  happy: { 17: '#1b1d24', 18: '#1b1d24', 21: '#1b1d24', 22: '#1b1d24', 32: '#ff7b9c', 39: '#ff7b9c', 43: '#2b1b17', 44: '#2b1b17' },
  angry: { 9: '#22181c', 10: '#22181c', 13: '#22181c', 14: '#22181c', 19: '#7a1c24', 20: '#7a1c24', 43: '#2b1b17', 44: '#2b1b17' },
  surprised: { 17: '#ffffff', 18: '#1b1d24', 21: '#1b1d24', 22: '#ffffff', 43: '#2b1b17', 44: '#2b1b17', 51: '#d96b78', 52: '#d96b78' },
  sunglasses: { 16: '#14161c', 17: '#202634', 18: '#14161c', 19: '#14161c', 20: '#14161c', 21: '#202634', 22: '#14161c', 23: '#14161c', 25: '#14161c', 26: '#14161c', 29: '#14161c', 30: '#14161c' },
};

/**
 * Skin pixels for one expression state.
 * state: { eyeR: bool (character's right eye = left half of grid), eyeL: bool, mouth: 0|1|2, expr?: string }
 */
export function composeState(skin, settings, state) {
  const src = skin.data, s = skin.scale, showOuter = settings.model.showOuter;
  const out = new ImageData(new Uint8ClampedArray(src.data), src.width, src.height);
  const P = settings.face.patches || {};
  applyPatch(out, src, s, P.neutral, showOuter);
  if (state.eyeR) applyPatch(out, src, s, P.blink, showOuter, (c) => c < 4);
  if (state.eyeL) applyPatch(out, src, s, P.blink, showOuter, (c) => c >= 4);
  if (state.mouth) {
    const p = state.mouth === 2 && !isEmpty(P.mouthLoud) ? P.mouthLoud : P.mouthQuiet;
    applyPatch(out, src, s, p, showOuter);
  }
  const exprMap = state.expr && EXPR_OVERLAYS[state.expr];
  if (exprMap) {
    const patch = emptyPatch();
    for (const [idx, hex] of Object.entries(exprMap)) patch[Number(idx)] = hex;
    applyPatch(out, src, s, patch, showOuter);
  }
  return out;
}

/** The visible front face (8s × 8s texels) of composed skin data, as ImageData. */
export function visibleFace(data, s, showOuter) {
  const n = 8 * s;
  const img = new ImageData(n, n);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const o = texel(data, 40 * s + x, 8 * s + y);
    const px = showOuter && o[3] >= 128 ? o : texel(data, 8 * s + x, 8 * s + y);
    const k = (y * n + x) * 4;
    img.data[k] = px[0]; img.data[k + 1] = px[1]; img.data[k + 2] = px[2]; img.data[k + 3] = 255;
  }
  return img;
}

/** 8×8 grid of visible face colours as [r,g,b] (top-left texel of each pixel). */
function faceGrid(skin, showOuter) {
  const s = skin.scale, g = [];
  for (let r = 0; r < 8; r++) {
    g.push([]);
    for (let c = 0; c < 8; c++) {
      const o = texel(skin.data, (40 + c) * s, (8 + r) * s);
      g[r].push((showOuter && o[3] >= 128 ? o : texel(skin.data, (8 + c) * s, (8 + r) * s)).slice(0, 3));
    }
  }
  return g;
}

/** Distinct colours on the face, most common first (for the editor palette). */
export function facePalette(skin, showOuter) {
  const counts = new Map();
  for (const row of faceGrid(skin, showOuter)) for (const rgb of row) {
    const h = rgbToHex(...rgb);
    counts.set(h, (counts.get(h) || 0) + 1);
  }
  return [...counts.entries()].sort((a, b) => b[1] - a[1]).map((e) => e[0]);
}

/** Guess where the eyes and mouth are and make starter expression faces. */
export function autoPatches(skin, showOuter) {
  const g = faceGrid(skin, showOuter);
  const dist = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
  // Skin tone = most common colour in the lower 6 rows.
  const counts = new Map();
  for (let r = 2; r < 8; r++) for (let c = 0; c < 8; c++) {
    const k = g[r][c].join(',');
    counts.set(k, (counts.get(k) || 0) + 1);
  }
  const skinTone = [...counts.entries()].sort((a, b) => b[1] - a[1])[0][0].split(',').map(Number);
  const isSkin = (rgb) => dist(rgb, skinTone) < 45;
  const whiteish = (rgb) => Math.min(...rgb) > 170 && Math.max(...rgb) - Math.min(...rgb) < 60;

  // Eye row: has white-ish pixels and/or features on both halves; prefer row 4.
  let eyeRow = 4, best = -Infinity;
  for (let r = 2; r <= 5; r++) {
    const feats = [1, 2, 3, 4, 5, 6].filter((c) => !isSkin(g[r][c]));
    const whites = feats.filter((c) => whiteish(g[r][c])).length;
    const both = feats.some((c) => c < 4) && feats.some((c) => c >= 4);
    const score = whites * 3 + (both ? 2 : 0) - Math.abs(r - 4) * 0.75;
    if (feats.length && score > best) { best = score; eyeRow = r; }
  }
  let eyeCols = [1, 2, 3, 4, 5, 6].filter((c) => !isSkin(g[eyeRow][c]));
  if (!eyeCols.length) eyeCols = [1, 2, 5, 6];

  // Mouth row: features in the middle columns below the eyes; prefer row 6.
  let mouthRow = 6, mBest = -Infinity;
  for (let r = eyeRow + 1; r <= 7; r++) {
    const n = [2, 3, 4, 5].filter((c) => !isSkin(g[r][c])).length;
    const score = n + (r === 6 ? 1.5 : 0);
    if (n && score > mBest) { mBest = score; mouthRow = r; }
  }
  let mouthCols = [2, 3, 4, 5].filter((c) => !isSkin(g[mouthRow][c]));
  if (mouthCols.length < 2) mouthCols = [3, 4];
  const row2 = mouthRow < 7 ? mouthRow + 1 : mouthRow - 1;

  const lid = rgbToHex(...skinTone.map((v) => v * 0.82));
  const blink = emptyPatch(), quiet = emptyPatch(), loud = emptyPatch();
  for (const c of eyeCols) blink[eyeRow * 8 + c] = lid;
  for (const c of mouthCols) { quiet[mouthRow * 8 + c] = '#3a1418'; loud[mouthRow * 8 + c] = '#3a1418'; loud[row2 * 8 + c] = '#7a2530'; }
  return { neutral: emptyPatch(), blink, mouthQuiet: quiet, mouthLoud: loud };
}
