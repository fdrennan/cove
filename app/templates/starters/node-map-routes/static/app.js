// The page: a depot, stops, and the two rounds the server finds (server.js).
'use strict';
const CENTER = [51.5072, -0.1276]; // London
const map = L.map('map', { zoomControl: true }).setView(CENTER, 12);
L.tileLayer('https://tile.openstreetmap.org/{z}/{x}/{y}.png', { maxZoom: 19, attribution: '© OpenStreetMap contributors' }).addTo(map);
if (window.innerWidth < 760) document.querySelector('.stage-card').open = false;

const $ = (id) => document.getElementById(id);
let depot = L.marker(CENTER, {
  draggable: true,
  icon: L.divIcon({ className: '', html: '<div style="width:18px;height:18px;background:#1d2330;border:3px solid #fff;box-shadow:0 0 4px #0008"></div>', iconSize: [18, 18], iconAnchor: [9, 9] }),
}).addTo(map).bindTooltip('Depot');
let stops = [];
const stopLayer = L.layerGroup().addTo(map);
const roundLayer = L.layerGroup().addTo(map);

// Stops where deliveries cluster: around a few high streets, seeded by the clock.
function scatter(n) {
  stops = [];
  const hubs = Array.from({ length: 6 }, () => [CENTER[0] + (Math.random() - 0.5) * 0.12, CENTER[1] + (Math.random() - 0.5) * 0.22]);
  for (let i = 0; i < n; i += 1) {
    const h = hubs[i % hubs.length];
    const r = Math.sqrt(-2 * Math.log(Math.random() + 1e-9)) * 0.012;
    const a = Math.random() * 2 * Math.PI;
    stops.push({ lat: h[0] + r * Math.cos(a), lng: h[1] + 1.6 * r * Math.sin(a) });
  }
}

function drawStops() {
  stopLayer.clearLayers();
  stops.forEach((s, i) => L.circleMarker([s.lat, s.lng], { radius: 5, color: '#fff', weight: 1.5, fillColor: '#d6604d', fillOpacity: 1 }).bindTooltip(`Stop ${i + 1}`).addTo(stopLayer));
}

let asking = 0;
async function solve() {
  drawStops();
  roundLayer.clearLayers();
  if (stops.length < 2) {
    $('score').innerHTML = '<p>Add at least two stops.</p>';
    return;
  }
  const mine = ++asking;
  const d = depot.getLatLng();
  try {
    const res = await fetch('api/solve', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ depot: { lat: d.lat, lng: d.lng }, stops, speed_kmh: +$('speed').value, stop_min: +$('stop').value }),
    });
    const r = await res.json();
    if (mine !== asking) return;
    if (r.error) throw new Error(r.error);
    const pts = [{ lat: d.lat, lng: d.lng }, ...stops];
    const line = (o) => o.order.map((i) => [pts[i].lat, pts[i].lng]);
    L.polyline(line(r.nearest), { color: '#999', weight: 2, dashArray: '4 6' }).addTo(roundLayer);
    L.polyline(line(r.best), { color: '#2c7bb6', weight: 4, opacity: 0.85 }).addTo(roundLayer);
    const saved = 100 * (1 - r.best.km / r.nearest.km);
    const h = r.best.hours;
    $('score').innerHTML = `
      <div class="big">${r.best.km.toFixed(1)} km</div>
      <p>The blue round, after ${r.best.swaps} uncrossings: ${saved.toFixed(1)}% shorter than driving to the nearest stop each time (dashed, ${r.nearest.km.toFixed(1)} km).</p>
      <p class="${h > 8 ? 'bad' : ''}">${Math.floor(h)} h ${Math.round((h % 1) * 60)} min with every stop${h > 8 ? ' - longer than one shift: this needs a second van' : ''}. Solved in ${r.ms} ms.</p>`;
  } catch (e) {
    $('score').innerHTML = `<p class="bad">${e.message}</p>`;
  }
}

for (const id of ['n', 'speed', 'stop']) {
  $(id).addEventListener('input', () => {
    $(`${id}-out`).textContent = $(id).value;
    if (id === 'n') scatter(+$('n').value);
    solve();
  });
}
$('scatter').addEventListener('click', () => { scatter(+$('n').value); solve(); });
$('clear').addEventListener('click', () => { stops = []; solve(); });
map.on('click', (e) => { stops.push({ lat: e.latlng.lat, lng: e.latlng.lng }); solve(); });
depot.on('dragend', solve);

scatter(40);
solve();
