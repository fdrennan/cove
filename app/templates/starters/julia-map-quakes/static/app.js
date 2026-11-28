// The page: the feed's quakes on the map, and Gutenberg-Richter as the server
// fitted it (server.jl), drawn on a canvas.
'use strict';
const map = L.map('map', { worldCopyJump: true }).setView([20, 0], 2);
L.tileLayer('https://tile.openstreetmap.org/{z}/{x}/{y}.png', { maxZoom: 18, attribution: '© OpenStreetMap contributors · quakes: USGS' }).addTo(map);
if (window.innerWidth < 760) document.querySelector('.stage-card').open = false;

const $ = (id) => document.getElementById(id);
const layer = L.layerGroup().addTo(map);
let data = null;

// Shallow quakes are the damaging ones: red near the surface, blue deep.
function depthColor(km) {
  if (km < 20) return '#d73027';
  if (km < 70) return '#fc8d59';
  if (km < 300) return '#91bfdb';
  return '#4575b4';
}

function drawQuakes() {
  layer.clearLayers();
  const min = +$('min').value;
  const shown = data.quakes.filter((q) => q.mag >= min);
  for (const q of shown) {
    L.circleMarker([q.lat, q.lng], { radius: Math.max(2, 1.6 ** q.mag), color: '#fff', weight: 0.6, fillColor: depthColor(q.depth), fillOpacity: 0.75 })
      .bindTooltip(`M${q.mag.toFixed(1)} · ${q.place || 'unnamed'} · ${q.depth.toFixed(0)} km deep · ${new Date(q.time).toUTCString().slice(5, 22)} UTC`)
      .addTo(layer);
  }
  return shown.length;
}

// log10 N(>= M) against M: the counts as dots, the fit as a line.
function drawFit() {
  const c = $('gr');
  const g = c.getContext('2d');
  const { cumulative, a, b, mc } = data.fit;
  const W = c.width, H = c.height, P = 44;
  const ms = cumulative.map((p) => p.m);
  const x0 = Math.min(...ms), x1 = Math.max(...ms);
  const y1 = Math.ceil(Math.log10(cumulative[0].n));
  const X = (m) => P + ((m - x0) / (x1 - x0 || 1)) * (W - P - 10);
  const Y = (l) => H - 30 - (l / (y1 || 1)) * (H - 50);
  g.clearRect(0, 0, W, H);
  g.font = '20px system-ui';
  g.fillStyle = '#1d2330';
  g.fillText('log₁₀ quakes at least this big', P, 22);
  g.strokeStyle = '#e3e6ec';
  for (let l = 0; l <= y1; l += 1) {
    g.beginPath(); g.moveTo(P, Y(l)); g.lineTo(W - 10, Y(l)); g.stroke();
    g.fillText(String(l), 14, Y(l) + 6);
  }
  for (let m = Math.ceil(x0); m <= x1; m += 1) g.fillText(`M${m}`, X(m) - 12, H - 6);
  g.fillStyle = '#2c7bb6';
  for (const p of cumulative) {
    g.beginPath(); g.arc(X(p.m), Y(Math.log10(p.n)), p.m >= mc ? 4 : 2.5, 0, 2 * Math.PI); g.fill();
  }
  g.strokeStyle = '#d73027';
  g.lineWidth = 3;
  g.beginPath(); g.moveTo(X(mc), Y(a - b * mc)); g.lineTo(X(x1), Y(Math.max(0, a - b * x1))); g.stroke();
  g.lineWidth = 1;
}

async function load(feed) {
  document.querySelectorAll('#feeds button').forEach((b) => b.classList.toggle('primary', b.dataset.feed === feed));
  $('score').textContent = 'Fetching the feed…';
  try {
    const r = await (await fetch(`api/quakes?feed=${feed}`)).json();
    if (r.error) throw new Error(r.error);
    data = r;
    const shown = drawQuakes();
    const f = r.fit;
    $('score').innerHTML = `
      <div class="big">b = ${f.b.toFixed(2)} ± ${f.b_err.toFixed(2)}</div>
      <p>${r.quakes.length.toLocaleString()} quakes in ${r.days === 1 ? 'a day' : `${r.days} days`} (${shown.toLocaleString()} shown). Fitted over the ${f.n.toLocaleString()} from M${f.mc.toFixed(1)}, where the whole world is complete (the dense networks are complete from M${f.network_mc.toFixed(1)}): each step up in magnitude is ${(10 ** f.b).toFixed(1)} times rarer.${f.n < 50 ? ' Too few for a steady fit - take 30 days.' : ''}</p>`;
    drawFit();
    $('yearly').innerHTML = `<table><tr><td><b>The fit expects, worldwide</b></td><td><b>a year</b></td></tr>${r.yearly
      .map((y) => `<tr><td>M${y.m.toFixed(0)} or more</td><td>${y.per_year >= 10 ? Math.round(y.per_year).toLocaleString() : y.per_year.toFixed(1)}</td></tr>`)
      .join('')}</table>`;
  } catch (e) {
    $('score').innerHTML = `<p class="bad">Could not read the USGS feed: ${e.message}. This app needs the internet.</p>`;
  }
}

document.querySelectorAll('#feeds button').forEach((b) => b.addEventListener('click', () => load(b.dataset.feed)));
$('min').addEventListener('input', () => {
  $('min-out').textContent = (+$('min').value).toFixed(1);
  if (data) drawQuakes();
});
load('month');
