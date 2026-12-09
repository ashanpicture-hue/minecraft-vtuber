// Local server: serves the app, stores shared state, and relays live tracking
// from the control page (in your browser) to OBS overlay pages.
//
//   http://localhost:8417/          control page (webcam, mic, settings)
//   http://localhost:8417/overlay   OBS Browser Source (just the model, transparent)
//
// The webcam API only works on https:// or http://localhost, so the page has to be
// served, not opened as a file.
const http = require('http');
const fs = require('fs');
const path = require('path');
const { WebSocketServer } = require('ws');

const PORT = Number(process.env.PORT) || 8417;
const ROOT = __dirname;
const DATA = path.join(ROOT, 'data');
const STATE_FILE = path.join(DATA, 'state.json');
const BG_FILE = path.join(DATA, 'background.bin');
const BG_META = path.join(DATA, 'background.json');
const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json',
  '.png': 'image/png',
  '.ttf': 'font/ttf',
  '.svg': 'image/svg+xml',
  '.wasm': 'application/wasm',
  '.task': 'application/octet-stream',
  '.map': 'application/json',
};
const MAX_BACKGROUND = 200e6;

fs.mkdirSync(DATA, { recursive: true });

function send(res, code, body = '', type = 'text/plain') {
  res.writeHead(code, { 'Content-Type': type, 'Cache-Control': 'no-store' });
  res.end(body);
}

function serveFile(res, file, type) {
  fs.stat(file, (err, stat) => {
    if (err || !stat.isFile()) return send(res, 404, 'Not found');
    res.writeHead(200, { 'Content-Type': type, 'Content-Length': stat.size, 'Cache-Control': 'no-cache' });
    fs.createReadStream(file).pipe(res);
  });
}

// ---- Shared background image/video (raw bytes + content type) -----------------
function handleBackground(req, res) {
  if (req.method === 'GET') {
    let meta;
    try { meta = JSON.parse(fs.readFileSync(BG_META, 'utf8')); } catch { return send(res, 404, 'No background'); }
    return serveFile(res, BG_FILE, meta.type);
  }
  if (req.method === 'PUT') {
    const type = String(req.headers['content-type'] || '');
    if (!/^(image|video)\/[\w.+-]+$/.test(type)) return send(res, 415, 'Only images and videos');
    const tmp = BG_FILE + '.tmp';
    const out = fs.createWriteStream(tmp);
    let size = 0, aborted = false;
    req.on('data', (chunk) => {
      size += chunk.length;
      if (size > MAX_BACKGROUND && !aborted) { aborted = true; req.unpipe(out); out.destroy(); fs.rm(tmp, () => {}); send(res, 413, 'Too large'); req.destroy(); }
    });
    req.pipe(out);
    out.on('finish', () => {
      if (aborted) return;
      fs.renameSync(tmp, BG_FILE);
      fs.writeFileSync(BG_META, JSON.stringify({ type, size, updated: Date.now() }));
      broadcast({ type: 'background' });
      send(res, 204);
    });
    return;
  }
  if (req.method === 'DELETE') {
    fs.rmSync(BG_FILE, { force: true });
    fs.rmSync(BG_META, { force: true });
    broadcast({ type: 'background' });
    return send(res, 204);
  }
  send(res, 405, 'Method not allowed');
}

const server = http.createServer((req, res) => {
  const parsedUrl = new URL(req.url, 'http://x');
  let urlPath = decodeURIComponent(parsedUrl.pathname);
  // Writes only from our own pages (or local non-browser tools like Stream Deck / curl without Origin).
  const isLocalTrigger = urlPath === '/api/trigger' && !req.headers.origin;
  if (req.method !== 'GET' && req.method !== 'HEAD' && !isLocalTrigger && !allowedOrigin(req.headers.origin, true)) return send(res, 403, 'Forbidden');
  if (urlPath === '/api/status') {
    return send(res, 200, JSON.stringify({ ok: true, overlays: overlayCount(), clients: wss.clients.size }), 'application/json');
  }
  if (urlPath === '/api/trigger') return handleTriggerHttp(req, res, parsedUrl);
  if (urlPath === '/api/state') {
    if (req.method !== 'GET') return send(res, 405);
    return serveFile(res, STATE_FILE, 'application/json');
  }
  if (urlPath === '/api/background') return handleBackground(req, res);
  if (urlPath === '/' || urlPath === '/overlay' || urlPath === '/overlay/') urlPath = '/index.html';
  if (urlPath.startsWith('/data/')) return send(res, 404, 'Not found');
  const file = path.normalize(path.join(ROOT, urlPath));
  if (!file.startsWith(ROOT + path.sep)) return send(res, 403, 'Forbidden');
  serveFile(res, file, TYPES[path.extname(file).toLowerCase()] || 'application/octet-stream');
});

// ---- Live relay ------------------------------------------------------------------
function allowedOrigin(origin, requirePresent = false) {
  if (!origin) return !requirePresent;   // OBS and same-page requests may omit it
  try {
    const u = new URL(origin);
    return (u.hostname === 'localhost' || u.hostname === '127.0.0.1') && Number(u.port || 80) === PORT;
  } catch { return false; }
}

const wss = new WebSocketServer({
  server,
  path: '/ws',
  maxPayload: 32e6,
  verifyClient: ({ origin }) => allowedOrigin(origin),
});

function broadcast(msg, except, role) {
  const data = typeof msg === 'string' ? msg : JSON.stringify(msg);
  for (const c of wss.clients) {
    if (c !== except && c.readyState === 1 && (!role || c.role === role)) c.send(data);
  }
}
function overlayCount() { let n = 0; for (const c of wss.clients) if (c.role === 'overlay') n++; return n; }
function announceOverlays() { broadcast({ type: 'overlays', count: overlayCount() }, null, 'control'); }

wss.on('connection', (ws) => {
  ws.role = 'unknown';
  ws.on('message', (raw) => {
    let msg;
    try { msg = JSON.parse(raw); } catch { return; }
    switch (msg.type) {
      case 'hello':
        ws.role = msg.role === 'overlay' ? 'overlay' : 'control';
        announceOverlays();
        break;
      case 'state':           // full settings + skin from the control page: save and pass on
        if (ws.role !== 'control' || !msg.state) return;
        fs.writeFile(STATE_FILE + '.tmp', JSON.stringify(msg.state), (err) => {
          if (!err) fs.rename(STATE_FILE + '.tmp', STATE_FILE, () => {});
        });
        broadcast(raw.toString(), ws, 'overlay');
        break;
      case 'pose':            // live tracking, many times a second: just pass on
      case 'camera':
      case 'trigger':
        if (ws.role === 'control') broadcast(raw.toString(), ws, 'overlay');
        break;
    }
  });
  ws.on('close', () => { if (ws.role === 'overlay') announceOverlays(); });
});

function handleTriggerHttp(req, res, parsedUrl) {
  if (req.method === 'GET') {
    const action = parsedUrl.searchParams.get('action') || '';
    const value = parsedUrl.searchParams.get('value') || '';
    if (!action) return send(res, 400, JSON.stringify({ ok: false, error: 'Missing action' }), 'application/json');
    broadcast({ type: 'trigger', action, value });
    return send(res, 200, JSON.stringify({ ok: true, action, value }), 'application/json');
  }
  if (req.method === 'POST') {
    let body = '';
    req.on('data', (chunk) => { body += chunk; if (body.length > 16384) req.destroy(); });
    req.on('end', () => {
      try {
        const data = JSON.parse(body || '{}');
        const action = String(data.action || '');
        const value = data.value !== undefined ? String(data.value) : '';
        if (!action) return send(res, 400, JSON.stringify({ ok: false, error: 'Missing action' }), 'application/json');
        broadcast({ type: 'trigger', action, value });
        return send(res, 200, JSON.stringify({ ok: true, action, value }), 'application/json');
      } catch {
        return send(res, 400, JSON.stringify({ ok: false, error: 'Invalid JSON' }), 'application/json');
      }
    });
    return;
  }
  return send(res, 405, 'Method not allowed');
}

server.listen(PORT, '127.0.0.1', () => {
  console.log(`\n  Minecraft VTuber running`);
  console.log(`    Control page (open in Chrome/Edge):  http://localhost:${PORT}`);
  console.log(`    OBS Browser Source URL:              http://localhost:${PORT}/overlay`);
  console.log(`  (Ctrl+C to stop)\n`);
});
