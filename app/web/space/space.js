// Cove in a headset's 3D space (Meta Quest, WebXR). Loaded by index.html on a
// headset only; src/ui/space.rs is the other half, window.coveSpace the bridge.
//
// WHAT IS DRAWN. Cove goes on drawing itself into its one canvas, made large
// (SHEET). Each window of it is a panel here showing its part of that picture,
// hung on an arc round the person; a menu or a dialog is one more panel, a
// little nearer. So everything Cove can do works here, and nothing in Cove is
// written twice. A second project is a second Cove in a frame of this page:
// same site, so its canvas can be read, where another site's page cannot.
//
// WHO TURNS THE CRANK. While a headset shows a session, a page's own
// requestAnimationFrame may not run at all (MDN; Meta browser 33.3). Cove's
// frames are therefore run from the session's (pump), and its picture is
// copied in the same task, before the browser clears the canvas.
import * as T from "./vendor/three.js";

const SHEET = { w: 3584, h: 1792 };          // pixels of a project's sheet
const R = 1.35, ARC = 2.35;                  // metres to it, radians it spans
const PX = (R * ARC) / SHEET.w;              // metres a pixel is
const MAX_COVES = 3;                         // each is a whole Cove in memory
const PUMP = 1 / 36, PUMP_MINI = 0.7;        // seconds between a Cove's frames
const KEEP = "cove-space-2";
const C = { bg: "#15171c", face: "#20242c", line: "#3a414d", text: "#f1f3f6", soft: "#c3cad4", on: "#5ec4c0", ink: "#0d1114" };

const v3 = (x = 0, y = 0, z = 0) => new T.Vector3(x, y, z);
const load = () => { try { return JSON.parse(localStorage.getItem(KEEP)) || {}; } catch (e) { return {}; } };
const prefs = Object.assign({ at: {}, room: false, seen: false }, load());
const save = () => { try { localStorage.setItem(KEEP, JSON.stringify(prefs)); } catch (e) { /* a full store keeps the session's own */ } };

// ── pure, and tested (space.test.mjs) ─────────────────────────────────────

/** Where a part of the sheet hangs: on the arc, facing its middle. */
export function hang(p, sheet = SHEET, r = R) {
  const az = (p.x + p.w / 2 - 0.5) * ARC;
  return {
    pos: [r * Math.sin(az), -0.1 - (p.y + p.h / 2 - 0.5) * sheet.h * PX, -r * Math.cos(az)],
    yaw: -az, w: p.w * sheet.w * PX, h: p.h * sheet.h * PX,
  };
}
/** The panel a popup belongs to: the one it covers most, else the nearest. */
export function owner(pop, panes) {
  let best = null, most = -Infinity;
  for (const p of panes) {
    const w = Math.min(pop.x + pop.w, p.x + p.w) - Math.max(pop.x, p.x);
    const h = Math.min(pop.y + pop.h, p.y + p.h) - Math.max(pop.y, p.y);
    const score = w > 0 && h > 0 ? w * h : -Math.hypot(pop.x + pop.w / 2 - p.x - p.w / 2, pop.y + pop.h / 2 - p.y - p.h / 2);
    if (score > most) { most = score; best = p; }
  }
  return best;
}
/** A wide window (a bar, the Atlas) as a run of narrow ones, so it bends round the arc. */
export function facets(p) {
  if (!/^(bar|mode)-/.test(p.id)) return [p];
  const n = Math.max(1, Math.round(p.w / 0.07));
  return Array.from({ length: n }, (_, i) => Object.assign({}, p, { id: p.id + "#" + i, x: p.x + (p.w * i) / n, w: p.w / n, fixed: true }));
}
const CODES = { Backspace: 8, Tab: 9, Enter: 13, Escape: 27, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40 };
/** A stick's push: a dead middle, then a curve. */
export const push = (v) => { const a = Math.abs(v || 0); return a < 0.15 ? 0 : Math.sign(v) * Math.pow((a - 0.15) / 0.85, 1.6); };
/** A press holds still until the hand has clearly moved: a trigger's pull swings the ray. */
export function steady(from, to, free) { return free || Math.hypot(to[0] - from[0], to[1] - from[1]) > 26; }
/** What was pressed and let go since the last frame. */
export function edges(was, now) { return { down: now.map((b, i) => b && !was[i]), up: now.map((b, i) => !b && !!was[i]) }; }

// ── a Cove: this page's, or a project's in a frame ─────────────────────────

const VERT = "varying vec2 q; void main(){ q = vec2(uv.x, 1.0-uv.y); gl_Position = projectionMatrix*modelViewMatrix*vec4(position,1.0); }";
const FRAG = `varying vec2 q; uniform sampler2D map; uniform vec4 part; uniform vec2 size; uniform vec4 edge; uniform float has; uniform float corner;
void main(){
  vec2 d = abs((q-0.5)*size) - size*0.5 + corner;
  float r = length(max(d,0.0)) - corner, aa = fwidth(r)+1e-5;
  if (r > aa) discard;
  vec3 c = has > 0.5 ? texture2D(map, part.xy + q*part.zw).rgb : vec3(0.082,0.09,0.11);
  float b = edge.a * smoothstep(-0.005-aa, -0.005+aa, r);
  gl_FragColor = vec4(mix(c, edge.rgb, b), 1.0);
}`;
const HALF = new T.PlaneGeometry(1, 1);

function face(tex) {
  const m = new T.Mesh(HALF, new T.ShaderMaterial({
    vertexShader: VERT, fragmentShader: FRAG, side: T.DoubleSide,
    uniforms: { map: { value: tex }, part: { value: new T.Vector4(0, 0, 1, 1) }, size: { value: { x: 1, y: 1 } }, edge: { value: new T.Vector4(0.37, 0.77, 0.75, 0) }, has: { value: 1 }, corner: { value: 0.012 } },
  }));
  m.setSize = (w, h) => { m.scale.set(w, h, 1); m.material.uniforms.size.value = { x: w, y: h }; };
  return m;
}

class Cove {
  constructor(win, host) {
    this.win = win; this.host = host; this.frame = null;
    this.scene = null; this.seen = -1; this.painted = false; this.has = false; this.next = 0;
    this.panes = new Map(); this.pops = new Map();
    this.group = new T.Group(); this.mini = null; this.last = null;
  }
  get canvas() { return this.win.document && this.win.document.getElementById("ndexr"); }
  /** The canvas at the sheet's size, whatever the page's window is. */
  size() {
    const c = this.canvas, d = this.win.devicePixelRatio || 1;
    if (!c) return;
    for (const [k, v] of [["position", "fixed"], ["left", "0"], ["top", "0"], ["bottom", "auto"], ["right", "auto"], ["width", SHEET.w / d + "px"], ["height", SHEET.h / d + "px"], ["max-width", "none"], ["max-height", "none"]])
      c.style.setProperty(k, v, "important");
  }
  /** Its picture is copied after a paint, and only then: the canvas keeps nothing. */
  watch() {
    const c = this.canvas, gl = c.getContext("webgl2") || c.getContext("webgl");
    if (!gl) return;
    const draw = gl.drawElements;
    gl.drawElements = (...a) => { this.painted = true; return draw.apply(gl, a); };
    this.gl = gl;
    this.tex = new T.CanvasTexture(c);
    Object.assign(this.tex, { colorSpace: T.NoColorSpace, flipY: false, minFilter: T.LinearMipmapLinearFilter, magFilter: T.LinearFilter, generateMipmaps: true, anisotropy: 8 });
    this.tex.version = 0;                    // nothing to copy until it has painted at the sheet's size
    this.mouse("mousemove", [0.5, 0.5]);     // and so it paints
  }
  pump(now) {
    const c = this.canvas, frames = this.win.__coveFrames, s = this.win.coveSpace;
    if (now < this.next || !c || !frames || !s) return;
    this.next = now + (this.mini ? PUMP_MINI : PUMP);
    this.painted = false;
    if (c.width !== SHEET.w || c.height !== SHEET.h) { this.size(); frames.resize(c, SHEET.w, SHEET.h); }
    frames.run(this.win.performance.now());
    // Cove has made its own context by the time it has said anything: asked
    // for before that, this would make one that is not Cove's.
    if (!this.gl) { if (s.said) this.watch(); return; }
    if (this.painted && c.width === SHEET.w) {
      this.tex.needsUpdate = true;
      renderer.initTexture(this.tex);        // now: after this task the canvas may be empty
      this.has = true;
    }
    if (s.said && s.seq !== this.seen) { this.seen = s.seq; this.scene = JSON.parse(s.said); this.host = this.scene.project || this.host; this.lay(); }
  }
  say(cmd) { this.win.coveSpace.asked.push(cmd); this.wake(); }
  wake() { this.next = 0; }
  /** Panels for what the scene names, each where the person left it. */
  lay() {
    if (!this.scene || !this.tex) return;
    const live = this.mini ? [] : this.scene.panes.flatMap(facets);
    this.parts = live;
    this.group.visible = !this.mini;
    for (const [id, m] of this.panes) if (!live.some((p) => p.id === id)) { this.group.remove(m, m.bar); this.panes.delete(id); }
    for (const p of live) {
      let m = this.panes.get(p.id);
      if (!m) { m = face(this.tex); m.cove = this; m.kind = "pane"; addBar(m); this.group.add(m, m.bar); this.panes.set(p.id, m); }
      m.part = p;
      m.material.uniforms.part.value.set(p.x, p.y, p.w, p.h);
      if (held.some((h) => h && h.obj === m)) continue;
      this.place(m);
    }
    const pops = this.mini ? [] : this.scene.pops;
    for (const [id, m] of this.pops) if (!pops.some((p) => p.id === id)) { this.group.remove(m); this.pops.delete(id); }
    pops.forEach((p, i) => {
      let m = this.pops.get(p.id);
      if (!m) { m = face(this.tex); m.cove = this; m.kind = "pop"; this.group.add(m); this.pops.set(p.id, m); }
      m.part = p; m.lift = 0.05 + 0.02 * i;
      m.material.uniforms.part.value.set(p.x, p.y, p.w, p.h);
    });
    this.follow();
  }
  place(m) {
    const h = hang(m.part), kept = prefs.at[m.part.id], s = (kept && kept.s) || 1;
    // Segments of one window meet edge to edge; windows have air between them.
    if (m.part.fixed) { m.material.uniforms.corner.value = 0; m.setSize(2.003 * R * Math.tan(h.w / R / 2), h.h); }
    else m.setSize(h.w * 0.975 * s, h.h * 0.975 * s);
    if (kept) { m.position.fromArray(kept.p); m.quaternion.fromArray(kept.q); }
    else { m.position.fromArray(h.pos); m.rotation.set(0, h.yaw, 0); }
    m.grown = s;
  }
  /** A menu stays in front of the panel it opened from, wherever that is. */
  follow() {
    for (const m of this.pops.values()) {
      const o = owner(m.part, this.parts), base = o && this.panes.get(o.id);
      if (!base) { m.visible = false; continue; }
      m.visible = true;
      const k = base.scale.x / o.w, p = m.part;
      m.quaternion.copy(base.quaternion);
      m.setSize(p.w * k, p.h * (base.scale.y / o.h));
      m.position.set((p.x + p.w / 2 - o.x - o.w / 2) * k, -(p.y + p.h / 2 - o.y - o.h / 2) * (base.scale.y / o.h), m.lift).applyQuaternion(base.quaternion).add(base.position);
    }
  }
  /** A point of the sheet (0..1), as the mouse Cove knows. */
  mouse(type, at, more) {
    const c = this.canvas; if (!c) return;
    const d = this.win.devicePixelRatio || 1, W = this.win;
    const o = Object.assign({ bubbles: true, cancelable: true, view: W, clientX: at[0] * SHEET.w / d, clientY: at[1] * SHEET.h / d, button: 0, pointerId: 1, isPrimary: true, pointerType: "mouse" }, more);
    this.win.__coveFrames.over(c, () => c.dispatchEvent(new W[type === "wheel" ? "WheelEvent" : type.startsWith("pointer") ? "PointerEvent" : "MouseEvent"](type, o)));
    this.wake();
  }
  key(k, mods) {
    const D = this.win.document, W = this.win;
    let el = D.activeElement;
    const box = this.canvas.parentNode.querySelector("#ndexr ~ input");
    if (!el || (el !== box && el !== this.canvas)) { this.canvas.focus(); el = this.canvas; }
    if (k.length === 1 && el === box && !mods.ctrlKey && !mods.altKey) {
      // As a phone's keyboard writes: into Cove's own text box.
      box.value += k;
      box.dispatchEvent(new W.InputEvent("input", { bubbles: true, data: k, inputType: "insertText" }));
    } else {
      // With its old number: Cove's text box takes a key without one for an
      // iPhone's, which it waits to see typed.
      const o = Object.assign({ key: k, keyCode: CODES[k] || k.toUpperCase().charCodeAt(0), bubbles: true, cancelable: true }, mods);
      el.dispatchEvent(new W.KeyboardEvent("keydown", o));
      el.dispatchEvent(new W.KeyboardEvent("keyup", o));
    }
    this.wake();
  }
}

// ── boards: what this file draws itself ────────────────────────────────────

class Board {
  constructor(w, h, metres, draw) {
    this.c = Object.assign(document.createElement("canvas"), { width: w, height: h });
    this.g = this.c.getContext("2d"); this.draw = draw; this.buttons = [];
    this.tex = new T.CanvasTexture(this.c);
    Object.assign(this.tex, { colorSpace: T.NoColorSpace, flipY: false, minFilter: T.LinearMipmapLinearFilter, generateMipmaps: true, anisotropy: 8 });
    this.mesh = face(this.tex); this.mesh.kind = "board"; this.mesh.board = this; this.mesh.visible = false;
    this.mesh.setSize(metres, metres * h / w); this.mesh.grown = 1; addBar(this.mesh);
    this.hover = -1;
  }
  paint() {
    const g = this.g; this.buttons = [];
    g.fillStyle = C.bg; g.fillRect(0, 0, this.c.width, this.c.height);
    this.draw(this); this.tex.needsUpdate = true;
  }
  text(s, x, y, size = 30, colour = C.text, weight = 500, align = "left", max) {
    const g = this.g; g.font = `${weight} ${size}px system-ui, sans-serif`; g.fillStyle = colour; g.textAlign = align; g.textBaseline = "middle";
    if (max && g.measureText(s).width > max) { while (s.length > 1 && g.measureText(s + "…").width > max) s = s.slice(0, -1); s += "…"; }
    g.fillText(s, x, y);
  }
  /** `on` is said by a bar and bold type as well as by colour. */
  button(label, x, y, w, h, act, on = false, size = 30) {
    const g = this.g, i = this.buttons.push({ x, y, w, h, act }) - 1;
    g.beginPath(); g.roundRect(x, y, w, h, 12); g.fillStyle = i === this.hover ? "#39424f" : C.face; g.fill();
    g.lineWidth = i === this.hover ? 4 : 2; g.strokeStyle = i === this.hover ? C.on : C.line; g.stroke();
    if (on) { g.fillStyle = C.on; g.fillRect(x + 12, y + h - 9, w - 24, 5); }
    this.text(label, x + w / 2, y + h / 2, size, C.text, on ? 750 : 500, "center", w - 20);
  }
  at(uv) { const x = uv[0] * this.c.width, y = uv[1] * this.c.height; return this.buttons.findIndex((b) => x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h); }
}

/** The bar under a panel: a hand with no grip holds the panel by it. */
function addBar(m) {
  const b = new T.Mesh(HALF, new T.MeshBasicMaterial({ color: 0x8a94a3 }));
  b.kind = "bar"; b.holds = m; m.bar = b;
}

// ── the session ────────────────────────────────────────────────────────────

let renderer, scene, camera, session = null, anchor, front, coves = [], models = [], hands = [], held = [null, null];
let ticks = 0, menu, keys, help, sky, active = 1, pressed = null, turned = false, talking = false, near = null, caps = false, ctrl = false, page = "home", note = "", clock = 0, gone = [];
const head = v3(), hit = v3(), tmp = v3(), q1 = new T.Quaternion(), m1 = new T.Matrix4(), ray = new T.Ray(), caster = new T.Raycaster();

export async function supported() {
  const x = navigator.xr;
  if (!x || !x.isSessionSupported) return false;
  const [ar, vr] = await Promise.all(["immersive-ar", "immersive-vr"].map((m) => x.isSessionSupported(m).catch(() => false)));
  supported.mode = ar ? "immersive-ar" : "immersive-vr";
  return ar || vr;
}

export async function enter() {
  if (session) return;
  // First, before anything is awaited: the headset wants the press itself.
  const asked = navigator.xr.requestSession(supported.mode || "immersive-vr", { requiredFeatures: ["local-floor"], optionalFeatures: ["hand-tracking", "bounded-floor"] });
  if (!renderer) build();
  session = await asked;
  const bridge = window.coveSpace;
  bridge.on = true;
  window.__coveFrames.take(true);
  session.addEventListener("end", leave);
  session.addEventListener("selectstart", (e) => { e.inputSource.__pinch = true; });
  session.addEventListener("selectend", (e) => { e.inputSource.__pinch = false; });
  front = new Cove(window, bridge.host || ""); coves = [front]; anchor.add(front.group);
  bridge.said = null;                        // the flat page's, if it was here before
  await renderer.xr.setSession(session);
  if (renderer.xr.setFoveation) renderer.xr.setFoveation(0);   // the text at the side is read too
  if (session.updateTargetFrameRate && session.supportedFrameRates) session.updateTargetFrameRate(72).catch(() => {});
  anchor.settled = 0;
  if (!prefs.seen) { prefs.seen = true; save(); open(help); }
  renderer.setAnimationLoop(tick);
}

/** Out: the flat page is exactly as it was. */
function leave() {
  renderer.setAnimationLoop(null);
  // The project that was in front stays the one the person sees.
  if (front && front.frame && front.host) window.coveSpace.asked.push("project:" + front.host);
  for (const c of coves) { if (c.gl) delete c.gl.drawElements; if (c.frame) c.frame.remove(); anchor.remove(c.group); if (c.miniMesh) anchor.remove(c.miniMesh); }
  for (const m of models) anchor.remove(m.group);
  if (talking) { talking = false; window.coveSpace.asked.push("talk:0"); }
  const c = front && document.getElementById("ndexr");
  coves = []; models = []; front = null; session = null; pressed = null; held = [null, null]; near = null;
  menu.mesh.visible = keys.mesh.visible = help.mesh.visible = false;
  window.coveSpace.on = false;
  window.__coveFrames.take(false);
  if (c) for (const k of ["position", "left", "top", "bottom", "right", "width", "height", "max-width", "max-height"]) c.style.removeProperty(k);
  dispatchEvent(new Event("resize"));
}

function build() {
  renderer = new T.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "high-performance" });
  renderer.xr.enabled = true; renderer.xr.setReferenceSpaceType("local-floor"); renderer.xr.setFramebufferScaleFactor(1.25);
  scene = new T.Scene(); camera = new T.PerspectiveCamera(70, 1, 0.05, 60);
  anchor = new T.Group(); scene.add(anchor);
  scene.add(new T.HemisphereLight(0xffffff, 0x445066, 2.2)); const sun = new T.DirectionalLight(0xffffff, 2); sun.position.set(1, 3, 2); scene.add(sun);
  // Night round you, or the room you are in (the menu's Room).
  sky = new T.Group();
  sky.add(new T.Mesh(new T.SphereGeometry(30, 24, 16), new T.MeshBasicMaterial({ color: 0x080a0f, side: T.DoubleSide })));
  const p = []; for (let i = 0; i < 1400; i++) { const a = i * 2.399963, y = 1 - (2 * i + 1) / 1400, r = Math.sqrt(1 - y * y); p.push(28 * r * Math.cos(a) + Math.sin(i * 7.1), 28 * y + Math.sin(i * 3.3), 28 * r * Math.sin(a)); }
  const g = new T.BufferGeometry(); g.setAttribute("position", new T.Float32BufferAttribute(p, 3));
  sky.add(new T.Points(g, new T.PointsMaterial({ color: 0x9fb0c8, size: 0.07 }))); scene.add(sky);
  sky.visible = !(prefs.room && supported.mode === "immersive-ar");
  for (const _side of ["left", "right"]) {
    const l = new T.BufferGeometry(); l.setAttribute("position", new T.Float32BufferAttribute([0, 0, 0, 0, 0, -1], 3));
    const line = new T.Line(l, new T.LineBasicMaterial({ color: 0x5ec4c0 })), dot = new T.Mesh(new T.SphereGeometry(0.006, 12, 8), new T.MeshBasicMaterial({ color: 0xffffff }));
    line.visible = dot.visible = false; scene.add(line, dot);
    hands.push({ line, dot, was: [], hit: null, o: v3(), d: v3(0, 0, -1), grip: new T.Matrix4(), flick: 0 });
  }
  menu = new Board(1180, 900, 0.72, drawMenu); keys = new Board(1500, 560, 0.78, drawKeys); help = new Board(1180, 900, 0.8, drawHelp);
  for (const b of [menu, keys, help]) anchor.add(b.mesh, b.mesh.bar);
}

/** A board in front of the person, or away. */
function open(b, yes = !b.mesh.visible) {
  b.mesh.visible = yes;
  if (!yes) return;
  const d = v3(0, 0, -1).applyQuaternion(camera.quaternion); d.y = 0; d.normalize();
  const low = b === keys ? 0.5 : 0.12;
  b.mesh.position.copy(anchor.worldToLocal(head.clone().addScaledVector(d, b === keys ? 0.62 : 0.8).setY(head.y - low)));
  toward(b.mesh); if (b === keys) b.mesh.rotateX(-0.5);
  b.paint();
}
/** Turn to face the person, upright. */
function toward(m) {
  const h = anchor.worldToLocal(tmp.copy(head));
  const dx = h.x - m.position.x, dy = h.y - m.position.y, dz = h.z - m.position.z;
  m.quaternion.setFromEuler(new T.Euler(-Math.atan2(dy, Math.hypot(dx, dz)), Math.atan2(dx, dz), 0, "YXZ"));
}

function drawMenu(b) {
  const s = (front && front.scene) || { projects: [], tabs: [], models: [] };
  b.text(page === "models" ? "3D models" : s.project || "Cove", 40, 52, 40, C.text, 700, "left", 700);
  if (page === "models") {
    b.button("Back", 960, 22, 180, 62, () => { page = "home"; });
    if (!s.models.length) { b.text("This project has no GLB, glTF, STL or OBJ file yet.", 40, 150, 30, C.text); b.text("Ask the agent to make one: it shows here by itself.", 40, 196, 30, C.text); }
    s.models.slice(0, 9).forEach((m, i) => {
      const y = 116 + i * 82, out = models.some((x) => x.path === m.path);
      b.text(m.name, 40, y + 34, 30, C.text, 600, "left", 640); b.text(m.bytes > 1e6 ? (m.bytes / 1e6).toFixed(1) + " MB" : Math.ceil(m.bytes / 1e3) + " KB", 860, y + 34, 26, C.soft, 500, "right");
      b.button(out ? "Put away" : "Pick up", 890, y, 250, 66, () => (out ? drop(m.path) : bring(m)), out);
    });
    if (note) b.text(note, 40, 868, 26, C.text, 500, "left", 1100);
    return;
  }
  const modes = ["Workspace", "Sites", "Builds", "Atlas", "Account"];
  modes.forEach((m, i) => b.button(m, 40 + i * 222, 104, 210, 68, () => front.say("mode:" + m), s.mode === m));
  b.text("Projects", 40, 214, 28, C.text, 700);
  if (!s.projects.length) b.text("None open. Open one with + in the bar over the panels.", 40, 274, 30, C.text);
  s.projects.slice(0, 5).forEach((h, i) => {
    const y = 240 + i * 80, here = h === s.project, beside = coves.find((c) => c !== front && c.host === h);
    b.text(h, 40, y + 34, 30, C.text, here ? 750 : 500, "left", 560);
    if (here) b.text("in front", 1140, y + 34, 28, C.text, 700, "right");
    else {
      b.button("Open", 640, y, 200, 66, () => { if (beside) swap(beside); else front.say("project:" + h); });
      b.button(beside ? "Close" : "Beside me", 856, y, 284, 66, () => (beside ? close(beside) : beside_(h)), !!beside);
    }
  });
  const y = 662;
  b.button("3D models" + (s.models.length ? ` (${s.models.length})` : ""), 40, y, 350, 72, () => { page = "models"; });
  b.button("Keyboard", 410, y, 350, 72, () => open(keys), keys.mesh.visible);
  b.button("Controls", 780, y, 360, 72, () => open(help));
  b.button("Tidy panels", 40, y + 88, 350, 72, () => { prefs.at = {}; near = null; save(); coves.forEach((c) => c.lay()); });
  if (supported.mode === "immersive-ar") b.button("See my room", 410, y + 88, 350, 72, () => { prefs.room = !prefs.room; sky.visible = !prefs.room; save(); }, prefs.room);
  b.button("Leave 3D", 780, y + 88, 360, 72, () => session.end());
  if (note) b.text(note, 40, 868, 26, C.text, 500, "left", 1100);
}

const HELP = [
  ["Trigger", "click, drag, select text"], ["Grip", "hold a panel or a model and move it"], ["Both grips", "make it larger or smaller"],
  ["Stick up, down", "scroll; while holding, nearer or further"], ["Stick left, right", "the next project beside you"], ["Stick press", "bring a panel close, and back"],
  ["A, held", "talk to the agent; let go when done"], ["B", "send it, or close a menu"], ["X", "this menu: projects, models, modes"], ["Y", "keyboard"],
  ["Hands", "pinch to click; pinch a panel's bar to move it"],
];
function drawHelp(b) {
  b.text("Cove in 3D", 40, 52, 40, C.text, 700); b.button("Close", 960, 22, 180, 62, () => { b.mesh.visible = false; });
  HELP.forEach(([k, w], i) => { const y = 136 + i * 66; b.text(k, 40, y, 31, C.text, 750); b.text(w, 400, y, 31, C.text); });
}

const ROWS = ["`1234567890-=", "qwertyuiop[]\\", "asdfghjkl;'", "zxcvbnm,./"], UP = "~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:\"ZXCVBNM<>?", LOW = ROWS.join("");
function type(k, mods = {}) { if (front) front.key(k, Object.assign({ ctrlKey: ctrl, shiftKey: caps }, mods)); if (ctrl || caps) { ctrl = caps = false; keys.paint(); } }
function drawKeys(b) {
  const top = [["Esc", "Escape"], ["Tab", "Tab"], ["←", "ArrowLeft"], ["↓", "ArrowDown"], ["↑", "ArrowUp"], ["→", "ArrowRight"], ["Home", "Home"], ["End", "End"], ["Save", "s", { ctrlKey: true }], ["Undo", "z", { ctrlKey: true }], ["Run", "Enter", { ctrlKey: true }]];
  top.forEach(([l, k, m], i) => b.button(l, 14 + i * 134, 12, 126, 78, () => type(k, m)));
  ROWS.forEach((r, j) => [...r].forEach((ch, i) => { const c = caps ? UP[LOW.indexOf(ch)] : ch; b.button(c, 14 + [0, 40, 60, 110][j] + i * 100, 102 + j * 90, 92, 80, () => type(c), false, 36); }));
  b.button("⌫", 1328, 102, 158, 80, () => type("Backspace")); b.button("Enter", 1240, 282, 246, 80, () => type("Enter"));
  b.button("Shift", 1130, 372, 170, 80, () => { caps = !caps; }, caps); b.button("Ctrl", 1312, 372, 174, 80, () => { ctrl = !ctrl; }, ctrl);
  b.button("Space", 280, 462, 880, 84, () => type(" ")); b.button("Hide", 1312, 462, 174, 84, () => { b.mesh.visible = false; });
}

// ── several projects ───────────────────────────────────────────────────────

function beside_(host) {
  if (coves.length >= MAX_COVES) { note = `${MAX_COVES} projects are open here: close one first.`; return; }
  note = "";
  const f = document.createElement("iframe");
  f.style.cssText = `position:fixed;left:0;top:0;width:${SHEET.w}px;height:${SHEET.h}px;border:0;opacity:0;pointer-events:none;z-index:-1`;
  const u = new URL(location.href); u.search = ""; u.hash = ""; u.searchParams.set("project", host); u.searchParams.set("space", "1");
  f.src = u.href; document.body.appendChild(f);
  const c = new Cove(f.contentWindow, host); c.frame = f; c.mini = true; anchor.add(c.group);
  coves.push(c); shelve();
}
function close(c) {
  if (c === front) return;
  if (!c.frame) { note = "This one is the page Cove was opened in: put it in front, then open another project."; return; }
  anchor.remove(c.group); if (c.miniMesh) anchor.remove(c.miniMesh); c.frame.remove(); coves = coves.filter((x) => x !== c); shelve();
}
/** The page's own Cove cannot be closed, only set aside: any of them may be in front. */
function swap(c) { if (c === front || !c.has) return; front.mini = true; front = c; c.mini = null; pressed = null; near = null; coves.forEach((x) => { x.wake(); x.lay(); }); shelve(); }
/** The others, as small live walls above the one in front. */
function shelve() {
  const rest = coves.filter((c) => c !== front);
  if (front && front.miniMesh) front.miniMesh.visible = false;
  rest.forEach((c, i) => {
    if (!c.miniMesh) { c.miniMesh = face(null); c.miniMesh.cove = c; c.miniMesh.kind = "mini"; c.miniMesh.material.uniforms.has.value = 0; anchor.add(c.miniMesh); }
    const m = c.miniMesh, az = (i - (rest.length - 1) / 2) * 0.72;
    m.visible = true; m.setSize(0.86, 0.43); m.position.set(1.25 * Math.sin(az), 0.98, -1.25 * Math.cos(az)); toward(m);
  });
}

// ── 3D models from the project ─────────────────────────────────────────────

async function read(m) {
  const at = new URL("download", front.win.location.href.replace(/[?#].*/, "").replace(/[^/]*$/, ""));
  at.searchParams.set("path", m.path); at.searchParams.set("t", m.modified);
  const r = await fetch(at, { credentials: "same-origin" });
  if (!r.ok) throw new Error(`${m.name}: ${r.status}`);
  const buf = await r.arrayBuffer(), ext = m.name.toLowerCase().split(".").pop();
  const grey = () => new T.MeshStandardMaterial({ color: 0xb9c2cf, roughness: 0.6, metalness: 0.1, side: T.DoubleSide });
  if (ext === "stl") { const g = new T.STLLoader().parse(buf); g.computeVertexNormals(); /* many exporters write none, or zeros */ return new T.Mesh(g, grey()); }
  if (ext === "obj") { const o = new T.OBJLoader().parse(new TextDecoder().decode(buf)); o.traverse((x) => { if (x.isMesh) x.material = grey(); }); return o; }
  const base = at.href.replace(/path=.*/, "path=" + encodeURIComponent(m.path.replace(/[^/]*$/, "")));
  return (await new T.GLTFLoader().parseAsync(buf, base)).scene;
}
async function bring(m, old) {
  try {
    const o = await read(m);
    if (!session) return;
    const box = new T.Box3().setFromObject(o), size = box.getSize(v3()), mid = box.getCenter(v3()), most = Math.max(size.x, size.y, size.z);
    if (!(most > 0) || !isFinite(most)) throw new Error(`${m.name}: nothing to show in it`);
    const group = new T.Group(), inner = new T.Group();
    o.position.sub(mid); inner.add(o); inner.scale.setScalar(0.35 / most); group.add(inner);
    group.kind = "model"; group.path = m.path; group.reach = 0.35 * size.length() / most / 2; group.grown = 1;
    if (old) { group.position.copy(old.group.position); group.quaternion.copy(old.group.quaternion); group.scale.copy(old.group.scale); group.grown = old.group.grown; anchor.remove(old.group); models = models.filter((x) => x !== old); }
    else group.position.set((models.length % 3 - 1) * 0.42, -0.32, -0.62);
    anchor.add(group); models.push({ path: m.path, modified: m.modified, group });
    note = `${m.name}: ${[size.x, size.y, size.z].map((n) => +n.toPrecision(3)).join(" × ")} units`;
  } catch (e) { note = String((e && e.message) || e); }
  if (menu.mesh.visible) menu.paint();
}
function drop(path) { for (const m of models.filter((x) => x.path === path)) anchor.remove(m.group); models = models.filter((x) => x.path !== path); }
/** A model whose file has changed is read again where it is. */
function refresh() {
  if (!front || !front.scene) return;
  for (const m of models) { const f = front.scene.models.find((x) => x.path === m.path); if (f && f.modified !== m.modified && !m.busy) { m.busy = true; m.modified = f.modified; bring(f, m); } }
}

// ── the hands ──────────────────────────────────────────────────────────────

function targets() {
  const t = [];
  for (const b of [menu, keys, help]) if (b.mesh.visible) t.push(b.mesh, b.mesh.bar);
  if (front) { for (const m of front.pops.values()) if (m.visible) t.push(m); for (const m of front.panes.values()) t.push(m, m.bar); }
  for (const c of coves) if (c !== front && c.miniMesh) t.push(c.miniMesh);
  return t;
}
const inv = new T.Matrix4(), lo = v3(), ld = v3();
/** What the hand points at: flat faces by arithmetic, models by their triangles. */
function point(h, list) {
  let best = null;
  for (const m of list) {
    if (!m.parent || !m.visible) continue;
    inv.copy(m.matrixWorld).invert(); lo.copy(h.o).applyMatrix4(inv); ld.copy(h.d).transformDirection(inv);
    ld.copy(tmp.copy(h.o).add(h.d).applyMatrix4(inv)).sub(lo);
    if (Math.abs(ld.z) < 1e-9) continue;
    const t = -lo.z / ld.z, x = lo.x + ld.x * t, y = lo.y + ld.y * t;
    if (t <= 0 || Math.abs(x) > 0.5 || Math.abs(y) > 0.5 || (best && t >= best.t)) continue;
    best = { m, t, uv: [x + 0.5, 0.5 - y] };
  }
  if (models.length) {
    caster.set(h.o, h.d);
    for (const x of models) { const r = caster.intersectObject(x.group, true)[0]; if (r && (!best || r.distance < best.t)) best = { m: x.group, t: r.distance, uv: null }; }
  }
  return best;
}
const sheetAt = (m, uv) => [m.part.x + uv[0] * m.part.w, m.part.y + uv[1] * m.part.h];
/** The point of a pressed panel a ray meets, on its plane and past its edge. */
function plane(h, m) {
  inv.copy(m.matrixWorld).invert(); lo.copy(h.o).applyMatrix4(inv); ld.copy(tmp.copy(h.o).add(h.d).applyMatrix4(inv)).sub(lo);
  const t = -lo.z / ld.z; return t > 0 ? [lo.x + ld.x * t + 0.5, 0.5 - lo.y - ld.y * t] : null;
}
function buzz(src, strength, ms) { const a = src.gamepad && src.gamepad.hapticActuators && src.gamepad.hapticActuators[0]; if (a && a.pulse) a.pulse(strength, ms).catch(() => {}); }

function hold(i, m) {
  const h = hands[i], other = held[1 - i];
  m.updateWorldMatrix(true, false);
  held[i] = { obj: m, rel: h.grip.clone().invert().multiply(m.matrixWorld), far: 0 };
  if (other && other.obj === m) { const d = hands[0].o.distanceTo(hands[1].o); held[0].two = held[1].two = { d: Math.max(d, 0.02), s: m.grown || 1 }; }
}
function letGo(i) {
  const h = held[i]; if (!h) return;
  held[i] = null;
  const o = held[1 - i]; if (o && o.obj === h.obj) { delete o.two; o.rel = hands[1 - i].grip.clone().invert().multiply(h.obj.matrixWorld); return; }
  if (h.obj.kind === "pane") { near = near === h.obj ? null : near; prefs.at[h.obj.part.id] = { p: h.obj.position.toArray(), q: h.obj.quaternion.toArray(), s: h.obj.grown }; save(); }
}
function grow(m, s) {
  s = Math.min(m.kind === "model" ? 20 : 2.6, Math.max(m.kind === "model" ? 0.05 : 0.4, s));
  if (m.kind === "model") m.scale.setScalar(s); else m.setSize(m.scale.x / m.grown * s, m.scale.y / m.grown * s);
  m.grown = s;
}
function carry(i, stick, dt) {
  const k = held[i], h = hands[i], m = k.obj;
  if (k.two) { if (i === 0) grow(m, k.two.s * hands[0].o.distanceTo(hands[1].o) / k.two.d); return; }
  k.far = Math.max(-2, Math.min(3, k.far - push(stick) * dt * 1.4));
  m1.copy(h.grip).multiply(k.rel);
  hit.setFromMatrixPosition(m1).addScaledVector(h.d, k.far);
  if (hit.distanceTo(head) < 0.25) { k.far += push(stick) * dt * 1.4; return; }
  m.position.copy(anchor.worldToLocal(hit));
  if (m.kind === "model") { q1.setFromRotationMatrix(m1.extractRotation(m1)); m.quaternion.copy(anchor.quaternion).invert().multiply(q1); } else toward(m);
}

/** Stick press: a panel comes to reading distance, and goes back. */
function focus(m) {
  if (near) { const was = near; near = null; if (was.cove && was.parent) was.cove.place(was); if (was === m) return; }
  if (m.kind !== "pane" || m.part.fixed) return;
  near = m;
  const d = v3(0, 0, -1).applyQuaternion(camera.quaternion); d.y = 0; d.normalize();
  m.position.copy(anchor.worldToLocal(head.clone().addScaledVector(d, 0.85).setY(head.y - 0.06))); toward(m);
}

function press(i, src) {
  const h = hands[i], p = h.hit;
  active = i;
  if (!p) return;
  if (p.m.kind === "bar") return hold(i, p.m.holds);
  if (p.m.kind === "model") return hold(i, p.m);
  if (p.m.kind === "mini") { buzz(src, 0.5, 30); return swap(p.m.cove); }
  buzz(src, 0.35, 18);
  if (p.m.kind === "board") { const b = p.m.board, n = b.at(p.uv); if (n >= 0) { b.buttons[n].act(); for (const x of [menu, keys, help]) if (x.mesh.visible) x.paint(); } return; }
  const at = sheetAt(p.m, p.uv);
  pressed = { i, m: p.m, from: at, free: false };
  p.m.cove.mouse("mousemove", at); p.m.cove.mouse("pointerdown", at, { buttons: 1 });
}
function release(i) {
  if (held[i] && held[i].byTrigger) letGo(i);
  if (!pressed || pressed.i !== i) return;
  const { m, from, last, free } = pressed; pressed = null;
  m.cove.mouse("pointerup", free && last ? last : from);
}

function talk(yes) { if (yes === talking || !front) return; talking = yes; if (yes) front.canvas.focus(); front.say("talk:" + (yes ? 1 : 0)); }
function back() {
  if (menu.mesh.visible || help.mesh.visible) { menu.mesh.visible = help.mesh.visible = false; page = "home"; return; }
  if (front.scene && front.scene.pops.length) return front.key("Escape", {});
  front.say("send");
}

function hand(i, src, frame, space, dt) {
  const h = hands[i], ap = frame.getPose(src.targetRaySpace, space);
  h.line.visible = h.dot.visible = false;
  if (!ap) { h.hit = null; return; }
  m1.fromArray(ap.transform.matrix); h.o.setFromMatrixPosition(m1); h.d.set(0, 0, -1).transformDirection(m1);
  const gp = src.gripSpace && frame.getPose(src.gripSpace, space); h.grip.fromArray((gp || ap).transform.matrix);
  const g = src.gamepad, real = g && g.buttons.length > 3 && !src.hand;
  const now = real ? [0, 1, 2, 3, 4, 5].map((n) => !!g.buttons[n] && (g.buttons[n].pressed || g.buttons[n].value > 0.6)) : [!!src.__pinch, false, false, false, false, false];
  const e = edges(h.was, now); h.was = now;
  const sx = real ? g.axes[2] || 0 : 0, sy = real ? g.axes[3] || 0 : 0, right = src.handedness !== "left";
  if (held[i]) carry(i, sy, dt);
  h.hit = held[i] ? null : point(h, targets());
  if (e.down[0]) { press(i, src); if (held[i]) held[i].byTrigger = true; }
  if (e.up[0]) release(i);
  if (e.down[1] && !held[i]) { const m = h.hit && (h.hit.m.kind === "bar" ? h.hit.m.holds : h.hit.m); if (m && ["pane", "board", "model"].includes(m.kind) && !(m.part && m.part.fixed)) { hold(i, m); buzz(src, 0.4, 25); } }
  if (e.up[1] && held[i] && !held[i].byTrigger) letGo(i);
  if (e.down[3] && (h.hit || near)) focus(h.hit ? h.hit.m : near);
  if (right) { if (e.down[4]) { talk(true); buzz(src, 0.6, 40); } if (e.up[4]) { talk(false); buzz(src, 0.3, 25); } if (e.down[5]) { back(); buzz(src, 0.3, 20); } }
  else { if (e.down[4]) { page = "home"; open(menu); } if (e.down[5]) open(keys); }
  // Along the projects, one a push.
  if (!held[i] && Math.abs(sx) > 0.75 && Math.abs(sx) > Math.abs(sy) * 1.5) { if (!h.flick && coves.length > 1) { h.flick = 1; const n = coves.indexOf(front) + (sx > 0 ? 1 : -1); swap(coves[(n + coves.length) % coves.length]); buzz(src, 0.4, 25); } } else if (Math.abs(sx) < 0.4) h.flick = 0;
  const p = h.hit;
  // The mouse is one hand's at a time: the last that pressed.
  if (pressed && pressed.i === i) {
    const uv = plane(h, pressed.m);
    if (uv) { const at = sheetAt(pressed.m, uv); if ((pressed.free = steady([pressed.from[0] * SHEET.w, pressed.from[1] * SHEET.h], [at[0] * SHEET.w, at[1] * SHEET.h], pressed.free))) { pressed.last = at; pressed.m.cove.mouse("mousemove", at, { buttons: 1 }); } }
  } else if (p && p.m.part && !pressed && (i === active || !hands[1 - i].hit)) {
    const at = sheetAt(p.m, p.uv), was = h.sent;
    if (!was || Math.hypot((at[0] - was[0]) * SHEET.w, (at[1] - was[1]) * SHEET.h) > 2) { h.sent = at; p.m.cove.mouse("mousemove", at); }
    const s = push(sy); if (s && Math.abs(sy) > Math.abs(sx)) p.m.cove.mouse("wheel", at, { deltaY: s * dt * 1500 });
  }
  const over = p && (p.m.kind === "bar" ? p.m.holds : p.m);
  if (over && over.material && over.material.uniforms) over.lit = true;
  if (p && p.m.board) { const b = p.m.board, n = b.at(p.uv); b.want = n; if (n !== b.hover) { if (n >= 0) buzz(src, 0.12, 8); b.hover = n; b.paint(); } }
  if (p && p.m !== h.over && p.m.kind !== "bar") buzz(src, 0.08, 6);
  h.over = p && p.m;
  const far = p ? p.t : 1.2;
  h.line.visible = !held[i]; h.line.position.copy(h.o); h.line.quaternion.setFromUnitVectors(tmp.set(0, 0, -1), h.d); h.line.scale.set(1, 1, far);
  if (p) { h.dot.visible = true; h.dot.position.copy(h.o).addScaledVector(h.d, far); }
}

/** Each panel's bar under it, where the panel is. */
function bars() {
  for (const m of [menu.mesh, keys.mesh, help.mesh, ...(front ? front.panes.values() : [])]) {
    m.bar.visible = m.visible && !(m.part && m.part.fixed);
    m.bar.scale.set(Math.min(0.24, m.scale.x * 0.5), 0.014, 1); m.bar.quaternion.copy(m.quaternion);
    m.bar.position.set(0, -m.scale.y / 2 - 0.02, 0.004).applyQuaternion(m.quaternion).add(m.position);
  }
}

function tick(ms, frame) {
  if (!frame || !session) return;
  const now = ms / 1000, dt = Math.min(0.05, now - clock || 0.014); clock = now;
  const space = renderer.xr.getReferenceSpace(), pose = frame.getViewerPose(space);
  if (pose) {
    m1.fromArray(pose.transform.matrix); head.setFromMatrixPosition(m1); camera.quaternion.setFromRotationMatrix(m1);
    // The arc hangs where the person is looking when they arrive, at eye height.
    if (anchor.settled !== true) { const d = v3(0, 0, -1).applyQuaternion(camera.quaternion); anchor.position.copy(head); anchor.rotation.set(0, Math.atan2(-d.x, -d.z), 0); anchor.updateMatrixWorld(true); if (++anchor.settled > 6) { anchor.settled = true; for (const b of [help]) if (b.mesh.visible) open(b, true); } }
  }
  for (const c of coves) {
    c.pump(now);
    if (c.miniMesh && c.tex) { c.miniMesh.material.uniforms.map.value = c.tex || null; c.miniMesh.material.uniforms.has.value = c.has ? 1 : 0; }
  }
  if (front && front.scene) { front.follow(); if (menu.mesh.visible && menu.scene !== front.seen) { menu.scene = front.seen; menu.paint(); } }
  refresh(); bars();
  for (const x of [menu, keys, help]) x.want = -1;
  scene.updateMatrixWorld();
  let n = 0;
  for (const src of session.inputSources) {
    if (src.targetRayMode !== "tracked-pointer") continue;
    const i = src.handedness === "left" ? 0 : 1; n |= 1 << i;
    hand(i, src, frame, space, dt);
  }
  for (const i of [0, 1]) if (!(n & (1 << i))) { hands[i].line.visible = hands[i].dot.visible = false; hands[i].hit = null; if (held[i]) letGo(i); if (pressed && pressed.i === i) release(i); if (i === 1 && talking) talk(false); hands[i].was = []; }
  for (const x of [menu, keys, help]) if (x.mesh.visible && x.want < 0 && x.hover >= 0) { x.hover = -1; x.paint(); }
  for (const c of coves) for (const m of [...c.panes.values(), ...c.pops.values(), c.miniMesh]) if (m) { m.material.uniforms.edge.value.w = m.lit || held.some((h) => h && h.obj === m) ? 1 : 0; m.lit = false; }
  renderer.render(scene, camera);
  ticks++;
}

/** For the test bench (space.test.mjs, a headset emulator): what is where. */
export const state = () => ({ session: !!session, ticks, drawn: renderer ? renderer.info.render.calls : 0, coves: coves.map((c) => ({ host: c.host, mini: !!c.mini, has: c.has, panes: [...c.panes.keys()], pops: c.pops.size, scene: c.scene })), front: front && front.host, menu: menu && menu.mesh.visible, keys: keys && keys.mesh.visible, help: help && help.mesh.visible, held: held.map((h) => !!h), models: models.map((m) => m.path), talking, note, hits: hands.map((h) => h.hit && (h.hit.m.kind + ":" + ((h.hit.m.part && h.hit.m.part.id) || ""))) });
export const where = (id) => { const m = front.panes.get(id) || (id === "pop" ? [...front.pops.values()].pop() : null) || (id === "menu" ? menu.mesh : id === "keys" ? keys.mesh : id === "help" ? help.mesh : id === "mini" ? (coves.find((c) => c !== front) || {}).miniMesh : null); if (!m) return null; m.updateWorldMatrix(true, false); return { p: v3().setFromMatrixPosition(m.matrixWorld).toArray(), m: m.matrixWorld.toArray(), w: m.scale.x, h: m.scale.y }; };
export const boardButtons = (b) => (b === "menu" ? menu : b === "keys" ? keys : help).buttons.map((x) => [x.x, x.y, x.w, x.h]);
export const modelAt = () => models[0] && v3().setFromMatrixPosition(models[0].group.matrixWorld).toArray();
