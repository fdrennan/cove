// __HOST__: Delivery Routes - one van, many stops, the shortest round it can find.
// Node standard library only, no npm; the map is Leaflet (static/vendor/leaflet).
'use strict';
const http = require('node:http');
const fs = require('node:fs');
const path = require('node:path');
const log = require('./log');

const PORT = Number(process.env.PORT);
const STATIC = path.join(__dirname, 'static');
const STARTED = Date.now();
const TYPES = { '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.json': 'application/json', '.svg': 'image/svg+xml', '.png': 'image/png' };

// ── the routing ──────────────────────────────────────────────────────────────
//
// A round from the depot through every stop and back is the travelling
// salesman problem: no fast method is known that is always best. Two classic
// steps get close. Nearest neighbour drives to the closest stop not yet
// visited - quick, and usually 20-25% longer than the best. Then 2-opt takes
// any two legs that cross and swaps them to uncross, again and again, until no
// swap shortens the round; that usually lands within 5% of the best.

const EARTH_KM = 6371.0088;
const ROAD = 1.35; // road distance over the great-circle distance, in a city

function km(a, b) {
  const rad = Math.PI / 180;
  const dlat = (b.lat - a.lat) * rad;
  const dlng = (b.lng - a.lng) * rad;
  const h = Math.sin(dlat / 2) ** 2 + Math.cos(a.lat * rad) * Math.cos(b.lat * rad) * Math.sin(dlng / 2) ** 2;
  return 2 * EARTH_KM * Math.asin(Math.sqrt(h)) * ROAD;
}

function length(order, d) {
  let s = 0;
  for (let i = 0; i + 1 < order.length; i += 1) s += d[order[i]][order[i + 1]];
  return s;
}

function nearestNeighbour(d) {
  const n = d.length;
  const seen = new Array(n).fill(false);
  const order = [0];
  seen[0] = true;
  for (let k = 1; k < n; k += 1) {
    const last = order[order.length - 1];
    let best = -1;
    for (let j = 1; j < n; j += 1) if (!seen[j] && (best < 0 || d[last][j] < d[last][best])) best = j;
    order.push(best);
    seen[best] = true;
  }
  order.push(0);
  return order;
}

function twoOpt(order, d) {
  const r = order.slice();
  let better = true;
  let swaps = 0;
  while (better) {
    better = false;
    for (let i = 1; i < r.length - 2; i += 1) {
      for (let j = i + 1; j < r.length - 1; j += 1) {
        const delta = d[r[i - 1]][r[j]] + d[r[i]][r[j + 1]] - d[r[i - 1]][r[i]] - d[r[j]][r[j + 1]];
        if (delta < -1e-9) {
          r.splice(i, j - i + 1, ...r.slice(i, j + 1).reverse());
          better = true;
          swaps += 1;
        }
      }
    }
  }
  return { order: r, swaps };
}

// {depot: {lat, lng}, stops: [{lat, lng}], speed_kmh, stop_min} -> both rounds.
function solve(body) {
  const pts = [body.depot, ...body.stops];
  if (!body.depot || pts.length < 3) throw new Error('a depot and at least two stops');
  if (pts.length > 400) throw new Error('at most 400 stops');
  const d = pts.map((a) => pts.map((b) => km(a, b)));
  const t0 = Date.now();
  const nn = nearestNeighbour(d);
  const opt = twoOpt(nn, d);
  const speed = Number(body.speed_kmh) || 25;
  const stopMin = Number(body.stop_min) || 4;
  const hours = (k) => k / speed + (body.stops.length * stopMin) / 60;
  const out = {
    nearest: { order: nn, km: length(nn, d) },
    best: { order: opt.order, km: length(opt.order, d), swaps: opt.swaps },
    ms: Date.now() - t0,
  };
  out.best.hours = hours(out.best.km);
  out.nearest.hours = hours(out.nearest.km);
  log.info(`solved ${body.stops.length} stops: ${out.nearest.km.toFixed(1)} km nearest-neighbour, ${out.best.km.toFixed(1)} km after ${opt.swaps} swaps (${out.ms} ms)`);
  return out;
}

// ── the server ───────────────────────────────────────────────────────────────

function send(res, status, body, type = 'application/json') {
  const buf = Buffer.isBuffer(body) ? body : Buffer.from(typeof body === 'string' ? body : JSON.stringify(body));
  res.writeHead(status, { 'content-type': type, 'content-length': buf.length, 'cache-control': 'no-cache' });
  res.end(buf);
}

function version() {
  let newest = 0;
  let files = 0;
  for (const e of fs.readdirSync(STATIC, { withFileTypes: true, recursive: true })) {
    if (!e.isFile()) continue;
    files += 1;
    newest = Math.max(newest, fs.statSync(path.join(e.parentPath, e.name)).mtimeMs);
  }
  return `${STARTED}-${files}-${newest}`;
}

function readJson(req) {
  return new Promise((resolve, reject) => {
    let body = '';
    req.on('data', (c) => {
      body += c;
      if (body.length > 1e6) reject(new Error('too large'));
    });
    req.on('end', () => {
      try {
        resolve(JSON.parse(body || '{}'));
      } catch (e) {
        reject(e);
      }
    });
  });
}

// Add an API by adding a line: 'METHOD /path': (req) => what to answer as JSON.
const ROUTES = {
  'GET /health': () => ({ ok: true }),
  'GET /__live': () => ({ version: version() }),
  'POST /api/solve': async (req) => solve(await readJson(req)),
};

http.createServer(async (req, res) => {
  log.request(req, res);
  const url = new URL(req.url, 'http://localhost');
  // The page asks with relative paths, so it works at / and behind a prefix
  // (Cove's /port/<n>/): only the last part of the path names the route.
  const route = ROUTES[`${req.method} ${url.pathname.replace(/^.*?(\/(api\/[^/]+|health|__live))$/, '$1')}`];
  if (route) {
    try {
      return send(res, 200, await route(req));
    } catch (e) {
      log.error(`${req.method} ${url.pathname}: ${e.message}`);
      return send(res, 400, { error: e.message });
    }
  }
  const rel = url.pathname === '/' ? 'index.html' : decodeURIComponent(url.pathname).replace(/^\/+/, '').replace(/^static\//, '');
  const file = path.resolve(STATIC, rel);
  if (!file.startsWith(STATIC + path.sep)) return send(res, 403, { error: 'forbidden' });
  fs.readFile(file, (err, buf) => (err ? send(res, 404, { error: 'not found' }) : send(res, 200, buf, TYPES[path.extname(file)] || 'application/octet-stream')));
}).listen(PORT, '127.0.0.1', () => log.info(`__HOST__: Delivery Routes serving on 127.0.0.1:${PORT}`));
